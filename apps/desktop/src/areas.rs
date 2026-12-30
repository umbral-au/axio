//! The parts of the app that answer for themselves. Each has a folder or a file of
//! its own and one line in every list here.
use super::*;
use gpui::Div;
use rules::{Open, Rules};

/// What a command says about itself. The defaults fit most of them.
pub trait Act {
    /// Another command that this one stands for at the moment.
    fn stands_for(&self, _: &Axio) -> Option<Command> {
        None
    }
    fn rules(&self, _: &Open) -> Rules {
        Rules::default()
    }
    /// The mark of a row that runs it.
    fn icon(&self) -> ui::Icon {
        ui::Icon::Search
    }
    /// Whether to go on, asked while everything is still open. A click can come
    /// from rows that were painted before the list changed. A command that closes
    /// things itself does its work here.
    fn ready(&self, _: &mut Axio, _: &mut Window, _: &mut Context<Axio>) -> bool {
        true
    }
}

/// What a part read before anything closed, for its own command.
#[derive(Default)]
pub struct Held {
    /// The line and column behind a file's name in Quick open.
    pub position: Option<(usize, usize)>,
    /// The row in Files that had the keyboard, and whether it is a folder.
    pub row: Option<(String, bool)>,
    /// The words in the search of the chats.
    pub search: Option<String>,
}

impl Command {
    /// The part that a command belongs to, once it has moved there.
    pub fn of(&self) -> Option<&dyn Act> {
        match self {
            Self::Find(cmd) => Some(cmd),
            Self::ProjectSearch(cmd) => Some(cmd),
            Self::Commits(cmd) => Some(cmd),
            _ => None,
        }
    }
}

/// A row of Commands: its words, its keys and what it does. The list there says
/// where it stands, since the order decides between two equal matches.
pub type Row = (&'static str, &'static str, Command);

/// What a part adds to the window.
pub trait Area {
    fn keys(&self) -> Vec<KeyBinding>;
    /// What Keyboard shortcuts calls an action, or a place where keys work, if
    /// the name does not say it.
    fn title(&self, _: &str) -> Option<&'static str> {
        None
    }
    /// Has the root of the window listen to its actions.
    fn hear(&self, root: Div, cx: &mut Context<Axio>) -> Div;
    /// Keys the app answers itself while a native text has the keyboard.
    #[cfg(axio_appkit)]
    fn reserve(&self, _: Text, _: &gpui::NativeView) {}
    /// Its texts on screen, which follow the text size.
    #[cfg(axio_appkit)]
    fn texts<'a>(&self, _: &'a Axio) -> Vec<&'a Editor> {
        vec![]
    }
}

/// The native texts in which other keys work.
#[cfg(axio_appkit)]
#[derive(Clone, Copy, PartialEq)]
pub enum Text {
    File,
    Other,
}

pub const AREAS: &[&dyn Area] = &[&find::Here, &search::Here];

pub fn keys() -> Vec<KeyBinding> {
    AREAS.iter().flat_map(|area| area.keys()).collect()
}

pub fn title(name: &str) -> Option<&'static str> {
    AREAS.iter().find_map(|area| area.title(name))
}

#[cfg(axio_appkit)]
pub fn texts(app: &Axio) -> impl Iterator<Item = &Editor> {
    AREAS.iter().flat_map(move |area| area.texts(app))
}

pub fn hear(root: Div, cx: &mut Context<Axio>) -> Div {
    AREAS.iter().fold(root, |root, area| area.hear(root, cx))
}
