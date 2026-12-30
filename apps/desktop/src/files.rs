//! Create a folder, or move or delete one file, from Files and the command
//! list. The project module checks every path again before it changes disk.
use super::*;
use project::Target;

#[derive(Clone)]
pub enum Command {
    QuickOpen,
    New,
    Create(usize, String),
    NewFolder,
    CreateFolder(usize, String),
    Move,
    MoveRow(String),
    MoveTo(usize, project::Target, String),
    Delete,
    DeleteRow(String),
    EditLines(project::lines::Action, project::lines::Target),
    Toggle,
    Editor,
    Open(String),
    OpenAt(String, usize, usize),
    Folder(String),
    Save,
    SaveAll,
    CloseOtherSaved,
    ToggleWrap,
    CopyTo,
    GoToLine,
    JumpTo(usize, String, usize, usize),
    GoToSymbol,
    JumpToSymbol(picker::SymbolJump),
    LocationBack,
    LocationForward,
    Next,
    Previous,
    Close,
    ResolveUnavailable(usize, String),
    Reopen,
    Review,
    CombineEdits(usize, String),
    Focus,
    Reload,
}

// What the open path field is for. Only this field can start its command.
#[derive(Clone, PartialEq)]
pub enum Naming {
    Folder(usize),
    Move(usize, Target),
}

