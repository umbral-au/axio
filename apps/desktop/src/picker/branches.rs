//! Choosing a comparison reads the repository. Creating a checkout needs
//! a second field and a separate confirmation of the resolved destination.
use super::setup::SetUp;
use super::*;
use changes::worktrees::{setup, task};
use changes::{Reference, branches, history};

pub(super) const CHECKOUT: &str = "Only committed files are checked out. Submodule folders stay empty. System and global Git settings are ignored, so line endings may differ.\n\nOnly proceed if you trust this repository. If Git stops, the branch and folder may remain.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    NewTask,
    Compare,
    History,
}

impl Purpose {
    pub fn title(self) -> &'static str {
        match self {
            Self::NewTask => "Start worktree from",
            Self::Compare => "Compare with local branch",
            Self::History => "Recent commits",
        }
    }
}

pub struct Choice {
    root: PathBuf,
    reference: Option<Reference>,
}

#[cfg(test)]
impl Choice {
    pub fn sample() -> Self {
        Self {
            root: "tide".into(),
            reference: None,
        }
    }
}

impl Choice {
    pub(super) fn current(root: &Path) -> Arc<Self> {
        Arc::new(Self {
            root: root.to_owned(),
            reference: None,
        })
    }
    pub fn label(&self) -> &str {
        match &self.reference {
            None => "Current commit",
            Some(Reference::Branch(b)) => &b.name,
            Some(Reference::Commit(c)) => &c.subject,
        }
    }
    fn entry(root: &Path, reference: Option<Reference>) -> Entry {
        let at = Arc::new(Self {
            root: root.to_owned(),
            reference,
        });
        let (hint, searchable) = match &at.reference {
            Some(Reference::Commit(c)) => (
                format!("{} · {}", &c.id[..10], c.date),
                format!("{} {} {}", c.id, c.date, c.subject),
            ),
            Some(Reference::Branch(b)) => (b.head[..10].to_owned(), b.name.clone()),
            None => ("HEAD".into(), at.label().to_owned()),
        };
        let mut entry = Entry::new(at.label().to_owned(), &hint, Command::PickBase(at.clone()));
        entry.searchable = outline::folded(&searchable);
        entry
    }
}

