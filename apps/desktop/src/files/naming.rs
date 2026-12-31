use super::{Command, Target};
use crate::*;
use picker::{Entry, List, Picker, Rows, list::Fill};
use std::borrow::Cow;

// What the open path field is for. Only this field can start its command.
#[derive(Clone, PartialEq)]
pub enum Naming {
    File(usize),
    Folder(usize),
    Move(usize, Target),
}

impl Naming {
    pub fn from_command(cmd: &crate::Command, project: usize) -> Option<Self> {
        match cmd {
            crate::Command::Files(Command::New) => Some(Self::File(project)),
            crate::Command::Files(Command::NewFolder) => Some(Self::Folder(project)),
            crate::Command::Files(Command::MoveTo(owner, target, _)) => {
                Some(Self::Move(*owner, target.clone()))
            }
            _ => None,
        }
    }

    pub fn choice(&self, path: &str) -> Option<(String, &'static str, crate::Command)> {
        if path.trim().is_empty() || path.ends_with('/') || path.chars().any(char::is_control) {
            return None;
        }
        match self {
            Self::File(owner) => Some((
                format!("Create {path}"),
                "Empty file",
                crate::Command::Files(Command::Create(*owner, path.into())),
            )),
            Self::Folder(owner) => Some((
                format!("Create {path}"),
                "Folder",
                crate::Command::Files(Command::CreateFolder(*owner, path.into())),
            )),
            Self::Move(_, target) if target.path == path => None,
            Self::Move(owner, target) => Some((
                format!("Move to {path}"),
                "Asks first",
                crate::Command::Files(Command::MoveTo(*owner, target.clone(), path.into())),
            )),
        }
    }

    // Start before the extension, since a rename usually keeps it.
    pub fn cursor(path: &str) -> usize {
        let name = path.rfind('/').map_or(0, |i| i + 1);
        let end = path[name..]
            .rfind('.')
            .filter(|i| *i > 0)
            .map_or(path.len(), |i| name + i);
        path[..end].encode_utf16().count()
    }
}

impl List for Naming {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        match self {
            Self::File(_) => "New file",
            Self::Folder(_) => "New folder",
            Self::Move(..) => "Rename or move file",
        }
        .into()
    }

    fn value_field(&self) -> bool {
        true
    }

    fn field(&self) -> (i32, &'static str) {
        match self {
            Self::File(_) => (14, "New file path"),
            Self::Folder(_) => (20, "New folder path"),
            Self::Move(..) => (21, "New path for this file"),
        }
    }

    fn caret(&self, text: &str) -> Option<usize> {
        Some(match self {
            Self::File(_) | Self::Folder(_) => text.encode_utf16().count(),
            Self::Move(..) => Self::cursor(text),
        })
    }

    fn count(&self, _: &Rows, _: &Axio) -> Option<Cow<'static, str>> {
        Some("".into())
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        match self {
            Self::File(_) => "Enter a file name or a project path in an existing folder.",
            Self::Folder(_) => "Enter a folder name or a path inside an existing folder.",
            Self::Move(..) => "Enter a new name, or a project path in an existing folder.",
        }
    }

    fn returns(&self) -> Option<&'static str> {
        Some(match self {
            Self::File(_) | Self::Folder(_) => "↵  Create",
            Self::Move(..) => "↵  Review move",
        })
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some(picker) = &mut app.picker {
                picker.fill_naming(&app.field.text());
            }
        })
    }
}

impl Picker {
    pub(crate) fn creating(&self) -> Option<usize> {
        match self.shown::<Naming>()? {
            (Naming::File(owner), _) => Some(*owner),
            _ => None,
        }
    }

    pub(crate) fn fill_naming(&mut self, query: &str) {
        let Some((naming, rows)) = self.shown_mut::<Naming>() else {
            return;
        };
        let choice = naming.choice(query);
        rows.selected = 0;
        rows.entries.clear();
        rows.entries
            .extend(choice.map(|(label, hint, cmd)| Entry::new(label, hint, cmd)));
        rows.total = rows.entries.len();
        rows.matches = (0..rows.total).collect();
    }
}

impl Axio {
    fn new_path_prefix(&self, window: &Window, cx: &App) -> String {
        let focused = self.file_browser.focused_index(window, cx);
        let folder = self.project().new_file_folder(focused);
        if folder.as_os_str().is_empty() {
            String::new()
        } else {
            format!("{}/", project::relative_name(folder))
        }
    }

    pub(super) fn open_naming(
        &mut self,
        cmd: crate::Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let Some(naming) = Naming::from_command(&cmd, self.index) else {
            return;
        };
        let initial = match &naming {
            Naming::Move(_, target) => target.path.clone(),
            Naming::File(_) | Naming::Folder(_) => self.new_path_prefix(window, cx),
        };
        self.show_list(naming, &initial, back, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;

    #[test]
    fn a_path_field_never_falls_back_to_a_file_or_command() {
        let root = project::fixture();
        let target = Project::open(&root).unwrap().target("README.md").unwrap();
        let mut picker = Picker::with(files::Naming::Move(1, target), Rows::default());
        picker.fill_naming("README.md");
        assert!(picker.choice().is_none());
        picker.fill_naming("docs.md");
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::MoveTo(1, _, to))) if to == "docs.md")
        );
        picker.fill_naming("src/");
        assert!(picker.choice().is_none() && picker.total == 0);
    }
}
