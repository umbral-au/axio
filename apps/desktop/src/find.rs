use super::*;
use keys::{bind, shortcut};
use rules::{Before, On, OnList, Rules};
mod pages;
pub use pages::History;
mod view;
#[cfg(axio_appkit)]
use std::ffi::{c_char, c_void};
pub use view::filters;

#[cfg(axio_appkit)]
unsafe extern "C" {
    fn axio_replace(
        view: *mut c_void,
        s: *const c_char,
        length: usize,
        value: *const c_char,
        size: usize,
        all: bool,
        options: Options,
    ) -> isize;
    fn axio_select_output(view: *mut c_void);
    fn axio_find(
        view: *mut c_void,
        query: *const c_char,
        length: usize,
        step: i32,
        index: *mut usize,
        options: Options,
    ) -> usize;
    fn axio_message_count(s: *const u8, length: usize, needle: *const u8, size: usize) -> usize;
    fn axio_message_find(
        view: *mut c_void,
        s: *const u8,
        length: usize,
        ordinal: usize,
        index: *mut usize,
    ) -> usize;
    fn axio_transcript_searching(view: *mut c_void, searching: bool);
}

actions!(
    axio,
    [
        ShowFind,
        MatchCase,
        WholeWord,
        FindSelection,
        ShowReplace,
        ReplaceOne,
        FindNext,
        FindPrevious,
        CloseFind,
    ]
);

#[derive(Clone, Copy, PartialEq)]
pub enum Command {
    Show,
    /// Looks through the text of a terminal.
    Output,
    SelectOutput,
    Selection,
    Next,
    Previous,
    /// These two are for the search in a project as well.
    MatchCase,
    WholeWord,
    ShowReplace,
    ReplaceOne,
    ReplaceAll,
    Close,
}

pub const FIND: areas::Row = (
    "Find in file or conversation",
    keys::hint("⌘F", "Ctrl+F"),
    crate::Command::Find(Command::Show),
);
pub const REPLACE: areas::Row = (
    "Find and replace in file",
    keys::hint("⌥⌘F", "Ctrl+Alt+F"),
    crate::Command::Find(Command::ShowReplace),
);

impl areas::Act for Command {
    fn rules(&self, _: &rules::Open) -> Rules {
        match self {
            Command::MatchCase | Command::WholeWord => Rules {
                list: OnList::Stays,
                before: Before::Nothing,
                ..Rules::default()
            },
            _ => Rules {
                before: Before::Dictation,
                acts: matches!(self, Command::ReplaceOne | Command::ReplaceAll).then_some(On::File),
                ..Rules::default()
            },
        }
    }
}

pub struct Here;

impl areas::Area for Here {
    fn turn(&self, cmd: crate::Command, app: &Axio, _: &Window, _: &App) -> crate::Command {
        match cmd {
            // The text of a chat is not on screen, so Find looks through the page.
            crate::Command::Find(Command::Show) if app.page.is_some() && app.picker.is_none() => {
                crate::Command::Activity(activity::Command::Filter(activity::Filter::All))
            }
            cmd => cmd,
        }
    }

    fn keys(&self) -> Vec<KeyBinding> {
        vec![
            bind(
                shortcut!("alt-f"),
                ShowReplace,
                Some("FileEditor || FindBar || ReplaceBar"),
            ),
            bind("escape", CloseFind, Some("ReplaceBar")),
            bind("enter", ReplaceOne, Some("ReplaceBar")),
            bind(shortcut!(terminal "f"), ShowFind, Some("TerminalGrid")),
            bind("escape", CloseFind, Some("TerminalReader")),
            bind(shortcut!("f"), ShowFind, Some("!Terminal")),
            bind(
                shortcut!("e"),
                FindSelection,
                Some("FileEditor || FileReview"),
            ),
            bind(shortcut!("g"), FindNext, Some("!Terminal")),
            bind(shortcut!("shift-g"), FindPrevious, Some("!Terminal")),
            bind("enter", FindNext, Some("FindBar")),
            bind("shift-enter", FindPrevious, Some("FindBar")),
            bind(
                "escape",
                CloseFind,
                Some("FindBar || FindControls || DocumentFind"),
            ),
            bind(
                shortcut!("shift-c"),
                MatchCase,
                Some("DocumentFind || ProjectFind"),
            ),
            bind(
                shortcut!("shift-b"),
                WholeWord,
                Some("DocumentFind || ProjectFind"),
            ),
        ]
    }

