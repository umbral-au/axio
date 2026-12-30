//! What the commands of this part do.
use super::Command;
use crate::*;
use rules::{OnList, OnPage, Rules};

impl areas::Act for Command {
    fn rules(&self, open: &rules::Open) -> Rules {
        Rules {
            list: match self {
                Command::Lines | Command::CommitStaged => OnList::Stays,
                _ => OnList::Closes,
            },
            page: match self {
                Command::Toggle if open.dock == Some(Dock::Changes) => {
                    OnPage::Focuses(keys::Region::Dock)
                }
                _ => OnPage::Closes,
            },
            records_place: matches!(self, Command::Open(..)),
            once: matches!(self, Command::PullRequest(_)),
            ..Rules::default()
        }
    }

    fn icon(&self) -> ui::Icon {
        match self {
            Command::CompareScope(_) | Command::Toggle | Command::Lines | Command::Open(..) => {
                ui::Icon::Diff
            }
            _ => ui::Icon::Search,
        }
    }

    fn ready(&self, app: &mut Axio, window: &mut Window, cx: &mut Context<Axio>) -> Option<Held> {
        match self {
            Command::ReviewCommit(message) => {
                app.review_commit(message.clone(), window, cx);
                return None;
            }
            Command::CommentLine(_) => {
                if app.index == 0 || app.work().expanded || app.decision_pending(window) {
                    return None;
                }
                if app.voice.active.is_some() {
                    app.tell("Finish the voice input before commenting on a line.");
                    cx.notify();
                    return None;
                }
                #[cfg(feature = "voice-local")]
                if app.recording || app.voice.hands_free.is_some() {
                    app.tell("Finish the voice input before commenting on a line.");
                    cx.notify();
                    return None;
                }
            }
            _ => {}
        }
        Some(Held::default())
    }
}

pub struct Here;

impl areas::Area for Here {
    fn turn(&self, cmd: crate::Command, app: &Axio, window: &Window, cx: &App) -> crate::Command {
        app.pull_key(cmd, window, cx)
    }
}

impl Axio {
    /// Whether the file has to be shown again.
    pub fn run_changes(
        &mut self,
        cmd: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut reload = false;
        match cmd {
            Command::ReviewCommit(_) => unreachable!(),
            Command::IndexFile(target) => self.review_file((*target).clone(), window, cx),
            Command::Lines => self.open_changed_lines(window, cx),
            Command::CommitStaged => self.open_commit_message(window, cx),
            Command::AddPatch(target) => {
                if !self.confirming && !self.work().expanded && self.index != 0 {
                    let block = self.project().patch_context(self.index, &target);
                    self.append_to_draft(block, "Patch added", window, cx);
                }
            }
            Command::CommentLine(target) => {
                let block = self.project().comment_context(self.index, &target);
                if self.append_to_draft(block, "Line added", window, cx) {
                    self.tell("Line added to the draft. Type your comment below it.");
                }
            }
            Command::PullRequest(action) => self.pull_request(action, window, cx),
            Command::Toggle if self.index == 0 => self.pick(false, window, cx),
            Command::Toggle => self.toggle_dock(Dock::Changes, window, cx),
            Command::Open(owner, at) => {
                if self.index == owner {
                    match self.project_mut().open_change(&at) {
                        Ok(line) => {
                            self.display(window, cx);
                            if !self.document.jump_to(line, 1) {
                                self.tell("The line is outside the editor.");
                            }
                        }
                        Err(e) => self.fail(e.to_string()),
                    }
                }
            }
            Command::CompareScope(scope) => {
                if self.index != 0 && !self.project().changes.comparing {
                    let p = self.project_mut();
                    p.work.expanded = false;
                    p.dock = Some(Dock::Changes);
                    p.changes.scope = scope;
                    p.changes.reference = None;
                    self.compare(window, cx);
                    self.focus_editor(window, cx);
                } else if self.project().changes.comparing {
                    self.tell("Finish the current comparison first.");
                }
            }
            Command::Compare => self.compare(window, cx),
            Command::ReviewDraft(path) => reload = self.project_mut().review_draft(&path),
            Command::Patch(i) => {
                self.project_mut().open_row(i);
                // A patch that was being read can have held a newer list back.
                self.refresh_changes(window, cx);
            }
            Command::PatchPage(target) => {
                let owner = self.index;
                if self.project_mut().turn_page(owner, &target) {
                    self.project().show_patch();
                } else {
                    self.tell("The comparison changed. Check the file again.");
                }
            }
        }
        reload
    }
}
