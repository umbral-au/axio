//! A second field and a separate confirmation of the resolved destination.
use super::branches::{CHECKOUT, Choice, Purpose};
use super::launch::Launch;
use super::setup::SetUp;
use crate::picker::{Entry, Lifts, List, Picker, Place, Rows, folded, list::Fill};
use crate::theme::STATUS_WARNING_FG;
use crate::ui::muted;
use crate::*;
use changes::Reference;
use changes::worktrees::{setup, task};
use std::{borrow::Cow, sync::Arc};

struct Name {
    base: Arc<Choice>,
    // The prompt that waits for this task's name.
    launch: Option<Arc<Launch>>,
    error: Option<(String, &'static str)>,
}

impl List for Name {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "New branch name".into()
    }

    fn value_field(&self) -> bool {
        true
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Review")
    }

    fn field(&self) -> (i32, &'static str) {
        (27, "New branch name")
    }

    fn count(&self, rows: &Rows, app: &Axio) -> Option<Cow<'static, str>> {
        let message = if rows.loading.is_some() {
            if app.creating_worktree {
                "Creating worktree…"
            } else {
                "Checking worktree…"
            }
        } else {
            ""
        };
        Some(message.into())
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "Name the new branch. Git will use the same name for a folder beside this project."
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some((list, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                list.search(rows, &app.field.text());
            }
        })
    }

    fn leads_on(&self) -> bool {
        false
    }

    fn add(&self, place: Place, to: gpui::Div, app: &Axio, _: &mut Context<Axio>) -> gpui::Div {
        if place != Place::Note {
            return to;
        }
        let error = self
            .error
            .as_ref()
            .filter(|(name, _)| name == &app.field.text());
        let hint = error.map_or_else(
            || format!("Start from {}", self.base.label()),
            |(_, m)| m.to_string(),
        );
        to.child(muted(hint).when(error.is_some(), |s| s.text_color(STATUS_WARNING_FG)))
    }
}

impl Name {
    fn search(&self, rows: &mut Rows, query: &str) {
        rows.entries.clear();
        if !query.is_empty() && rows.loading.is_none() && !query.chars().any(char::is_control) {
            rows.entries.push(Entry::new(
                format!("Review new worktree from {}…", self.base.label()),
                "Confirm first",
                Command::Worktrees(crate::worktrees::Command::ReviewTask(
                    self.base.clone(),
                    query.to_owned(),
                )),
            ));
        }
        rows.selected = 0;
        rows.total = rows.entries.len();
        rows.matches = (0..rows.total).collect();
    }
}

#[cfg(feature = "navigation-trial")]
impl Picker {
    pub(crate) fn task_error(&self) -> Option<&(String, &'static str)> {
        let (list, _) = self.shown::<Name>()?;
        list.error.as_ref()
    }
}

impl Axio {
    fn naming(&mut self) -> Option<(&mut Name, &mut Rows)> {
        self.picker.as_mut()?.shown_mut::<Name>()
    }

    pub(super) fn name_launch(
        &mut self,
        launch: Arc<Launch>,
        name: String,
        error: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = Name {
            base: Choice::current(&self.project().root),
            launch: Some(launch),
            error: error.map(|message| (name.clone(), message)),
        };
        let mut rows = Rows::default();
        list.search(&mut rows, &name);
        let field = list.field();
        self.focus_editor(window, cx);
        self.show_choice(Picker::with(list, rows), &name, field, window, cx);
        cx.notify();
    }

    pub fn pick_base(&mut self, at: Arc<Choice>, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) || self.project().root != at.root {
            return;
        }
        let Some(p) = &mut self.picker else { return };
        if p.loading.is_some()
            || p.query.as_ref() != Some(&folded(&self.field.text()))
            || !p.matches.iter().any(
                |&i| matches!(&p.entries[i].command, Command::Worktrees(crate::worktrees::Command::PickBase(b)) if Arc::ptr_eq(b, &at)),
            )
        {
            return;
        }
        match p.shown::<Purpose>().map(|(&purpose, _)| purpose) {
            Some(Purpose::NewTask) => {
                let list = Name {
                    base: at,
                    launch: None,
                    error: None,
                };
                list.search(&mut p.rows, "");
                self.turn_into(list, "", Lifts::Use, cx);
                self.field.focus_text();
            }
            Some(Purpose::Compare) => {
                let Some(branch) = &at.branch else {
                    return;
                };
                return self.compare_with(Reference::Branch(branch.clone()), window, cx);
            }
            None => return,
        }
        cx.notify();
    }

    /// Closes the list and shows what changed since this branch or in this commit.
    pub fn compare_with(
        &mut self,
        reference: Reference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_picker(window, cx);
        if self.project().changes.comparing {
            self.tell("Finish the current comparison first.");
        } else {
            self.prepare(&Command::Changes(changes::Command::Compare));
            let project = self.project_mut();
            project.work.expanded = false;
            project.dock = Some(Dock::Changes);
            project.changes.scope = changes::Scope::All;
            project.changes.reference = Some(Arc::new(reference));
            self.compare(window, cx);
            self.focus_editor(window, cx);
        }
        cx.notify();
    }

    fn still_naming(&self, at: &Arc<Choice>, name: &str) -> bool {
        self.project().root == at.root
            && self.field.text() == name
            && self
                .picker
                .as_ref()
                .and_then(|p| p.shown::<Name>())
                .is_some_and(|(list, _)| Arc::ptr_eq(&list.base, at))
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
        let Some((list, rows)) = self.naming() else {
            return;
        };
        if rows.loading.is_some() {
            return;
        }
        if let Some(launch) = list.launch.clone() {
            self.dismiss_picker(window, cx);
            self.review_launch(launch, Some(name), window, cx);
            return;
        }
        if let Some(why) = busy {
            list.error = Some((name, why));
            cx.notify();
            return;
        }
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        rows.loading = Some(token);
        list.error = None;
        list.search(rows, &name);
        let revision = self.field.revision();
        let chosen = at.clone();
        let input = name.clone();
        let check = cx.background_executor().spawn(async move {
            let branch = chosen.branch.as_ref();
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
                let text = app.field.text();
                let Some((list, rows)) = app.naming() else {
                    return;
                };
                rows.loading = None;
                list.search(rows, &text);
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
                                if let Some((list, _)) = app.naming() {
                                    list.error = Some((name, why));
                                }
                            }
                        }
                    }
                    Err(message) => {
                        if let Some((list, _)) = app.naming() {
                            list.error = Some((name, message));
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
                if let Some((list, rows)) = app.naming() {
                    rows.loading = Some(Arc::new(()));
                    list.search(rows, &name);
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
                if let Some((list, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Name>())
                    && Arc::ptr_eq(&list.base, &at)
                {
                    rows.loading = None;
                    list.search(rows, &app.field.text());
                }
                match result {
                    Ok(made) if current && !app.decision_pending(w) => {
                        app.dismiss_picker(w, cx);
                        app.prepare(&Command::Chats(chats::Command::Pick));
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
                        if current && let Some((list, _)) = app.naming() {
                            list.error = Some((name, message));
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