impl Axio {
    pub(super) fn branch_picker(
        &self,
        purpose: Purpose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Picker {
        let root = self.project().root.clone();
        let folder = root.clone();
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        let read = cx.background_executor().spawn(async move {
            if purpose == Purpose::History {
                history::list(&folder)
                    .map(|rows| rows.into_iter().map(Reference::Commit).collect::<Vec<_>>())
            } else {
                branches::list(&folder)
                    .map(|rows| rows.into_iter().map(Reference::Branch).collect())
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = read.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if owner.upgrade().is_none() || app.project().root != root {
                    return;
                }
                let Some(picker) = app.picker.as_mut() else {
                    return;
                };
                match result {
                    Ok(rows) => {
                        picker.loading = None;
                        if purpose == Purpose::NewTask {
                            picker.entries.push(Choice::entry(&root, None));
                        }
                        picker
                            .entries
                            .extend(rows.into_iter().map(|b| Choice::entry(&root, Some(b))));
                        picker.query = None;
                        picker.search(&app.field.text());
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
            branches: Some(purpose),
            rows: Rows {
                loading: Some(token),
                ..Default::default()
            },
            ..Picker::default()
        }
    }

    pub fn pick_base(&mut self, at: Arc<Choice>, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) || self.project().root != at.root {
            return;
        }
        let Some(p) = &mut self.picker else { return };
        if p.loading.is_some()
            || p.query.as_ref() != Some(&outline::folded(&self.field.text()))
            || !p.matches.iter().any(
                |&i| matches!(&p.entries[i].command, Command::PickBase(b) if Arc::ptr_eq(b, &at)),
            )
        {
            return;
        }
        match p.branches {
            Some(Purpose::NewTask) => {
                p.branches = None;
                p.task = Some(at);
                p.search("");
                self.field.set("", (27, "New branch name"), 0, "", cx);
                self.field.focus_text();
            }
            Some(Purpose::Compare | Purpose::History) => {
                let Some(reference) = &at.reference else {
                    return;
                };
                self.dismiss_picker(window, cx);
                if self.project().comparing {
                    self.tell("Finish the current comparison first.");
                } else {
                    self.prepare(&Command::Compare);
                    let project = self.project_mut();
                    project.work.expanded = false;
                    project.dock = Some(Dock::Changes);
                    project.change_scope = changes::Scope::All;
                    project.reference = Some(Arc::new(reference.clone()));
                    self.compare(window, cx);
                    self.focus_editor(window, cx);
                }
            }
            None => return,
        }
        cx.notify();
    }

    fn still_naming(&self, at: &Arc<Choice>, name: &str) -> bool {
        self.project().root == at.root
            && self.field.text() == name
            && self
                .picker
                .as_ref()
                .and_then(|p| p.task.as_ref())
                .is_some_and(|b| Arc::ptr_eq(b, at))
    }

    pub fn review_task(
        &mut self,
        at: Arc<Choice>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) || !self.still_naming(&at, &name) {
            return;
        }
        let busy = self.worktree_busy();
        let Some(p) = &mut self.picker else { return };
        if p.loading.is_some() {
            return;
        }
        if let Some(launch) = p.launch.clone() {
            self.dismiss_picker(window, cx);
            self.review_launch(launch, Some(name), window, cx);
            return;
        }
        if let Some(why) = busy {
            p.task_error = Some((name, why));
            cx.notify();
            return;
        }
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        p.loading = Some(token);
        p.task_error = None;
        p.search(&name);
        let revision = self.field.revision();
        let chosen = at.clone();
        let input = name.clone();
        let check = cx.background_executor().spawn(async move {
            let branch = match &chosen.reference {
                Some(Reference::Branch(b)) => Some(b),
                Some(Reference::Commit(_)) => return Err("Choose a starting branch."),
                None => None,
            };
            let base = branch.map_or("", |b| b.name.as_str());
            let plan = task::prepare(&chosen.root, &input, base)?;
            if branch.is_some_and(|b| b.head != plan.head) {
                return Err("The starting branch moved. Choose it again.");
            }
            Ok((plan, super::setup::plan(&chosen.root)?))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = check.await;
            let _ = this.update_in(cx, move |app, w, cx| {
                if owner.upgrade().is_none() {
                    return;
                }
                let Some(p) = &mut app.picker else { return };
                p.loading = None;
                p.search(&app.field.text());
                cx.notify();
                if app.field.revision() != revision
                    || app.decision_pending(w)
                    || !app.still_naming(&at, &name)
                {
                    return;
                }
                match result {
                    Ok((plan, setup)) => {
                        match super::setup::undecided(app.setting_up.as_ref(), &setup) {
                            None => app.confirm_task(at, plan, setup, w, cx),
                            Some(why) => {
                                if let Some(p) = &mut app.picker {
                                    p.task_error = Some((name, why));
                                }
                            }
                        }
                    }
                    Err(message) => {
                        if let Some(p) = &mut app.picker {
                            p.task_error = Some((name, message));
                        }
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn confirm_task(
        &mut self,
        at: Arc<Choice>,
        plan: task::Plan,
        setup: setup::Plan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut detail = format!(
            "New branch   {}\nStart from   {} · {}\nFolder   {}\n\n",
            plan.branch,
            at.label(),
            plan.head,
            plan.path.display()
        );
        if let Some(review) = setup.review() {
            detail.push_str(&format!("{review}\n\n"));
        }
        detail.push_str(CHECKOUT);
        // A yes also runs the command that sets it up.
        let answer = decision::ask(
            "Create and open this worktree?",
            &self.note_limit(detail),
            vec![("Create worktree", ())],
            window,
            cx,
        );
        self.confirming = true;
        let revision = self.field.revision();
        cx.spawn_in(window, async move |this, cx| {
            let allowed = answer.await.is_some();
            let name = plan.branch.clone();
            let start = this.update_in(cx, |app, w, cx| {
                app.confirming = false;
                cx.notify();
                if !allowed
                    || app.decision_pending(w)
                    || app.field.revision() != revision
                    || !app.still_naming(&at, &name)
                {
                    return false;
                }
                // Hold off quitting during Git's write. Moving to another project
                // must not pull the user back when the checkout completes.
                app.creating_worktree = true;
                if let Some(p) = &mut app.picker {
                    p.loading = Some(Arc::new(()));
                    p.search(&name);
                }
                true
            });
            if !matches!(start, Ok(true)) {
                return;
            }
            let task = plan.clone();
            let result = cx
                .background_executor()
                .spawn(async move { task::create(&task) })
                .await;
            let _ = this.update_in(cx, move |app, w, cx| {
                app.creating_worktree = false;
                let current = app.still_naming(&at, &name) && app.field.revision() == revision;
                if let Some(p) = &mut app.picker
                    && p.task.as_ref().is_some_and(|b| Arc::ptr_eq(b, &at))
                {
                    p.loading = None;
                    p.search(&app.field.text());
                }
                match result {
                    Ok(made) if current && !app.decision_pending(w) => {
                        app.dismiss_picker(w, cx);
                        app.prepare(&Command::Pick);
                        app.end_composition();
                        let open = app.open(&made.folder, w, cx);
                        if open {
                            app.display(w, cx);
                        }
                        if !setup.is_empty() {
                            let set_up = SetUp::new(made, setup, None);
                            app.begin_set_up(set_up, true, w, cx);
                        } else if open {
                            app.tell(format!("Created worktree on {name}."));
                        }
                    }
                    Ok(made) if !setup.is_empty() => {
                        app.begin_set_up(SetUp::new(made, setup, None), false, w, cx)
                    }
                    Ok(_) => app.tell(format!("Created {name}. Use Switch worktree to open it.")),
                    Err(message) => {
                        if current && let Some(p) = &mut app.picker {
                            p.task_error = Some((name, message));
                        } else {
                            app.fail(message);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[test]
fn history_search_reaches_the_hundredth_commit_by_title_date_or_id() {
    let mut picker = Picker {
        branches: Some(Purpose::History),
        rows: Rows {
            entries: (0..100)
                .map(|i| {
                    Choice::entry(
                        Path::new("project"),
                        Some(Reference::Commit(history::Commit {
                            subject: format!("Café on island {i}"),
                            date: if i == 99 { "2020-01-15" } else { "2020-01-16" }.into(),
                            id: format!("{i:040x}"),
                        })),
                    )
                })
                .collect(),
            ..Default::default()
        },
        ..Picker::default()
    };
    picker.search("");
    assert_eq!(picker.matches.len(), 100);
    assert!(picker.choice().is_none());
    for query in ["cafe\u{301} 99", "2020-01-15", "0000000000000063"] {
        picker.search(query);
        assert_eq!(picker.matches, [99]);
        assert!(matches!(picker.choice(), Some(Command::PickBase(_))));
    }
}
