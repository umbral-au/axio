//! Opens a folder as a project, or shows it if it is open already.
use crate::*;

impl Axio {
    pub(crate) fn open(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match Project::open(path) {
            Ok(mut p) => {
                // Finish both lookups while the previous project still owns them.
                self.close_find();
                self.finish_picker();
                self.page = None;
                self.index = if let Some(i) = self
                    .projects
                    .iter()
                    .position(|existing| existing.root == p.root)
                {
                    i
                } else {
                    p.check_recovery();
                    self.add_project(p, window, cx)
                };
                let home = group::home(&self.projects, self.index);
                self.projects[home].collapsed = false;
                self.list_chats(self.index, cx);
                self.refresh_branch(self.index, cx);
                if changes::worktrees::lost::lost(&self.project().root) {
                    self.show_way_back(window, cx);
                }
                self.project_mut().review = false;
                self.layout.sidebar = true;
                true
            }
            Err(e) => {
                self.fail(e.to_string());
                false
            }
        }
    }

    pub(crate) fn pick(&mut self, terminal: bool, window: &mut Window, cx: &mut Context<Self>) {
        let move_draft = !terminal && self.index == 0 && !self.project().chat().note.is_empty();
        if !ask::allowed() {
            return;
        }
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                if move_draft {
                    "Move draft here"
                } else {
                    "Open project"
                }
                .into(),
            ),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = selection.await;
            let _ = this.update_in(cx, move |app, window, cx| match result {
                Ok(Ok(Some(paths))) if !paths.is_empty() => {
                    app.capture();
                    let opened = app.open(&paths[0], window, cx);
                    if opened && !project::in_git(&app.project().root) {
                        app.tell("This folder isn't in Git: a command's changes have no simple way back.");
                    }
                    if move_draft && app.index!=0 && opened {
                        let (scratch,rest)=app.projects.split_at_mut(1);
                        let target=&mut rest[app.index-1];
                        let moved=target.take_draft(&mut scratch[0]);
                        target.dock=None;
                        target.work.expanded=false;
                        if !moved{
                            app.tell("This project has a draft. Your first draft is still in Scratchpad.");
                        }
                    }
                    app.display(window, cx);
                    if terminal && app.index != 0 && opened {
                        app.show_terminal(window, cx);
                    }
                }
                Ok(Ok(_)) => {}
                _ => {
                    app.fail("Could not open the folder picker.");
                    cx.notify()
                }
            });
        })
        .detach();
    }
}
