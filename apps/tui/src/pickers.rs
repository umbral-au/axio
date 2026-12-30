//! The picker over the editor, and what its keys do.

use axio_term::{KeyCode, Modifiers, Notice};

use super::sessions::Sessions;
use super::worker::Job;
use super::{Session, appearance, history, jobs, models, palette, status, themes, undo, workspace};

/// The picker open over the editor.
pub(super) enum Picker {
    Workspace(workspace::Workspace),
    Appearance(appearance::Preview),
    Themes(themes::Themes),
    StatusFields(status::Editor),
    Palette(palette::Palette),
    /// `/branch`: the picked row, newest prompt first.
    Branch(usize),
    /// Ctrl+O: the picked activity row, newest first.
    Details(usize),
    Copy {
        blocks: Vec<(usize, String)>,
        picked: usize,
    },
    Jobs(jobs::View),
    Sessions(Sessions),
    Models(Box<models::Picker>),
    /// `/undo`: conflict prompt waiting for `r`, `d` or `Esc`.
    Undo(undo::Conflict),
    Changes(undo::List),
    /// Ctrl+R: a search of earlier prompts.
    Search(history::Search),
}

impl Session {
    pub(super) fn pick(&mut self, key: axio_term::Key) {
        let row = match &mut self.picker {
            Some(Picker::Workspace(view)) => {
                if matches!(key.code, KeyCode::F(3) | KeyCode::Char('q')) {
                    self.control.close();
                    self.picker = None;
                } else {
                    view.key(key.code, usize::from(self.inline.size().rows));
                }
                return;
            }
            Some(Picker::StatusFields(editor)) => {
                if key.code == KeyCode::Enter {
                    self.design.fields = Some(editor.fields);
                    self.design.status = "custom";
                    self.control.close();
                    self.picker = None;
                    self.transcript.notice(
                        Notice::Info,
                        "Status fields applied. Use /settings to save them.",
                    );
                } else {
                    editor.key(key.code);
                }
                return;
            }
            Some(Picker::Themes(themes)) => {
                if key.code == KeyCode::Enter {
                    let (name, pair) = themes.selected();
                    self.design.theme = "custom";
                    self.design.custom = Some(pair);
                    self.transcript
                        .presentation(self.design.appearance(), self.design.spacing == "compact");
                    self.transcript.notice(
                        Notice::Info,
                        &format!("Theme set to {name}. Use /settings to save it."),
                    );
                    self.control.close();
                    self.picker = None;
                } else {
                    themes.navigate(key.code);
                }
                return;
            }
            Some(Picker::Appearance(preview)) => {
                if key.code == KeyCode::Enter {
                    let (kind, message) = if let Some(profile) = &preview.target {
                        if self
                            .start
                            .places
                            .config
                            .as_deref()
                            .is_some_and(|dir| match profile {
                                appearance::Target::Profile(name) => {
                                    self.profiles.save(dir, name, self.design)
                                }
                                appearance::Target::Workspace => {
                                    self.profiles.save_workspace(dir, Some(self.design))
                                }
                            })
                        {
                            (
                                Notice::Info,
                                format!("Settings saved to {}.", profile.label()),
                            )
                        } else {
                            self.design = preview.initial;
                            (Notice::Failure, "Could not save settings. Preview reverted. Check the user appearance files or restart if another session changed it.".into())
                        }
                    } else {
                        (
                            Notice::Info,
                            "Appearance applied. Use /appearance save NAME to keep it.".into(),
                        )
                    };
                    let previous = preview.initial.layout;
                    self.control.close();
                    self.picker = None;
                    self.layout_changed(previous);
                    self.transcript
                        .presentation(self.design.appearance(), self.design.spacing == "compact");
                    self.transcript.notice(kind, &message);
                } else {
                    preview.edit(&mut self.design, key.code);
                }
                return;
            }
            Some(Picker::Palette(palette)) => {
                if let Some(command) = palette.key(key) {
                    self.picker = None;
                    self.control.close();
                    self.control.editor_mut().set_text(&command);
                }
                return;
            }
            Some(Picker::Branch(row)) => *row,
            Some(Picker::Search(search)) => {
                match (key.code, key.mods) {
                    (KeyCode::Char('r'), Modifiers::CTRL) => {
                        let count = search.matches(&self.prompts).len();
                        search.picked = (search.picked + 1).min(count.saturating_sub(1));
                    }
                    (KeyCode::Backspace, _) => search.edit(None),
                    (KeyCode::Char(c), Modifiers::NONE | Modifiers::SHIFT) => search.edit(Some(c)),
                    (KeyCode::Enter, _) => {
                        let found = search.matches(&self.prompts).get(search.picked).copied();
                        self.picker = None;
                        self.control.close();
                        if let Some(at) = found {
                            self.history
                                .select(&self.prompts, at, self.control.editor_mut());
                        }
                    }
                    (code, _) => {
                        let count = search.matches(&self.prompts).len();
                        if let Some(next) = palette::navigate(search.picked, count, code) {
                            search.picked = next;
                        }
                    }
                }
                return;
            }
            Some(Picker::Copy { blocks, picked }) => {
                if let Some(next) = palette::navigate(*picked, blocks.len(), key.code) {
                    *picked = next;
                } else if key == axio_term::Key::plain(KeyCode::Enter) {
                    let number = blocks[*picked].0;
                    self.picker = None;
                    self.control.close();
                    self.copy_reply(&number.to_string());
                }
                return;
            }
            Some(Picker::Details(row)) => {
                let row = *row;
                self.pick_details(row, key.code);
                return;
            }
            Some(Picker::Models(picker)) => {
                let (spec, save) = match picker.key(key) {
                    models::Action::Stay => return,
                    models::Action::Connect(name) => {
                        picker.connect(&name);
                        return;
                    }
                    models::Action::Use(spec) => (spec, false),
                    models::Action::Save(spec) => (spec, true),
                };
                self.picker = None;
                self.control.close();
                self.use_model(&spec, save);
                return;
            }
            Some(Picker::Jobs(view)) => {
                if key.code == KeyCode::Char('q') {
                    self.picker = None;
                    self.control.close();
                } else {
                    view.key(&self.monitor, key);
                }
                return;
            }
            Some(Picker::Sessions(sessions)) => {
                if let Some(id) = sessions.key(key) {
                    self.picker = None;
                    self.control.close();
                    self.resume(&id);
                }
                return;
            }
            Some(Picker::Changes(list)) => {
                if let Some(number) = list.key(key) {
                    self.picker = None;
                    self.control.close();
                    self.undo_command(undo::Request::Review(number));
                }
                return;
            }
            Some(Picker::Undo(conflict)) => {
                let action = conflict.key(key);
                match action {
                    undo::Action::Stay => return,
                    undo::Action::ShowDiff => {
                        let plan = Box::new(conflict.plan().clone());
                        self.send(Job::UndoChoice { plan, action });
                    }
                    undo::Action::RestoreClean => {
                        let plan = Box::new(conflict.plan().clone());
                        self.picker = None;
                        self.control.close();
                        self.pending_change = self
                            .send(Job::UndoChoice { plan, action })
                            .then_some("Restoring files…");
                    }
                }
                return;
            }
            None => return,
        };
        let count = self.prompts.len();
        if let Some(next) = palette::navigate(row, count, key.code) {
            self.picker = Some(Picker::Branch(next));
        } else if key.code == KeyCode::Enter {
            self.picker = None;
            self.control.close();
            let index = count - 1 - row;
            self.pending_change = self.send(Job::Branch(index)).then_some("Opening branch…");
        }
    }
}