impl Naming {
    pub fn from_command(cmd: &crate::Command, project: usize) -> Option<Self> {
        match cmd {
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

impl Axio {
    // A click can arrive from an earlier paint. The field must still be open
    // for the same file and still hold the path that the row showed.
    pub fn naming_current(&self, cmd: &crate::Command) -> bool {
        let (owner, path) = match cmd {
            crate::Command::Files(Command::CreateFolder(owner, path))
            | crate::Command::Files(Command::MoveTo(owner, _, path)) => (owner, path),
            _ => return true,
        };
        let expected = match cmd {
            crate::Command::Files(Command::MoveTo(_, target, _)) => {
                Naming::Move(*owner, target.clone())
            }
            _ => Naming::Folder(*owner),
        };
        self.index == *owner
            && self.picker.as_ref().and_then(|p| p.naming.as_ref()) == Some(&expected)
            && self.field.text() == *path
    }

    // The row with the keyboard in Files, before a picker takes the focus.
    pub fn focused_row(&self, window: &Window, cx: &App) -> Option<(String, bool)> {
        if let Some(picker) = &self.picker {
            return picker.row.clone();
        }
        let p = self.project();
        if p.dock != Some(Dock::Files) {
            return None;
        }
        let (path, folder) = p.row(self.file_browser.focused_index(window, cx)?)?;
        Some((path.to_owned(), folder))
    }

    pub fn manage_focused(
        &mut self,
        delete: bool,
        row: Option<(String, bool)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = match row {
            Some((_, true)) => {
                self.tell("Choose a file. Axio does not move or delete folders.");
                return;
            }
            Some((path, false)) => Some(path),
            None => self.project().active.clone(),
        };
        match path {
            Some(path) if delete => self.confirm_delete(&path, window, cx),
            Some(path) => self.name_file(&path, window, cx),
            None => self.tell("Open a file or focus one in Files first."),
        }
    }

    pub fn name_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        match self.project().target(path) {
            Ok(target) => {
                let cmd =
                    crate::Command::Files(Command::MoveTo(self.index, target, path.to_owned()));
                self.open_picker(cmd, window, cx);
            }
            Err(error) => self.fail(format!("Could not choose {path}. {error}")),
        }
    }

    pub fn create_folder(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.project_mut().create_folder(name) {
            self.fail(format!("Could not create the folder. {error}"));
            return;
        }
        self.dismiss_picker(window, cx);
        self.work_mut().expanded = false;
        self.project_mut().dock = Some(Dock::Files);
        self.focus_file_row(format!("folder-{name}"), window, cx);
        self.tell(format!("Created folder {name}"));
    }

    fn focus_file_row(&self, row: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.project().dock == Some(Dock::Files) {
            window.focus(&self.file_browser.focus, cx);
            self.file_browser.focus_row(row);
        }
    }

    pub fn confirm_move(
        &mut self,
        target: Target,
        to: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) {
            return;
        }
        if let Err(error) = self.project().check_move(&target, &to) {
            self.fail(format!("Could not move the file. {error}"));
            return;
        }
        let owner = self.index;
        let root = self.project().root.clone();
        let detail = format!(
            "Project\n{}\n\nFrom\n{}\n\nTo\n{to}\n\nOpen tabs and unsaved edits follow the file. Links and imports in other files are not updated.",
            root.display(),
            target.path
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            "Move this file?",
            Some(&detail),
            &[
                PromptButton::cancel("Cancel"),
                PromptButton::new("Move file"),
            ],
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let accepted = matches!(answer.await, Ok(1));
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                let cmd = crate::Command::Files(Command::MoveTo(owner, target, to));
                if accepted {
                    if app.naming_current(&cmd) && app.project().root == root {
                        app.move_file(cmd, window, cx);
                    } else {
                        app.fail("The path or project changed. Nothing was moved.");
                    }
                } else if app.picker.is_some() {
                    window.focus(&app.field.view.focus_handle(cx), cx);
                    app.field.focus_text();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn move_file(&mut self, cmd: crate::Command, window: &mut Window, cx: &mut Context<Self>) {
        let crate::Command::Files(Command::MoveTo(owner, target, to)) = cmd else {
            return;
        };
        self.capture();
        if let Err(error) = self.project_mut().move_file(&target, &to) {
            self.fail(format!("Could not move the file. {error}"));
            return;
        }
        // The undo history belongs to the file, so it takes the new path too.
        self.document.rename(
            &format!("file {owner} {}", target.path),
            &format!("file {owner} {to}"),
        );
        self.dismiss_picker(window, cx);
        self.after_file_change(format!("file-{to}"), window, cx);
        self.tell(format!("Moved {} to {to}", target.path));
    }

    pub fn confirm_delete(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        let checked = self.project().target(path);
        let target = match checked.and_then(|t| self.project_mut().check_delete(&t).map(|()| t)) {
            Ok(target) => target,
            Err(error) => {
                self.fail(format!("Could not delete {path}. {error}"));
                return;
            }
        };
        let owner = self.index;
        let root = self.project().root.clone();
        let detail = format!(
            "Project\n{}\n\nFile\n{path}\n\nThis permanently deletes the file from disk. It does not go to the Trash and Axio cannot restore it.",
            root.display()
        );
        let answer = decision::ask_or(
            "Keep file",
            "Delete this file?",
            &detail,
            vec![("Delete file", ())],
            window,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let accepted = answer.await.is_some();
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                if accepted {
                    if app.index == owner && app.project().root == root {
                        app.delete_file(&target, window, cx);
                    } else {
                        app.fail("The project changed. Nothing was deleted.");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn delete_file(&mut self, target: &Target, window: &mut Window, cx: &mut Context<Self>) {
        // An edit can arrive while the question is open. It blocks the delete.
        self.capture();
        if let Err(error) = self.project_mut().delete_file(target) {
            self.fail(format!("Could not delete {}. {error}", target.path));
            return;
        }
        let key = format!("file {} {}", self.index, target.path);
        self.document.forget(&key);
        self.after_file_change(String::new(), window, cx);
        self.tell(format!("Deleted {}", target.path));
    }

    // Write recovery copies under the new path now. A crash before the next
    // scheduled copy would otherwise offer edits for a path that is gone.
    fn after_file_change(&self, row: String, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.project().flush_recovery(false);
        if self.project().editing() {
            self.display(window, cx);
        }
        self.focus_file_row(row, window, cx);
        window.set_window_edited(self.projects.iter().any(Project::dirty));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_field_only_offers_a_complete_new_path_for_its_own_file() {
        let root = project::fixture();
        let p = Project::open(&root).unwrap();
        let target = p.target("src/clock.rs").unwrap();
        let naming = Naming::Move(1, target.clone());
        for path in ["", "  ", "src/", "src/clock.rs", "bad\nname"] {
            assert!(naming.choice(path).is_none(), "{path:?}");
        }
        let (label, _, cmd) = naming.choice("src/tide.rs").unwrap();
        assert_eq!(label, "Move to src/tide.rs");
        assert!(
            matches!(&cmd, crate::Command::Files(Command::MoveTo(1, t, to)) if *t == target && to == "src/tide.rs")
        );
        assert!(Naming::from_command(&cmd, 2) == Some(naming));
        let folder = Naming::from_command(&crate::Command::Files(Command::NewFolder), 2).unwrap();
        assert!(folder.choice("src/").is_none());
        assert!(matches!(
            folder.choice("src/夜"),
            Some((_, _, crate::Command::Files(Command::CreateFolder(2, path)))) if path == "src/夜"
        ));
    }

    #[test]
    fn a_rename_starts_before_the_extension() {
        assert_eq!(Naming::cursor("src/clock.rs"), 9);
        assert_eq!(Naming::cursor("🌊/tide.test.md"), 12);
        assert_eq!(Naming::cursor("a.b/Makefile"), 12);
    }
}
