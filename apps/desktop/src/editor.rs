use super::theme;
use crate::pictures::{Source, copied, named};
use gpui::{App, Focusable, NativeView, Window};
use std::{
    cell::RefCell,
    ffi::{c_char, c_void},
    ptr::NonNull,
    rc::Rc,
    task::{Poll, Waker},
};

/// Where the text of a draft starts, from the left edge of its view: the inset
/// that TextView.m sets, and the padding that AppKit gives each line.
pub const TEXT_LEFT: f32 = 16.;

#[repr(C)]
struct ColorRun {
    start: usize,
    length: usize,
    ink: u8,
}

unsafe extern "C" {
    fn axio_wrap(view: *mut c_void, wrap: bool);
    fn axio_highlight(view: *mut c_void, runs: *const ColorRun, count: usize);
    fn axio_text_create(context: *mut c_void) -> *mut c_void;
    fn axio_text_scale(view: *mut c_void, scale: f64);
    fn axio_text_release(view: *mut c_void);
    fn axio_review_lines(view: *mut c_void, marks: *const u8, count: usize);
    fn axio_text_set(
        view: *mut c_void,
        text: *const c_char,
        length: usize,
        mode: i32,
        name: *const c_char,
        name_length: usize,
        cursor: usize,
        key: *const c_char,
    );
    fn axio_text_forget(view: *mut c_void, key: *const c_char);
    fn axio_text_rename(view: *mut c_void, key: *const c_char, next: *const c_char);
    fn axio_text_focus(view: *mut c_void);
    fn axio_focus_query(view: *mut c_void);
    fn axio_text_height(view: *mut c_void, line: *mut f64) -> f64;
    fn axio_revision(view: *mut c_void) -> u64;
    fn axio_recover(view: *mut c_void, revision: u64, text: *const c_char, length: usize) -> bool;
    fn axio_edit_lines(
        view: *mut c_void,
        revision: u64,
        start: usize,
        end: usize,
        s: *const c_char,
        length: usize,
        anchor: usize,
        caret: usize,
    ) -> bool;
    fn axio_combine(
        view: *mut c_void,
        text: *const c_char,
        original: *const c_char,
        disk: *const c_char,
        start: usize,
        end: usize,
    ) -> bool;
    fn axio_take_base(view: *mut c_void) -> *const c_char;
    fn axio_mark_saved(view: *mut c_void);
    fn axio_selection(view: *mut c_void, start: *mut usize, end: *mut usize) -> bool;
    fn axio_return_sends(view: *mut c_void, sends: bool);
    fn axio_composing(view: *mut c_void) -> bool;
    fn axio_take_picture(view: *mut c_void) -> bool;
    fn axio_take_drop(view: *mut c_void, buffer: *mut u8, capacity: usize) -> usize;
    fn axio_prompt_range(view: *mut c_void, start: *mut usize, end: *mut usize) -> bool;
    fn axio_complete_path(
        view: *mut c_void,
        revision: u64,
        start: usize,
        text: *const c_char,
        length: usize,
    ) -> bool;
    fn axio_append_context(view: *mut c_void, text: *const c_char, length: usize) -> bool;
    fn axio_draft_stamp(view: *mut c_void) -> u64;
    fn axio_draft_insert(view: *mut c_void, stamp: u64, text: *const c_char, length: usize)
    -> bool;
    fn axio_prompt_history(view: *mut c_void, bytes: *const u8, length: usize);
    fn axio_text_history(redo: bool);
    fn axio_current_line(view: *mut c_void) -> usize;
    fn axio_current_column(view: *mut c_void) -> usize;
    fn axio_jump_line(view: *mut c_void, line: usize) -> bool;
    fn axio_jump_to(view: *mut c_void, line: usize, column: usize) -> bool;
    fn axio_cursor(view: *mut c_void) -> usize;
    fn axio_location(view: *mut c_void, start: *mut usize, end: *mut usize) -> bool;
    fn axio_viewport(view: *mut c_void, at: *mut usize, clipped: *mut f64, left: *mut f64) -> bool;
    fn axio_restore_viewport(view: *mut c_void, at: usize, clipped: f64, left: f64);
    fn axio_restore_location(view: *mut c_void, start: usize, end: usize) -> bool;
    fn axio_text_get(view: *mut c_void, length: *mut usize) -> *const c_char;
}

pub fn history(redo: bool, _cx: &mut App) {
    // SAFETY: GPUI delivers menu actions on the main thread. AppKit chooses
    // the first responder so a hidden buffer cannot receive an edit.
    unsafe { axio_text_history(redo) }
}

