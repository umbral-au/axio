//! What the commands of this part do.
use super::Command;
use crate::*;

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
            Command::CommitStaged | Command::Lines => {
                self.open_picker(crate::Command::Changes(cmd), window, cx)
            }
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
                if self.index != 0 && !self.project().comparing {
                    let p = self.project_mut();
                    p.work.expanded = false;
                    p.dock = Some(Dock::Changes);
                    p.change_scope = scope;
                    p.reference = None;
                    self.compare(window, cx);
                    self.focus_editor(window, cx);
                } else if self.project().comparing {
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