    fn title(&self, name: &str) -> Option<&'static str> {
        Some(match name {
            "ShowFind" => "Find",
            "ShowReplace" => "Find and replace",
            "FindBar" => "Find bar",
            "FindBar || FindControls || DocumentFind" => "Find in document",
            "DocumentFind || ProjectFind" => "Find in file, review or project",
            "ReplaceBar" => "Replace bar",
            "FileEditor || FindBar || ReplaceBar" => "Editor, find or replace",
            _ => return None,
        })
    }

    fn hear(&self, root: gpui::Div, cx: &mut Context<Axio>) -> gpui::Div {
        macro_rules! handle {
            ($action:ty, $cmd:ident) => {
                cx.listener(|app, _: &$action, window, cx| {
                    app.act(crate::Command::Find(Command::$cmd), window, cx)
                })
            };
        }
        root.on_action(handle!(ShowFind, Show))
            .on_action(handle!(MatchCase, MatchCase))
            .on_action(handle!(WholeWord, WholeWord))
            .on_action(handle!(FindSelection, Selection))
            .on_action(handle!(ShowReplace, ShowReplace))
            .on_action(handle!(ReplaceOne, ReplaceOne))
            .on_action(handle!(FindNext, Next))
            .on_action(handle!(FindPrevious, Previous))
            .on_action(handle!(CloseFind, Close))
    }

    #[cfg(axio_appkit)]
    fn reserve(&self, text: areas::Text, native: &gpui::NativeView) {
        native.reserve_action::<ShowFind>();
        native.reserve_action::<MatchCase>();
        native.reserve_action::<WholeWord>();
        native.reserve_action::<FindSelection>();
        native.reserve_action::<ShowReplace>();
        native.reserve_action::<FindNext>();
        native.reserve_action::<FindPrevious>();
        if text == areas::Text::File {
            native.reserve_action::<CloseFind>();
        }
    }

    #[cfg(axio_appkit)]
    fn texts<'a>(&self, app: &'a Axio) -> Vec<&'a Editor> {
        let find = &app.find;
        [
            Some(&find.field),
            find.replacement.as_ref(),
            find.output.as_ref(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

pub fn message_count(text: &str, query: &str) -> usize {
    #[cfg(not(axio_appkit))]
    {
        crate::portable::message_count(text, query)
    }
    // SAFETY: both slices outlive this synchronous call on immutable text.
    #[cfg(axio_appkit)]
    unsafe {
        axio_message_count(text.as_ptr(), text.len(), query.as_ptr(), query.len())
    }
}

// The file and its review share these switches for the life of a window.
// Layout must match AxioMatch in Match.h.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Options {
    pub match_case: bool,
    pub whole_word: bool,
}

impl Options {
    pub fn switch(&mut self, case: bool) {
        if case {
            self.match_case = !self.match_case;
        } else {
            self.whole_word = !self.whole_word;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Surface {
    Terminal,
    Document,
    Conversation,
    Prompt,
}

/// What Find holds while it is open, and what it keeps for the next time.
pub struct Find {
    /// Where it looks, if it is open.
    pub surface: Option<Surface>,
    pub field: Editor,
    pub count: String,
    /// The edit of the field that the count belongs to.
    revision: u64,
    pub pages: History,
    pub options: Options,
    /// The text of a terminal, as it was when Find opened over it.
    pub output: Option<Editor>,
    output_matches: Option<u64>,
    pub replacement: Option<Editor>,
    /// The bars of Find and of Replace. A click never puts the keyboard there.
    bars: [gpui::FocusHandle; 2],
    /// The last button in them.
    last: gpui::FocusHandle,
}

impl Find {
    pub fn new(window: &mut Window, cx: &mut Context<Axio>) -> Self {
        let field = Editor::new(window, cx);
        field.set("", (6, "Find"), 0, "", cx);
        #[cfg(axio_appkit)]
        {
            field.view.reserve_action::<CloseFind>();
            Axio::reserve(areas::Text::Other, &field.view);
        }
        let changes = field.changes.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let edited = changes.next().await;
                let alive = this.update_in(cx, |app, window, cx| {
                    if edited && app.picker.is_some() {
                        app.update_picker(0, window, cx);
                    } else if edited && app.find.revision != app.find.field.revision() {
                        // A shortcut may already have stepped through this edit.
                        app.update_find(0);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            surface: None,
            field,
            count: String::new(),
            revision: 0,
            pages: History::default(),
            options: Options::default(),
            output: None,
            output_matches: None,
            replacement: None,
            bars: [cx.focus_handle(), cx.focus_handle()],
            last: cx.focus_handle().tab_stop(true),
        }
    }

    /// Whether the text in the field was not found in the terminal's text, or
    /// not looked for yet. The selection there belongs to an earlier search then.
    pub fn waits_for_output(&self) -> bool {
        self.output.is_some()
            && !self.field.text().is_empty()
            && self.output_matches != Some(self.field.revision())
    }
}

impl Axio {
    /// Where Find looks. In a file only while that is on screen.
    pub fn finds_in(&self) -> Option<Surface> {
        let file = self.project().editing();
        self.find
            .surface
            .filter(|it| file || *it != Surface::Document)
    }

    pub fn close_find(&mut self) {
        self.find.output = None;
        self.find.output_matches = None;
        if let Some(field) = self.find.replacement.take() {
            let query = self.find.field.text();
            let value = field.text();
            self.project_mut().search.last_replace =
                (!query.is_empty() && !value.is_empty()).then_some((query, value));
        }
        self.find.surface = None;
        self.find.pages = History::default();
        // SAFETY: the attached AppKit scroll view is owned by this window.
        #[cfg(axio_appkit)]
        unsafe {
            axio_transcript_searching(self.transcript.raw.as_ptr(), false)
        };
        #[cfg(not(axio_appkit))]
        self.transcript.searching(false);
    }

    pub fn update_find(&mut self, step: i32) {
        let Some(surface) = self.finds_in() else {
            return;
        };
        if step != 2 {
            self.find.revision = self.find.field.revision();
        }
        let query = self.find.field.text();
        self.find.pages.check_query(&query);
        if step == 0 && (self.find.pages.busy() || self.find.pages.indexed()) {
            // An immediate Return already handled this field edit.
            return;
        }
        if query.is_empty() {
            self.find.count.clear();
            return;
        }
        if self.find_pages().is_some() {
            let ordinal = match step {
                0 => 1,
                3 => usize::MAX,
                _ => 0,
            };
            let (count, current) = self.page_matches(&query, ordinal);
            self.show_matches(count, current, step != 2);
            return;
        }
        let options = if surface == Surface::Document {
            self.find.options
        } else {
            Options::default()
        };
        let raw = match surface {
            Surface::Document => &self.document.raw,
            Surface::Terminal => &self.find.output.as_ref().unwrap().raw,
            _ => &self.transcript.raw,
        };
        #[cfg(not(axio_appkit))]
        let (count, current) = if step == 3 {
            self.transcript.find_prompt(&query)
        } else {
            raw.borrow_mut().find(&query, step, options)
        };
        #[cfg(axio_appkit)]
        let mut current = 0;
        // SAFETY: both views own a native text document. No pointers escape this call.
        #[cfg(axio_appkit)]
        let count = unsafe {
            axio_find(
                raw.as_ptr(),
                query.as_ptr().cast(),
                query.len(),
                step,
                &mut current,
                options,
            )
        };
        if surface == Surface::Terminal {
            // Find leaves the previous selection in place on a miss. Never
            // offer that old result as context for a different search.
            self.find.output_matches = (count > 0).then(|| self.find.field.revision());
        }
        self.show_matches(count, current, step != 2);
    }

    pub fn find_in_edited_file(&mut self) {
        if self.find.surface == Some(Surface::Document) {
            self.update_find(2);
        }
    }

    fn show_matches(&mut self, count: usize, current: usize, announce: bool) {
        self.find.count = if self.find.pages.busy() {
            "Searching…".into()
        } else if count == 0 && self.find_pages().is_some() && !self.find.pages.indexed() {
            "Enter to search all".into()
        } else if count == 0 {
            "No matches".into()
        } else if current == 0 {
            format!("{count} found")
        } else {
            format!("{current} of {count}")
        };
        if announce && !self.find.count.is_empty() {
            #[cfg(axio_appkit)]
            transcript::announce(&self.find.count);
        }
    }

    fn replace_matches(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &self.find.replacement else {
            return;
        };
        if self.find.surface != Some(Surface::Document)
            || !self.project().editing()
            || self.project().review
        {
            return;
        }
        let query = self.find.field.text();
        let value = field.text();
        // SAFETY: the native editor checks editability and applies one bounded
        // edit synchronously, borrowing the query and replacement only here.
        #[cfg(axio_appkit)]
        let count = unsafe {
            axio_replace(
                self.document.raw.as_ptr(),
                query.as_ptr().cast(),
                query.len(),
                value.as_ptr().cast(),
                value.len(),
                all,
                self.find.options,
            )
        };
        #[cfg(not(axio_appkit))]
        let count = self
            .document
            .raw
            .borrow_mut()
            .replace(&query, &value, all, self.find.options);
        match count {
            -2 => self.fail("Replacement must fit in a 1 MiB text file."),
            ..0 => self.fail("Finish the current edit before replacing text."),
            0 => self.update_find(0),
            n => {
                self.capture();
                self.update_find(if all { 2 } else { 1 });
                window.set_window_edited(self.projects.iter().any(Project::dirty));
                if all {
                    self.focus_surface(window, cx);
                    self.tell(format!(
                        "Replaced {n} matches. {} to undo.",
                        keys::hint("⌘Z", "Ctrl+Z")
                    ));
                }
            }
        }
    }

    fn switch(&mut self, case: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_some() {
            self.switch_search(case, window, cx);
        } else if self.finds_in() == Some(Surface::Document) {
            self.find.options.switch(case);
            self.update_find(4);
            cx.notify();
        }
    }

    pub fn run_find(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(cmd, Command::MatchCase | Command::WholeWord) {
            if !self.decision_pending(window) {
                self.switch(matches!(cmd, Command::MatchCase), window, cx);
            }
            return;
        }
        if matches!(cmd, Command::Close) {
            let surface = self.find.surface;
            self.close_find();
            match surface {
                Some(Surface::Terminal) => window.focus(&self.terminal_focus, cx),
                Some(Surface::Document) => self.focus_surface(window, cx),
                Some(Surface::Conversation) => {
                    window.focus(&self.transcript.view.focus_handle(cx), cx)
                }
                _ => self.focus_editor(window, cx),
            }
            return;
        }
        if self.input.is_some() || self.confirming {
            return;
        }
        if matches!(cmd, Command::ReplaceOne | Command::ReplaceAll) {
            self.replace_matches(matches!(cmd, Command::ReplaceAll), window, cx);
            return;
        }
        let replace = matches!(cmd, Command::ShowReplace);
        let use_selection = matches!(cmd, Command::Selection);
        if use_selection {
            if !self.project().editing()
                || self.work().expanded
                || !self.document.focused(window, cx)
            {
                self.tell("Select text in the file or its review first.");
                return;
            }
            let text = self.document.text();
            let Some(query) = self
                .document
                .selection()
                .and_then(|range| text.get(range))
                .filter(|s| {
                    s.len() <= 4096 && !s.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'])
                })
            else {
                self.tell("Select up to 4 KiB of text on one line to find it.");
                return;
            };
            self.find
                .field
                .set(query, (6, "Find"), query.encode_utf16().count(), "", cx);
        }
        let opening = replace || use_selection || matches!(cmd, Command::Show | Command::Output);
        let select = matches!(cmd, Command::SelectOutput);
        let refresh = select || matches!(cmd, Command::Output);
        let grid =
            self.work().panel && (self.work().expanded || self.terminal_focus.is_focused(window));
        if replace {
            if !self.project().editing() || self.project().review || self.work().expanded {
                self.tell("Open a file in the editor to replace text.");
                return;
            }
            if self.find.replacement.is_none() {
                self.close_find();
                let field = Editor::new(window, cx);
                #[cfg(axio_appkit)]
                {
                    Self::reserve(areas::Text::Other, &field.view);
                    field.set_scale(self.text_size.factor());
                }
                #[cfg(axio_appkit)]
                field.view.reserve_action::<CloseFind>();
                #[cfg(axio_appkit)]
                field.view.reserve_action::<ReplaceOne>();
                let query = self.find.field.text();
                let value = self
                    .project()
                    .search
                    .last_replace
                    .as_ref()
                    .filter(|(last, _)| last == &query)
                    .map_or("", |(_, value)| value.as_str());
                field.set(
                    value,
                    (11, "Replace with"),
                    value.encode_utf16().count(),
                    "",
                    cx,
                );
                self.find.surface = Some(Surface::Document);
                self.find.replacement = Some(field);
            }
        } else if refresh || (grid && self.find.output.is_none()) {
            let Some(shell) = self.work().shell() else {
                return;
            };
            let text = terminal::retained_text(shell.parser.screen());
            self.close_find();
            let reader = Editor::new(window, cx);
            #[cfg(axio_appkit)]
            {
                Self::reserve(areas::Text::Other, &reader.view);
                reader.set_scale(self.text_size.factor());
            }
            #[cfg(axio_appkit)]
            reader.view.reserve_action::<CloseFind>();
            reader.set(&text, (9, "Terminal output"), usize::MAX, "", cx);
            self.find.output = Some(reader);
            self.find.surface = Some(Surface::Terminal);
        } else if self.finds_in().is_none()
            || (opening
                && !window
                    .focused(cx)
                    .is_some_and(|at| self.of_find(&at, window, cx))
                && !(self.find.replacement.is_some() && self.document.focused(window, cx))
                && !self
                    .find
                    .output
                    .as_ref()
                    .is_some_and(|r| r.focused(window, cx)))
        {
            self.close_find();
            let file = self.project().editing();
            let chat = self.project().chat().has_messages();
            let target =
                if file && (self.document.focused(window, cx) || !chat || self.compact(window)) {
                    Surface::Document
                } else if !chat || (self.compact(window) && self.project().dock.is_some()) {
                    self.tell("Open a file or a conversation to search.");
                    return;
                } else if self.transcript.focused(window, cx) {
                    Surface::Conversation
                } else {
                    Surface::Prompt
                };
            self.find.surface = Some(target);
            #[cfg(not(axio_appkit))]
            self.transcript.searching(target != Surface::Document);
            #[cfg(axio_appkit)]
            unsafe {
                axio_transcript_searching(self.transcript.raw.as_ptr(), target != Surface::Document)
            };
        }
        if self.find_pages().is_some() && matches!(cmd, Command::Next | Command::Previous) {
            self.step_pages(matches!(cmd, Command::Next), window, cx);
        } else {
            self.update_find(match cmd {
                Command::Next => 1,
                Command::Previous => -1,
                _ => 2,
            });
        }
        // Set GPUI focus in the same event as opening Find. A keystroke can
        // arrive before the native field attaches on the following frame.
        let field = if select {
            self.find.output.as_ref().unwrap()
        } else {
            &self.find.field
        };
        window.focus(&field.view.focus_handle(cx), cx);
        #[cfg(not(axio_appkit))]
        field.focus_text();
        if select || opening {
            field.select_all();
        }
        #[cfg(axio_appkit)]
        {
            let this = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                let _ = this.update(cx, |app, cx| {
                    if select
                        && let Some(reader) = &app.find.output
                        && reader.focused(window, cx)
                    {
                        reader.focus_text();
                        // SAFETY: the output snapshot owns the read-only native text.
                        unsafe { axio_select_output(reader.raw.as_ptr()) };
                    } else if app.find.surface.is_some() && app.find.field.focused(window, cx) {
                        app.find.field.focus_text();
                    }
                });
            });
        }
    }
}