// AppKit callbacks can arrive during GPUI dispatch. Wake the foreground
// executor instead of borrowing the app reentrantly.
#[derive(Default)]
pub struct Changes(RefCell<(Option<bool>, Option<Waker>)>);
impl Changes {
    pub async fn next(&self) -> bool {
        std::future::poll_fn(|cx| {
            let mut state = self.0.borrow_mut();
            if let Some(edited) = state.0.take() {
                Poll::Ready(edited)
            } else {
                state.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn axio_text_changed(context: *const Changes, edited: bool) {
    // SAFETY: Editor holds the allocation for the lifetime of the callback,
    // which runs synchronously on the same AppKit thread.
    let changes = unsafe { &*context };
    let waker = {
        let mut state = changes.0.borrow_mut();
        // A resize can join a pending edit but must never swallow it.
        state.0 = Some(edited || state.0 == Some(true));
        state.1.take()
    };
    if let Some(w) = waker {
        w.wake()
    }
}

/// Whether AppKit should leave a copied file to the app.
#[unsafe(no_mangle)]
unsafe extern "C" fn axio_names_picture(path: *const c_char) -> bool {
    // SAFETY: the caller's string is valid until this returns.
    let path = unsafe { std::ffi::CStr::from_ptr(path) };
    named(std::path::Path::new(&*path.to_string_lossy()))
}

pub struct Editor {
    pub view: NativeView,
    pub changes: Rc<Changes>,
    pub(crate) raw: NonNull<c_void>,
}

impl Editor {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let changes = Rc::new(Changes::default());
        // SAFETY: The new scroll view is retained, unattached and main-thread only.
        let raw = NonNull::new(unsafe { axio_text_create(Rc::as_ptr(&changes).cast_mut().cast()) })
            .unwrap();
        let view = unsafe { NativeView::new(raw, window, cx) }.expect("Attach macOS editor");
        // A native view is left out of the tab order unless its handle asks.
        let _ = view.focus_handle(cx).tab_stop(true);
        Self { view, raw, changes }
    }
    pub fn text(&self) -> String {
        // Copy the AppKit-owned bytes before any other call can mutate them.
        let mut size = 0;
        let bytes = unsafe { axio_text_get(self.raw.as_ptr(), &mut size) };
        assert!(!bytes.is_null());
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(bytes.cast(), size) })
            .into_owned()
    }
    pub fn set_scale(&self, scale: f32) {
        // SAFETY: the view belongs to this window on the main thread.
        unsafe { axio_text_scale(self.raw.as_ptr(), f64::from(scale)) }
    }
    pub fn focused(&self, window: &Window, cx: &App) -> bool {
        self.view.focus_handle(cx).is_focused(window)
    }
    pub fn focus_text(&self) {
        // The scroll view stays attached while the editor owns it.
        unsafe { axio_text_focus(self.raw.as_ptr()) }
    }
    pub fn select_all(&self) {
        // SAFETY: this main-thread field owns its text, including before attachment.
        unsafe { axio_focus_query(self.raw.as_ptr()) }
    }
    pub fn set_prompts(&self, prompts: &[&str]) {
        let recent = &prompts[prompts.len().saturating_sub(64)..];
        let bytes = serde_json::to_vec(recent).expect("prompt strings serialize");
        // SAFETY: the owned native view copies this JSON before returning.
        unsafe { axio_prompt_history(self.raw.as_ptr(), bytes.as_ptr(), bytes.len()) }
    }
    pub fn prompt_height(&self) -> (gpui::Pixels, gpui::Pixels) {
        let mut line = 0.;
        // SAFETY: AppKit uses the attached view and writes one line height.
        let content = unsafe { axio_text_height(self.raw.as_ptr(), &mut line) };
        (gpui::px(content as f32), gpui::px(line as f32))
    }
    pub fn revision(&self) -> u64 {
        // SAFETY: the editor owns the main-thread text view.
        unsafe { axio_revision(self.raw.as_ptr()) }
    }
    pub fn edit_lines(&self, revision: u64, edit: crate::project::lines::Edit) -> bool {
        // SAFETY: AppKit copies the replacement during this main-thread call.
        unsafe {
            axio_edit_lines(
                self.raw.as_ptr(),
                revision,
                edit.range.start,
                edit.range.end,
                edit.value.as_ptr().cast(),
                edit.value.len(),
                edit.after.anchor,
                edit.after.caret,
            )
        }
    }
    pub fn combine(
        &self,
        text: &str,
        original: &str,
        disk: &str,
        at: crate::project::Selection,
    ) -> bool {
        let [Ok(text), Ok(original), Ok(disk)] = [text, original, disk].map(std::ffi::CString::new)
        else {
            return false;
        };
        // SAFETY: AppKit copies all three strings into this view's undo group.
        unsafe {
            axio_combine(
                self.raw.as_ptr(),
                text.as_ptr(),
                original.as_ptr(),
                disk.as_ptr(),
                at.anchor.min(at.caret),
                at.anchor.max(at.caret),
            )
        }
    }
    pub fn mark_saved(&self) {
        // SAFETY: The editor owns this main-thread view.
        unsafe { axio_mark_saved(self.raw.as_ptr()) }
    }
    pub fn take_base(&self) -> Option<String> {
        // SAFETY: Copy the view's UTF-8 string before the next call into AppKit.
        let base = unsafe { axio_take_base(self.raw.as_ptr()) };
        (!base.is_null()).then(|| {
            unsafe { std::ffi::CStr::from_ptr(base) }
                .to_string_lossy()
                .into_owned()
        })
    }
    pub fn recover(&self, revision: u64, text: &str) -> bool {
        // SAFETY: the native view validates its generation and copies the text.
        unsafe {
            axio_recover(
                self.raw.as_ptr(),
                revision,
                text.as_ptr().cast(),
                text.len(),
            )
        }
    }
    pub fn selection(&self) -> Option<std::ops::Range<usize>> {
        let (mut start, mut end) = (0, 0);
        // SAFETY: The attached AppKit view writes two UTF-8 offsets synchronously.
        unsafe { axio_selection(self.raw.as_ptr(), &mut start, &mut end) }.then_some(start..end)
    }
    /// The pictures that the user pasted since the last call.
    pub fn take_pictures(&self, cx: &App) -> Vec<Source> {
        // SAFETY: the editor owns this main-thread view.
        if !unsafe { axio_take_picture(self.raw.as_ptr()) } {
            return Vec::new();
        }
        let item = cx.read_from_clipboard();
        item.as_ref().map(copied).unwrap_or_default()
    }
    pub fn take_drop(&self) -> Option<Vec<std::path::PathBuf>> {
        // SAFETY: the view holds the bounded JSON until the second call,
        // which writes at most the requested capacity on the same thread.
        let size = unsafe { axio_take_drop(self.raw.as_ptr(), std::ptr::null_mut(), 0) };
        if size == 0 {
            return None;
        }
        let mut bytes = vec![0; size];
        let len = unsafe { axio_take_drop(self.raw.as_ptr(), bytes.as_mut_ptr(), size) };
        serde_json::from_slice(&bytes[..len]).ok()
    }
    /// Whether a plain Return in the message box goes to the app.
    pub fn return_sends(&self, sends: bool) {
        // SAFETY: the view lives as long as this editor, on the main thread.
        unsafe { axio_return_sends(self.raw.as_ptr(), sends) }
    }
    pub fn prompt_range(&self) -> Option<std::ops::Range<usize>> {
        let (mut start, mut end) = (0, 0);
        // SAFETY: the native prompt writes byte offsets on the main thread.
        unsafe { axio_prompt_range(self.raw.as_ptr(), &mut start, &mut end) }.then_some(start..end)
    }
    /// Whether an input method still holds letters that aren't in the text.
    pub fn composing(&self) -> bool {
        // SAFETY: the view lives as long as this editor, on the main thread.
        unsafe { axio_composing(self.raw.as_ptr()) }
    }
    /// The native text passes no key on that ended a word.
    pub fn ended_word(&self) -> bool {
        false
    }
    pub fn complete_path(&self, revision: u64, before: &str, value: &str) -> bool {
        // SAFETY: AppKit uses UTF-16 positions and copies the input synchronously.
        unsafe {
            axio_complete_path(
                self.raw.as_ptr(),
                revision,
                before.encode_utf16().count(),
                value.as_ptr().cast(),
                value.len(),
            )
        }
    }
    pub fn append_context(&self, text: &str) -> bool {
        // SAFETY: The main-thread view copies the supplied bytes before returning.
        unsafe { axio_append_context(self.raw.as_ptr(), text.as_ptr().cast(), text.len()) }
    }
    pub fn draft_stamp(&self) -> u64 {
        // SAFETY: The editor owns this view and runs on the main thread.
        unsafe { axio_draft_stamp(self.raw.as_ptr()) }
    }
    pub fn insert(&self, stamp: u64, words: &str) -> bool {
        // SAFETY: AppKit copies the bytes before returning. It validates
        // focus and the selection again at the point of insertion.
        unsafe { axio_draft_insert(self.raw.as_ptr(), stamp, words.as_ptr().cast(), words.len()) }
    }
    pub fn line(&self) -> usize {
        // SAFETY: the main thread owns the attached editor.
        unsafe { axio_current_line(self.raw.as_ptr()) }
    }
    pub fn column(&self) -> usize {
        // SAFETY: the current selection belongs to this main-thread editor.
        unsafe { axio_current_column(self.raw.as_ptr()) }
    }
    pub fn jump(&self, line: usize) -> bool {
        // SAFETY: AppKit validates the line against the displayed text.
        unsafe { axio_jump_line(self.raw.as_ptr(), line) }
    }
    pub fn jump_to(&self, line: usize, column: usize) -> bool {
        // SAFETY: AppKit checks both coordinates before moving the selection.
        unsafe { axio_jump_to(self.raw.as_ptr(), line, column) }
    }
    pub fn cursor(&self) -> usize {
        unsafe { axio_cursor(self.raw.as_ptr()) }
    }
    pub fn viewport(&self) -> Option<crate::project::position::Viewport> {
        let (mut at, mut clipped, mut left) = (0, 0., 0.);
        // SAFETY: AppKit writes the visible row and pixel offsets synchronously.
        unsafe { axio_viewport(self.raw.as_ptr(), &mut at, &mut clipped, &mut left) }
            .then_some(crate::project::position::Viewport { at, clipped, left })
    }
    pub fn restore_viewport(&self, view: crate::project::position::Viewport) {
        // SAFETY: this attached view validates the new character index on the main thread.
        unsafe { axio_restore_viewport(self.raw.as_ptr(), view.at, view.clipped, view.left) }
    }
    pub fn location(&self) -> Option<crate::project::Selection> {
        let (mut anchor, mut caret) = (0, 0);
        // SAFETY: the main-thread editor writes two offsets synchronously.
        unsafe { axio_location(self.raw.as_ptr(), &mut anchor, &mut caret) }
            .then_some(crate::project::Selection { anchor, caret })
    }
    pub fn restore_location(&self, at: crate::project::Selection) -> bool {
        // SAFETY: the editor validates both offsets against its current text.
        unsafe { axio_restore_location(self.raw.as_ptr(), at.anchor, at.caret) }
    }
    // `key` names the buffer whose undo history this text continues. An
    // empty key starts a history that is dropped when the text is replaced.
    pub fn review(&self, review: crate::project::Review, cx: &mut App) {
        self.set(&review.text, (2, "Review edits"), 0, "", cx);
        // SAFETY: The native view copies the tag bytes on the main thread.
        unsafe { axio_review_lines(self.raw.as_ptr(), review.marks.as_ptr(), review.marks.len()) }
    }
    pub fn wrap(&self, wrap: bool) {
        // SAFETY: this native view is owned by the editor on the window thread.
        unsafe { axio_wrap(self.raw.as_ptr(), wrap) }
    }
    pub fn highlight(&self, key: &str, text: &str) {
        let mut byte = 0;
        let mut units = 0;
        let runs: Vec<_> = crate::syntax::spans(key, text)
            .into_iter()
            .map(|(r, ink)| {
                let start = units + text[byte..r.start].encode_utf16().count();
                let length = text[r.clone()].encode_utf16().count();
                units = start + length;
                byte = r.end;
                ColorRun { start, length, ink }
            })
            .collect();
        // SAFETY: layout manager copies each temporary attribute before return.
        unsafe { axio_highlight(self.raw.as_ptr(), runs.as_ptr(), runs.len()) }
    }
    pub fn set(
        &self,
        text: &str,
        (mode, name): (i32, &'static str),
        cursor: usize,
        key: &str,
        cx: &mut App,
    ) {
        let history = history_key(key);
        self.view.set_background(
            if mode == 0 || (mode >= 3 && mode != 9) {
                theme::SURFACE_INPUT
            } else {
                theme::SURFACE_SUNKEN
            },
            cx,
        );

        // SAFETY: The native setter copies its input before returning.
        unsafe {
            axio_text_set(
                self.raw.as_ptr(),
                text.as_ptr().cast(),
                text.len(),
                mode,
                name.as_ptr().cast(),
                name.len(),
                cursor,
                history.as_ptr(),
            )
        }
        if mode == 1 {
            self.highlight(key, text);
        }
        if mode == 2 {
            self.wrap(true);
            self.highlight("", "");
        }
    }
    // Drop a buffer's undo history, for example after reloading it from disk.
    pub fn forget(&self, key: &str) {
        let key = history_key(key);
        // SAFETY: The native side copies the key before returning.
        unsafe { axio_text_forget(self.raw.as_ptr(), key.as_ptr()) }
    }
    pub fn rename(&self, key: &str, next: &str) {
        let (key, next) = (history_key(key), history_key(next));
        // SAFETY: The native side copies both keys before returning.
        unsafe { axio_text_rename(self.raw.as_ptr(), key.as_ptr(), next.as_ptr()) }
    }
}
fn history_key(key: &str) -> std::ffi::CString {
    std::ffi::CString::new(key.replace('\0', "")).unwrap_or_default()
}
impl Drop for Editor {
    fn drop(&mut self) {
        // Clear the callback before releasing our ownership of its context.
        unsafe { axio_text_release(self.raw.as_ptr()) }
    }
}
