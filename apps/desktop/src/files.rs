//! Create a folder, or move or delete one file, from Files and the command
//! list. The project module checks every path again before it changes disk.
mod go_to;
mod outline;
pub(crate) mod quick;
mod refresh;
mod view;

use super::*;
pub(crate) use go_to::GoTo;
pub use outline::SymbolJump;
use project::Target;
use rules::{OnList, OnPage, Rules};
#[cfg(test)]
pub(crate) use view::tab_titles;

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

impl areas::Act for Command {
    fn rules(&self, open: &rules::Open) -> Rules {
        Rules {
            list: match self {
                Command::ToggleWrap if open.settings => OnList::Refreshes,
                Command::QuickOpen
                | Command::New
                | Command::Create(..)
                | Command::NewFolder
                | Command::CreateFolder(..)
                | Command::MoveTo(..)
                | Command::GoToLine
                | Command::JumpTo(..)
                | Command::GoToSymbol
                | Command::JumpToSymbol(_) => OnList::Stays,
                _ => OnList::Closes,
            },
            page: match self {
                Command::ToggleWrap if open.settings => OnPage::Stays,
                Command::QuickOpen => OnPage::Stays,
                Command::Close => OnPage::Ends,
                Command::Toggle if open.dock == Some(Dock::Files) => {
                    OnPage::Focuses(keys::Region::Dock)
                }
                _ => OnPage::Closes,
            },
            keeps_find: match self {
                Command::EditLines(..) => true,
                Command::Save | Command::SaveAll => open.editing && !open.review,
                _ => false,
            },
            records_place: matches!(
                self,
                Command::Open(_)
                    | Command::OpenAt(..)
                    | Command::Reopen
                    | Command::JumpTo(..)
                    | Command::JumpToSymbol(_)
                    | Command::Create(..)
            ),
            reveals_editor: matches!(self, Command::Editor | Command::Focus | Command::Close),
            ..Rules::default()
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::Create(..) | Command::New | Command::Open(_) | Command::Focus => {
                ui::Icon::File
            }
            Command::NewFolder | Command::CreateFolder(..) | Command::Toggle => ui::Icon::Folder,
            Command::Delete => ui::Icon::Close,
            Command::GoToLine
            | Command::JumpTo(..)
            | Command::GoToSymbol
            | Command::JumpToSymbol(_) => ui::Icon::Location,
            Command::LocationBack => ui::Icon::Back,
            Command::LocationForward => ui::Icon::Forward,
            Command::Move | Command::MoveTo(..) => ui::Icon::Pen,
            _ => ui::Icon::Search,
        }
    }

    fn ready(&self, app: &mut Axio, window: &mut Window, cx: &mut Context<Axio>) -> Option<Held> {
        let mut held = Held::default();
        match self {
            // Check before prepare can cancel a hold, clear the input or silence a reply.
            Command::JumpToSymbol(jump) if !app.check_symbol(jump, window, cx) => return None,
            Command::GoToSymbol => {
                if app.decision_pending(window) {
                    return None;
                }
                if app.line_target().is_none() {
                    app.tell("Open a file and finish composing text to go to a symbol.");
                    cx.notify();
                    return None;
                }
            }
            Command::EditLines(_, target)
                if app.decision_pending(window) || app.line_target().as_ref() != Some(target) =>
            {
                return None;
            }
            Command::Create(owner, path)
                if app.index != *owner
                    || !app
                        .picker
                        .as_ref()
                        .is_some_and(|p| p.creating == Some(*owner))
                    || app.field.text() != *path =>
            {
                return None;
            }
            Command::CreateFolder(..) | Command::MoveTo(..) if !app.naming_current(self) => {
                return None;
            }
            Command::Move | Command::Delete => held.row = app.focused_row(window, cx),
            Command::JumpTo(owner, path, line, column)
                if *owner != app.index
                    || !app.project().editing()
                    || app.project().review
                    || app.project().active.as_ref() != Some(path)
                    || !app
                        .picker
                        .as_ref()
                        .is_some_and(|p| p.shown::<GoTo>().is_some())
                    || picker::line_column(&app.field.text()) != Some((*line, *column)) =>
            {
                return None;
            }
            Command::OpenAt(_, line, column) => held.position = Some((*line, *column)),
            Command::Open(_) => held.position = app.picker.as_ref().and_then(|p| p.position),
            _ => {}
        }
        Some(held)
    }
}

