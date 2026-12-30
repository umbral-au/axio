//! The parts of the app that answer for themselves. Each has a folder or a file of
//! its own and one line in every list here.
use super::*;
use gpui::Div;
use rules::{Open, Rules};

/// What a command says about itself. The defaults fit most of them.
pub trait Act {
    fn rules(&self, _: &Open) -> Rules {
        Rules::default()
    }
    /// The mark of a row that runs it.
    fn icon(&self) -> ui::Icon {
        ui::Icon::Search
    }
    /// What it needs from before anything closes, or nothing if it ends here. A
    /// click can come from rows that were painted before the list changed. A
    /// command that closes things itself does its work here.
    fn ready(&self, _: &mut Axio, _: &mut Window, _: &mut Context<Axio>) -> Option<Held> {
        Some(Held::default())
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
    /// The recording's destination before switching chats stops the microphone.
    pub voice_chat: Option<(usize, usize)>,
}

impl Command {
    /// The part that a command belongs to. The others belong to the window.
    pub fn of(&self) -> Option<&dyn Act> {
        match self {
            Self::Files(cmd) => Some(cmd),
            Self::Changes(cmd) => Some(cmd),
            Self::Terminal(cmd) => Some(cmd),
            Self::Voice(cmd) => Some(cmd),
            Self::Models(cmd) => Some(cmd),
            Self::Worktrees(cmd) => Some(cmd),
            Self::Activity(cmd) => Some(cmd),
            Self::Settings(cmd) => Some(cmd),
            Self::Turns(cmd) => Some(cmd),
            Self::Chats(cmd) => Some(cmd),
            Self::Prompt(cmd) => Some(cmd),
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
    /// Another command that this one stands for at the moment.
    fn turn(&self, cmd: Command, _: &Axio, _: &Window, _: &App) -> Command {
        cmd
    }
    fn keys(&self) -> Vec<KeyBinding> {
        vec![]
    }
    /// What Keyboard shortcuts calls an action, or a place where keys work, if
    /// the name does not say it.
    fn title(&self, _: &str) -> Option<&'static str> {
        None
    }
    /// Has the root of the window listen to its actions.
    fn hear(&self, root: Div, _: &mut Context<Axio>) -> Div {
        root
    }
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

pub const AREAS: &[&dyn Area] = &[
    &files::Here,
    &changes::Here,
    &terminal::Here,
    &voice::Here,
    &models::Here,
    &worktrees::Here,
    &activity::Here,
    &settings::Here,
    &turns::Here,
    &chats::Here,
    &prompt::Here,
    &find::Here,
    &search::Here,
];

pub fn turn(cmd: Command, app: &Axio, window: &Window, cx: &App) -> Command {
    AREAS
        .iter()
        .fold(cmd, |cmd, area| area.turn(cmd, app, window, cx))
}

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
