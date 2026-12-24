//! Only an explicit choice may open another folder. A Git listing can
//! contain paths outside the current project, even in an untrusted checkout.
use super::*;
use changes::worktrees::{self, Worktree};

pub struct Destination {
    root: PathBuf,
    pub row: Worktree,
    pub title: String,
}

impl Destination {
    fn new(root: &Path, row: Worktree) -> Self {
        let title = if row.branch.is_empty() {
            format!(
                "Detached · {}",
                row.head.chars().take(10).collect::<String>()
            )
        } else {
            row.branch.clone()
        };
        Self {
            root: root.into(),
            row,
            title,
        }
    }
}

impl Picker {
    fn shows(&self, at: &Arc<Destination>, query: &str) -> bool {
        self.worktrees
            && self.query.as_ref() == Some(&outline::folded(query))
            && self.matches.iter().any(|&i| {
                matches!(&self.entries[i].command,
                Command::VisitWorktree(row) if Arc::ptr_eq(row, at))
            })
    }

    fn fill_worktrees(
        &mut self,
        root: &Path,
        list: worktrees::Listing,
        projects: &[Project],
        query: &str,
    ) {
        self.loading = None;
        self.partial = list.skipped > 0;
        self.entries = list
            .rows
            .into_iter()
            .map(|row| {
                let current = worktrees::same(&row.path, root);
                let open = projects
                    .iter()
                    .find(|p| worktrees::same(&p.root, &row.path));
                let mut hint = if current {
                    "Current"
                } else if open.is_some() {
                    "In window"
                } else {
                    "Open project…"
                }
                .to_owned();
                if row.incomplete {
                    hint = "Incomplete checkout".into();
                } else if row.locked {
                    hint.push_str(" · Locked");
                }
                if open.is_some_and(Project::dirty) {
                    hint.push_str(" · Edited");
                }
                let target = Arc::new(Destination::new(root, row));
                let label = format!("{} · {}", target.title, target.row.path.display());
                let mut entry = Entry::new(label, &hint, Command::VisitWorktree(target.clone()));
                entry.searchable = outline::folded(&format!(
                    "{} {} {}",
                    target.row.branch,
                    if target.row.branch.is_empty() {
                        "detached"
                    } else {
                        ""
                    },
                    target.row.path.display()
                ))
                .replace('\\', "/");
                entry
            })
            .collect();
        self.query = None;
        self.search(query);
    }
}

impl Axio {
    pub(super) fn worktree_picker(&self, window: &mut Window, cx: &mut Context<Self>) -> Picker {
        let root = self.project().root.clone();
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        let folder = root.clone();
        let read = cx
            .background_executor()
            .spawn(async move { worktrees::list(&folder) });
        cx.spawn_in(window, async move |this, cx| {
            let listing = read.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if owner.upgrade().is_none() || app.project().root != root {
                    return;
                }
                let Some(picker) = app.picker.as_mut() else {
                    return;
                };
                match listing {
                    Ok(list) => {
                        picker.fill_worktrees(&root, list, &app.projects, &app.field.text())
                    }
                    Err(message) => {
                        app.dismiss_picker(w, cx);
                        app.fail(message);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        Picker {
            worktrees: true,
            loading: Some(token),
            ..Default::default()
        }
    }

    pub fn visit_worktree(
        &mut self,
        at: Arc<Destination>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window)
            || self.project().root != at.root
            || !self
                .picker
                .as_ref()
                .is_some_and(|p| p.loading.is_none() && p.shows(&at, &self.field.text()))
        {
            return;
        }
        if at.row.incomplete {
            self.dismiss_picker(window, cx);
            self.fail(
                "This worktree has not finished checking out. Check it in Git before opening it.",
            );
            cx.notify();
            return;
        }
        if worktrees::same(&at.row.path, &at.root) {
            self.dismiss_picker(window, cx);
            return;
        }
        let open = self
            .projects
            .iter()
            .position(|p| worktrees::same(&p.root, &at.row.path));
        if open.is_some() {
            self.check_worktree(at, open, window, cx);
            return;
        }
        let detail = format!(
            "{}\n{}\n\nCheck this folder before opening it as a separate project. Your current tabs and drafts stay here. No command or agent starts.",
            at.title,
            at.row.path.display()
        );
        let answer = window.prompt(
            PromptLevel::Info,
            "Open this worktree?",
            Some(&detail),
            &[
                PromptButton::cancel("Cancel"),
                PromptButton::new("Open project"),
            ],
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let allowed = matches!(answer.await, Ok(1));
            let _ = this.update_in(cx, |app, w, cx| {
                app.confirming = false;
                if allowed
                    && app.project().root == at.root
                    && app
                        .picker
                        .as_ref()
                        .is_some_and(|p| p.shows(&at, &app.field.text()))
                {
                    app.check_worktree(at, None, w, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn check_worktree(
        &mut self,
        at: Arc<Destination>,
        open: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        picker.loading = Some(token);
        let selection = picker.selected;
        let revision = self.field.revision();
        let selected = at.clone();
        let read = cx
            .background_executor()
            .spawn(async move { worktrees::verify(&selected.root, &selected.row) });
        cx.spawn_in(window, async move |this, cx| {
            let result = read.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if owner.upgrade().is_none() {
                    return;
                }
                let Some(picker) = app.picker.as_mut() else {
                    return;
                };
                picker.loading = None;
                cx.notify();
                if picker.selected != selection
                    || app.field.revision() != revision
                    || !picker.shows(&at, &app.field.text())
                    || app.project().root != at.root
                    || app.decision_pending(w)
                {
                    return;
                }
                app.dismiss_picker(w, cx);
                match result {
                    Err(message) => app.fail(message),
                    Ok(path) => {
                        if let Some(i) = open {
                            if app.projects.get(i).is_some_and(|p| p.root == path) {
                                app.act(Command::Project(i), w, cx);
                            } else {
                                app.tell("The open projects changed. Choose the worktree again.");
                            }
                        } else {
                            app.prepare(&Command::Pick);
                            app.end_composition();
                            app.open(&path, w, cx);
                            app.display(w, cx);
                        }
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn choices() -> Picker {
        let mut p = Picker {
            worktrees: true,
            ..Default::default()
        };
        let rows = [
            ("api-docs", "docs"),
            ("api", "source"),
            ("", "other"),
            ("", "private"),
        ]
        .map(|(name, suffix)| Worktree {
            branch: name.into(),
            path: Path::new("repositories").join("group").join(suffix),
            head: "abcde12345".repeat(4),
            locked: false,
            incomplete: false,
        });
        p.fill_worktrees(
            Path::new("root"),
            worktrees::Listing {
                rows: rows.into(),
                skipped: 0,
            },
            &[],
            "",
        );
        p
    }
    #[test]
    fn detached_worktree_labels_include_the_folder() {
        let p = choices();
        assert!(p.entries[2].label.contains("other"));
        assert!(p.entries[3].label.contains("private"));
        assert_ne!(p.entries[2].label, p.entries[3].label);
    }
    #[test]
    fn exact_branch_precedes_partial_matches_and_short_words_skip_hashes() {
        let mut p = choices();
        p.search("API");
        assert_eq!(p.matches, [1, 0]);
        p.search("abc");
        assert!(p.matches.is_empty());
        p.search("abcde1");
        assert_eq!(p.matches.len(), 4);
        p.search("group/source");
        assert_eq!(p.matches, [1]);
    }
}
