//! Finds a phrase across the files of a project.
use super::*;
use files::quick::files;
use keys::{bind, shortcut};
use picker::{Entry, Rows};
use rules::{OnList, OnPage, Rules};
use std::sync::Arc;
mod list;
pub mod replace;
mod results;
mod scan;
mod view;
pub use list::Found;
pub use results::Results;
pub use scan::{Hit, Location};
pub(crate) use scan::{Scan, newline, valid_query};

actions!(
    axio,
    [
        ProjectSearch,
        NextResult,
        PreviousResult,
        PreviewProjectReplace,
        ApplyProjectReplace
    ]
);

#[derive(Clone)]
pub enum Command {
    Open,
    Next,
    Previous,
    /// A row of the list.
    Hit(Hit),
    /// Replacing what the list shows, or taking that back.
    Edit(replace::Action),
}

pub const FIND: areas::Row = (
    "Find in project",
    keys::hint("⇧⌘F", "Ctrl+Shift+F"),
    crate::Command::ProjectSearch(Command::Open),
);
pub const NEXT: areas::Row = (
    "Next project result",
    "F4",
    crate::Command::ProjectSearch(Command::Next),
);
pub const PREVIOUS: areas::Row = (
    "Previous project result",
    keys::hint("⇧F4", "Shift+F4"),
    crate::Command::ProjectSearch(Command::Previous),
);

impl areas::Act for Command {
    fn rules(&self, _: &rules::Open) -> Rules {
        match self {
            Command::Open => Rules {
                list: OnList::Stays,
                page: OnPage::Stays,
                ..Rules::default()
            },
            Command::Edit(action) => Rules {
                list: OnList::Stays,
                once: matches!(action, replace::Action::Apply(_)),
                ..Rules::default()
            },
            _ => Rules {
                records_place: true,
                ..Rules::default()
            },
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::Hit(_) => ui::Icon::File,
            _ => ui::Icon::Search,
        }
    }

    fn ready(&self, app: &mut Axio, _: &mut Window, _: &mut Context<Axio>) -> Option<Held> {
        match self {
            Command::Hit(hit) if !app.remember_hit(hit) => None,
            _ => Some(Held::default()),
        }
    }
}

pub struct Here;

impl areas::Area for Here {
    fn keys(&self) -> Vec<KeyBinding> {
        vec![
            bind(shortcut!("shift-f"), ProjectSearch, None),
            bind("f4", NextResult, Some("!Terminal && !Picker")),
            bind("shift-f4", PreviousResult, Some("!Terminal && !Picker")),
            bind(
                shortcut!("alt-f"),
                PreviewProjectReplace,
                Some("ProjectFind"),
            ),
            bind(
                shortcut!("enter"),
                ApplyProjectReplace,
                Some("ProjectReplace"),
            ),
        ]
    }

    fn title(&self, name: &str) -> Option<&'static str> {
        Some(match name {
            "NextResult" => "Next project search result",
            "PreviousResult" => "Previous project search result",
            "PreviewProjectReplace" => "Preview replacements",
            "ApplyProjectReplace" => "Review selected edits",
            "ProjectFind" => "Find in project",
            "ProjectReplace" => "Project replacement preview",
            _ => return None,
        })
    }

    fn hear(&self, root: gpui::Div, cx: &mut Context<Axio>) -> gpui::Div {
        macro_rules! handle {
            ($action:ty, $cmd:ident) => {
                cx.listener(|app, _: &$action, window, cx| {
                    app.act(crate::Command::ProjectSearch(Command::$cmd), window, cx)
                })
            };
        }
        root.on_action(handle!(ProjectSearch, Open))
            .on_action(handle!(NextResult, Next))
            .on_action(handle!(PreviousResult, Previous))
            .on_action(cx.listener(|app, _: &PreviewProjectReplace, window, cx| {
                app.request_replace(window, cx);
            }))
            .on_action(cx.listener(|app, _: &ApplyProjectReplace, window, cx| {
                if let Some(panel) = app.picker.as_ref().and_then(|p| p.preview.as_ref()) {
                    app.act(panel.review(), window, cx);
                }
            }))
    }

    #[cfg(axio_appkit)]
    fn reserve(&self, _: areas::Text, native: &gpui::NativeView) {
        native.reserve_action::<ProjectSearch>();
        native.reserve_action::<NextResult>();
        native.reserve_action::<PreviousResult>();
    }
}

/// What the last search of one project found, and how to undo its replacing.
#[derive(Default)]
pub struct Latest {
    pub results: Option<Results>,
    pub undo_replace: Option<Arc<replace::Batch>>,
    pub last_replace: Option<(String, String)>,
}

impl Axio {
    pub fn run_search(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Command::Open if self.index == 0 => self.pick(false, window, cx),
            Command::Open => self.open_search(window, cx),
            Command::Next | Command::Previous if self.index == 0 => {
                self.tell("Open a project to find text across files.");
            }
            Command::Next => self.open_result(1, window, cx),
            Command::Previous => self.open_result(-1, window, cx),
            Command::Hit(_) => self.open_result(0, window, cx),
            Command::Edit(action) => self.project_edit(action, window, cx),
        }
    }
}