pub struct Here;

impl areas::Area for Here {}

impl Axio {
    /// Whether there is no editor location to go to that way, and says so. Asked
    /// once the list and the page have closed, before anything else ends.
    pub fn lacks_location(&mut self, cmd: &crate::Command, cx: &mut Context<Self>) -> bool {
        let forward = match cmd {
            crate::Command::Files(Command::LocationBack) => false,
            crate::Command::Files(Command::LocationForward) => true,
            _ => return false,
        };
        if self.project().navigation.can_go(forward) {
            return false;
        }
        self.tell(if forward {
            "No later editor location."
        } else {
            "No earlier editor location."
        });
        cx.notify();
        true
    }

    /// Whether the file has to be shown again. Nothing if the command stopped before its end.
    pub fn run_files(
        &mut self,
        cmd: Command,
        held: Held,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let Held { position, row, .. } = held;
        let mut reload = false;
        match cmd {
            Command::Create(_, name) => match self.project_mut().create_file(&name) {
                Ok(()) => {
                    self.dismiss_picker(window, cx);
                    self.document.forget(&self.file_key());
                    self.tell(format!("Created {name}"));
                    reload = true;
                }
                Err(error) => self.fail(format!("Could not create the file. {error}")),
            },
            Command::CreateFolder(_, name) => self.create_folder(&name, window, cx),
            Command::MoveTo(_, target, to) => self.confirm_move(target, to, window, cx),
            Command::QuickOpen | Command::New | Command::NewFolder if self.index == 0 => {
                self.pick(false, window, cx)
            }
            Command::Move | Command::MoveRow(_) | Command::Delete | Command::DeleteRow(_)
                if self.index == 0 =>
            {
                self.tell("Open a project first.")
            }
            Command::Move => self.manage_focused(false, row, window, cx),
            Command::Delete => self.manage_focused(true, row, window, cx),
            Command::MoveRow(path) => self.name_file(&path, window, cx),
            Command::DeleteRow(path) => self.confirm_delete(&path, window, cx),
            Command::JumpToSymbol(jump) => {
                let selection = self.project().current().and_then(|buffer| {
                    project::Selection::from_bytes(&buffer.text, jump.range, false)
                });
                self.dismiss_picker(window, cx);
                if !selection.is_some_and(|at| self.document.restore_location(at)) {
                    self.tell("Couldn’t select that symbol. Try Find in File.");
                }
                self.focus_surface(window, cx);
            }
            Command::JumpTo(_, _, line, column) => {
                if self.document.jump_to(line, column) {
                    self.dismiss_picker(window, cx);
                    self.focus_surface(window, cx);
                } else if let Some(picker) = &mut self.picker {
                    picker.reject_position();
                    self.field.select_all();
                }
            }
            Command::GoToLine => self.open_go_to(window, cx),
            Command::GoToSymbol => self.open_outline(window, cx),
            Command::QuickOpen | Command::New | Command::NewFolder => {
                self.open_picker(crate::Command::Files(cmd), window, cx)
            }
            Command::EditLines(action, target) => {
                let text = self.document.text();
                match project::lines::plan(&text, &target.path, target.selection, action) {
                    Ok(edit) => {
                        if self.document.edit_lines(target.revision, edit) {
                            self.capture();
                            self.focus_surface(window, cx);
                        } else {
                            self.tell("Finish editing before changing lines.");
                        }
                    }
                    Err(message) => self.tell(message),
                }
            }
            Command::Toggle if self.index == 0 => self.pick(false, window, cx),
            Command::Toggle => self.toggle_dock(Dock::Files, window, cx),
            Command::Editor => {
                self.project_mut().dock = Some(Dock::Editor);
                reload = true;
            }
            Command::LocationBack | Command::LocationForward => {
                match self
                    .project_mut()
                    .navigate(matches!(cmd, Command::LocationForward))
                {
                    Ok(Some(at)) => {
                        self.display(window, cx);
                        if !self.document.restore_location(at) {
                            self.tell("This editor position is unavailable.");
                        }
                    }
                    Ok(None) => self.tell("No more editor locations."),
                    Err(e) => self.tell(e),
                }
            }
            Command::Reopen => match self.project_mut().reopen_file() {
                Ok((selection, skipped)) => {
                    self.display(window, cx);
                    if let Some(at) = selection {
                        self.document.restore_location(at);
                    }
                    if skipped > 0 {
                        self.tell(format!(
                            "Skipped {skipped} unavailable. Try again when the files return."
                        ));
                    }
                }
                Err(message) => self.tell(message),
            },
            Command::Previous | Command::Next => {
                let file = self.project().adjacent(matches!(cmd, Command::Next));
                if let Some(name) = file {
                    self.act(
                        crate::Command::Files(Command::Open(name.to_owned())),
                        window,
                        cx,
                    );
                } else {
                    self.tell(keys::hint(
                        "Open a file with ⌘P.",
                        "Open a file with Ctrl+P.",
                    ));
                }
            }
            Command::ResolveUnavailable(owner, file) => {
                if owner == self.index
                    && self.project().active.as_ref() == Some(&file)
                    && self
                        .project()
                        .current()
                        .is_some_and(|b| b.conflict == Some(project::Conflict::Unavailable))
                {
                    self.resolve_file(window, cx);
                }
            }
            Command::Close if self.project().editing() => {
                let key = self.file_key();
                match self.project_mut().close_file() {
                    Ok(()) => {
                        self.document.forget(&key);
                        reload = true;
                    }
                    Err(_)
                        if self.project().current().is_some_and(|b| {
                            b.dirty() || b.conflict == Some(project::Conflict::Unavailable)
                        }) =>
                    {
                        self.resolve_file(window, cx);
                    }
                    Err(e) => self.fail(e.to_string()),
                }
            }
            Command::Close => self.tell("No file in the editor."),
            Command::Open(name) | Command::OpenAt(name, _, _) => {
                match self.project_mut().select(&name) {
                    Ok(()) => {
                        self.work_mut().expanded = false;
                        self.project_mut().dock = Some(Dock::Editor);
                        self.project_mut().review = false;
                        if let Some((line, column)) = position {
                            self.display(window, cx);
                            if !self.document.jump_to(line, column) {
                                self.tell(format!("No position at line {line}, column {column}."));
                            }
                        } else {
                            reload = true
                        }
                    }
                    Err(e) => self.fail(e.to_string()),
                }
            }
            Command::Folder(dir) => {
                let p = self.project_mut();
                if let Err(e) = p.files.toggle(&p.root, &dir) {
                    self.fail(e.to_string())
                } else {
                    p.file_scan = None;
                }
            }
            Command::Reload => {
                if self.project().editing() {
                    self.confirm_reload(window, cx)
                }
            }
            Command::Focus if self.index == 0 => self.pick(false, window, cx),
            Command::Focus if self.project().editing() && !self.work().expanded => {
                self.focus_region(keys::Region::Dock, window, cx);
            }
            Command::Focus => {
                self.work_mut().expanded = false;
                if self.project().active.is_some() {
                    self.project_mut().dock = Some(Dock::Editor);
                    reload = true;
                } else {
                    self.project_mut().dock = Some(Dock::Files);
                    window.focus(&self.file_browser.focus, cx);
                }
            }
            Command::CombineEdits(owner, name) => {
                if self.index != owner
                    || !self.project().editing()
                    || self.project().review
                    || self.project().active.as_ref() != Some(&name)
                {
                    return None;
                }
                if self.project_mut().check_disk() {
                    self.tell("The file changed again. Check the latest version first.");
                    cx.notify();
                    return None;
                }
                let buf = self.project().current()?;
                let Some(project::Conflict::Changed(disk)) = &buf.conflict else {
                    return None;
                };
                if buf.recovered_base.is_some() {
                    return None;
                }
                let Some(at) = self.document.location() else {
                    self.tell("Finish editing, then try again.");
                    cx.notify();
                    return None;
                };
                let Some((text, selection)) =
                    project::combine_at(&buf.original, &buf.text, disk, at)
                else {
                    self.fail("Could not safely separate these edits. Review or save a copy.");
                    cx.notify();
                    return None;
                };
                if self.document.combine(&text, &buf.original, disk, selection) {
                    let disk = disk.clone();
                    let buf = self.project_mut().buffers.get_mut(&name).unwrap();
                    buf.original = disk;
                    buf.text = text;
                    buf.keep_history = false;
                    buf.conflict = None;
                    self.tell("Combined in the editor. Review before saving.");
                } else {
                    self.fail("Finish editing, then try again.");
                }
            }
            Command::Review => {
                if self.project().active.is_some() {
                    self.project_mut().check_disk();
                    self.project_mut().review = !self.project().review;
                    self.project_mut().dock = Some(Dock::Editor);
                    self.work_mut().expanded = false;
                    reload = true
                }
            }
            Command::ToggleWrap => {
                self.unwrapped = !self.unwrapped;
                if self.project().editing() && !self.project().review {
                    self.document.wrap(!self.unwrapped);
                }
                self.tell(if self.unwrapped {
                    "Line wrapping off"
                } else {
                    "Line wrapping on"
                });
            }
            Command::CloseOtherSaved => {
                let closed = self.project_mut().close_other_saved();
                for name in &closed {
                    self.document.forget(&format!("file {} {name}", self.index));
                }
                self.tell(format!("Closed {} saved tabs", closed.len()));
            }
            Command::SaveAll => {
                let result = self.project_mut().save_all();
                self.sync_saved_file();
                self.project_mut().stale |= work::outdates(work::Activity::Saved);
                match result {
                    Ok(0) => self.tell("All files are up to date"),
                    Ok(n) => {
                        reload = self.project().review;
                        self.project_mut().review = false;
                        self.tell(format!("Saved {n} file{}", if n == 1 { "" } else { "s" }));
                    }
                    Err(e) => self.fail(e.to_string()),
                }
            }
            Command::Save if self.project().saves_file() => {
                match self.project_mut().save() {
                    Ok(()) => {
                        self.sync_saved_file();
                        let p = self.project();
                        reload = p.review && p.editing();
                        if p.editing() {
                            self.tell("Saved to disk");
                        } else {
                            // The file is out of sight, so say which one it was.
                            self.tell(format!("Saved {}", p.active.as_deref().unwrap()));
                        }
                        self.project_mut().stale |= work::outdates(work::Activity::Saved);
                        self.project_mut().review = false
                    }
                    Err(e) => self.fail(e.to_string()),
                }
            }
            Command::CopyTo | Command::Save => self.copy_to(crate::Command::Files(cmd), window, cx),
        }
        Some(reload)
    }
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
    pub fn naming_current(&self, cmd: &Command) -> bool {
        let (owner, path) = match cmd {
            Command::CreateFolder(owner, path) | Command::MoveTo(owner, _, path) => (owner, path),
            _ => return true,
        };
        let expected = match cmd {
            Command::MoveTo(_, target, _) => Naming::Move(*owner, target.clone()),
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
                let cmd = Command::MoveTo(owner, target, to);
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

    fn move_file(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        let Command::MoveTo(owner, target, to) = cmd else {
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
