//! Adds pictures to the draft on screen, by paste, drop or a file dialog.
//! Each one is read in the background and keeps its place meanwhile.
use super::*;
use crate::{Axio, markdown, project::Chat};
use gpui::{
    App, ClipboardEntry, ClipboardItem, Context, FocusHandle, PathPromptOptions, ScrollHandle,
    Window,
};
use std::cell::Cell;
use std::path::PathBuf;

pub enum Source {
    File(PathBuf),
    Copied(Vec<u8>),
}

impl Source {
    fn read(self) -> Result<Picture, String> {
        match self {
            Self::Copied(bytes) => prepare(&bytes).map_err(str::to_owned),
            Self::File(path) => load(&path).map_err(|why| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                format!("{} was not added. {why}", markdown::clean(&name))
            }),
        }
    }
}

/// The pictures that a paste brings, unless it is meant as text. A copied
/// file brings its name as text as well.
pub fn copied(item: &ClipboardItem) -> Vec<Source> {
    let mut found = Vec::new();
    let mut text = false;
    for entry in item.entries() {
        match entry {
            ClipboardEntry::ExternalPaths(paths) if all_named(paths.paths()) => {
                return paths.paths().iter().cloned().map(Source::File).collect();
            }
            // One copied picture can come in several formats.
            ClipboardEntry::Image(image) if found.is_empty() => {
                found.push(Source::Copied(image.bytes.clone()));
            }
            ClipboardEntry::Image(_) => {}
            _ => text = true,
        }
    }
    if text { Vec::new() } else { found }
}

/// Where the row of pictures is scrolled to, and the button that removes
/// each one. A narrow window shows only some of them.
pub struct Shelf {
    pub scroll: ScrollHandle,
    pub remove: [FocusHandle; MOST],
    followed: Cell<Option<usize>>,
}

impl Shelf {
    pub fn new(cx: &mut App) -> Self {
        Self {
            scroll: ScrollHandle::default(),
            remove: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            followed: Cell::default(),
        }
    }

    fn focused(&self, window: &Window) -> Option<usize> {
        self.remove.iter().position(|h| h.is_focused(window))
    }

    /// Shows the button that the keyboard reached, once, so that the row can
    /// still be scrolled by hand.
    pub fn follow(&self, window: &Window) {
        let at = self.focused(window);
        if self.followed.replace(at) != at
            && let Some(at) = at
        {
            self.scroll.scroll_to_item(at);
        }
    }
}

pub fn all_named(paths: &[PathBuf]) -> bool {
    !paths.is_empty() && paths.iter().all(|path| named(path))
}

impl Axio {
    pub fn choose_pictures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_add_pictures() || !crate::ask::allowed() {
            return;
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add picture".into()),
        });
        // The dialog can outlive the chat it was opened for.
        let owner = self.project().chat().queue_version.clone();
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await;
            let _ = this.update(cx, |app, cx| match chosen {
                Ok(Ok(Some(paths))) if Arc::ptr_eq(&owner, &app.project().chat().queue_version) => {
                    app.add_pictures(paths.into_iter().map(Source::File).collect(), cx);
                }
                Ok(Ok(Some(_))) => app.tell("You moved to another chat. No picture was added."),
                Ok(Ok(None)) => {}
                _ => app.fail("Could not open the file picker."),
            });
        })
        .detach();
    }

    fn can_add_pictures(&mut self) -> bool {
        let can = self.project_composer() && !self.project().chat().archived;
        if !can {
            self.tell("Open a project chat to add a picture.");
        }
        can
    }

    /// Puts the pictures that the user pasted into the chat on screen. The next
    /// command can come before the text says that it changed.
    pub(crate) fn take_pasted(&mut self, cx: &mut Context<Self>) {
        let pasted = self.editor.take_pictures(cx);
        if !pasted.is_empty() {
            self.add_pictures(pasted, cx);
        }
    }

    pub fn add_pictures(&mut self, sources: Vec<Source>, cx: &mut Context<Self>) {
        cx.notify();
        if !self.can_add_pictures() {
            return;
        }
        let tray = &mut self.project_mut().chat_mut().pictures;
        let Some(places) = tray.reserve(sources.len()) else {
            return self.tell("One message can take up to 5 pictures. None was added.");
        };
        let last = tray.len().saturating_sub(1);
        self.shelf.scroll.scroll_to_item(last);
        cx.spawn(async move |this, cx| {
            for (place, source) in places.into_iter().zip(sources) {
                let read = cx.background_executor().spawn(async move { source.read() });
                let picture = read.await;
                let _ = this.update(cx, |app, cx| {
                    app.settle_picture(&place, picture);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Removes a picture. The focus stays in the row, or goes back to the
    /// prompt after the last one.
    pub fn remove_picture(&mut self, digest: &str, window: &mut Window, cx: &mut Context<Self>) {
        let tray = &mut self.project_mut().chat_mut().pictures;
        tray.remove(digest);
        let left = tray.len();
        if let Some(at) = self.shelf.focused(window) {
            match left.checked_sub(1) {
                Some(last) => window.focus(&self.shelf.remove[at.min(last)], cx),
                None => self.focus_editor(window, cx),
            }
        }
        self.tell("Picture removed.");
    }

    // The draft can have moved to another chat, or be gone.
    pub(crate) fn settle_picture(&mut self, place: &Arc<()>, picture: Result<Picture, String>) {
        let here = self.project().chat().pictures.holds(place).is_some();
        let chats = self.projects.iter_mut().flat_map(|p| &mut p.work.chats);
        let mut trays = chats.map(|chat: &mut Chat| &mut chat.pictures);
        let Some((tray, at)) = trays.find_map(|t| t.holds(place).map(|at| (t, at))) else {
            return;
        };
        if here {
            // It can end before a frame showed that it was on its way.
            self.send_key.came();
        }
        match picture {
            Err(why) => {
                tray.settle(at, None);
                self.fail(why);
            }
            Ok(picture) => {
                let added = tray.settle(at, Some(picture));
                // It is wider now than while it was read.
                if added && here {
                    self.shelf.scroll.scroll_to_item(at);
                }
                self.tell(if !added {
                    "That picture is already there."
                } else if self.project().drafts.is_some() {
                    "Picture added. Nothing sent. The draft's recovery copy leaves it out."
                } else {
                    "Picture added. Nothing sent."
                });
            }
        }
    }
}

#[test]
fn a_paste_is_a_picture_unless_it_brings_text() {
    use gpui::{ClipboardString, ExternalPaths, Image, ImageFormat};
    let image = || ClipboardEntry::Image(Image::from_bytes(ImageFormat::Png, b"one".to_vec()));
    let text = || ClipboardEntry::String(ClipboardString::new("words".into()));
    let files = |names: &[&str]| {
        ClipboardEntry::ExternalPaths(ExternalPaths(names.iter().map(Into::into).collect()))
    };
    let of = |entries| copied(&ClipboardItem { entries }).len();
    assert_eq!(of(vec![image()]), 1);
    assert_eq!(of(vec![image(), image()]), 1);
    // A spreadsheet or a browser offers both.
    assert_eq!(of(vec![text(), image()]), 0);
    assert_eq!(of(vec![files(&["a/Tide.PNG", "b.heic"]), text()]), 2);
    assert_eq!(of(vec![files(&["a.png", "notes.md"]), text()]), 0);
    assert_eq!(of(vec![text()]) + of(Vec::new()), 0);
}
