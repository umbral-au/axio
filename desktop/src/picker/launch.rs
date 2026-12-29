//! Send the open prompt in a new worktree after one review. The prompt stays
//! in its chat until the engine has started, so a failure never moves it.
use super::branches::{CHECKOUT, Choice};
use super::models::{Check, Purpose};
use super::*;
use crate::pictures::Message;
use changes::worktrees::task;

const KEPT: &str = "Nothing sent. Your prompt is still in this chat.";
const WAIT: &str = "Wait for Git to finish creating the other worktree.";
const RULES_STAY: &str = "Some of this project's own Axio settings are not committed as they are now. They stay here, so any deny and ask rules in them do not apply in the new folder.";
const RULES_MISSING: &str =
    "this project's own Axio settings are not all there, so its deny and ask rules may not apply.";

pub(super) struct Launch {
    // The chat and the model choice that the review speaks for.
    check: Check,
    prompt: Message,
    // Only a scripted run has no plan.
    plan: Option<choice::Plan>,
}

/// What the review must tell the user, apart from the model.
struct Facts {
    task: task::Plan,
    /// The project has changes that stay behind.
    changed: bool,
    /// Some of the project's own Axio settings stay behind too.
    rules_stay: bool,
    /// Prompts here have recovery copies.
    recovery: bool,
    /// This chat may search the web.
    searches: bool,
}

/// A remembered choice was made with the project's own rules in force. If
/// some may stay behind, the user chooses again.
fn modes(agreed: Option<agent::Mode>, rules_stay: bool) -> Vec<agent::Mode> {
    use agent::Mode::*;
    match agreed {
        Some(mode) if !rules_stay => vec![mode],
        _ => vec![ReadOnly, Review, Alone],
    }
}

fn detail(facts: &Facts, modes: &[agent::Mode], plan: Option<&choice::Plan>) -> String {
    let task = &facts.task;
    let mut parts = vec![format!(
        "New branch   {}\nStart from   Current commit · {}\nFolder   {}",
        task.branch,
        task.head,
        task.path.display()
    )];
    parts.push(match modes {
        [mode] => format!(
            "In the new folder the agent {}, as in this chat.",
            match mode {
                agent::Mode::ReadOnly => "may only read files",
                agent::Mode::Review => "asks before each action",
                agent::Mode::Alone => "works without asking",
            }
        ),
        _ => "Choose what the agent may do in the new folder.".into(),
    });
    if facts.changed {
        parts.push("This project has uncommitted or unsaved changes. They stay here and are not in the new worktree.".into());
    }
    parts.push(work::ACCESS.into());
    if facts.rules_stay {
        parts.push(RULES_STAY.into());
    }
    match plan {
        Some(plan) => parts.extend([plan.detail(), work::PROVIDER.into()]),
        None => {
            parts.push("The local scripted provider will run through the bundled engine.".into())
        }
    }
    if facts.searches {
        parts.push("Web search is off in the new folder until you switch it on there.".into());
    }
    if facts.recovery {
        parts.push("Draft recovery is on here, so it turns on for the new folder too.".into());
    }
    parts.push(CHECKOUT.into());
    parts.push("Axio remembers what the agent may do in the new folder until you close that project. It asks again if you change provider.".into());
    parts.join("\n\n")
}

impl Axio {
    pub fn send_in_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        if !self.can_move_draft() || self.work().expanded {
            self.tell("Write a prompt in an idle project chat first.");
            return;
        }
        if self.creating_worktree {
            self.tell(WAIT);
            return;
        }
        let prompt = match self.project().chat().message() {
            Ok(message) => message,
            Err(wrong) => return self.fail(wrong),
        };
        if work::scripted() {
            self.review_prompt(prompt, None, window, cx);
            return;
        }
        let purpose = Purpose::Worktree(prompt.clone());
        self.list_models(purpose, window, cx, move |app, list, window, cx| {
            app.capture_prompt();
            if !app.project().chat().still_says(&prompt) {
                app.tell("Draft kept. It changed during the model check, so send it again.");
                return;
            }
            let plan = list
                .map_err(str::to_owned)
                .and_then(|list| list.plan(&app.project().chat().agent.choice))
                .and_then(|plan| plan.with(prompt.pictures.len()));
            match plan {
                Ok(plan) => app.review_prompt(prompt, Some(plan), window, cx),
                Err(e) => app.fail(format!("{e} {KEPT}")),
            }
        });
    }

    fn review_prompt(
        &mut self,
        prompt: Message,
        plan: Option<choice::Plan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let purpose = Purpose::Worktree(prompt.clone());
        let launch = Launch {
            check: Check::new(self.project().chat(), purpose),
            prompt,
            plan,
        };
        self.review_launch(Arc::new(launch), None, window, cx);
    }

    // Whether the reviewed prompt is still open, unchanged and free to send.
    fn holds(&mut self, launch: &Launch, window: &Window) -> bool {
        self.capture_prompt();
        self.superseded(&launch.check, window).is_none()
            && self.can_move_draft()
            && self.project().chat().still_says(&launch.prompt)
    }

    // Names no chat, since its title can repeat the prompt.
    fn whereabouts(&self, launch: &Launch) -> String {
        let home = self.projects.iter().position(|p| {
            let mut chats = p.work.chats.iter();
            chats.any(|c| launch.check.owns(c) && c.still_says(&launch.prompt))
        });
        match home {
            Some(i) if i == self.index && launch.check.owns(self.project().chat()) => KEPT.into(),
            Some(i) => format!(
                "Nothing sent. Your prompt is still in its chat in {}.",
                ui::project_label(&self.projects, i)
            ),
            None => "Nothing sent. You changed or moved the prompt.".into(),
        }
    }

    pub(super) fn review_launch(
        &mut self,
        launch: Arc<Launch>,
        name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.creating_worktree {
            self.tell(format!("{WAIT} {KEPT}"));
            return;
        }
        self.tell("Checking the new worktree…");
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        self.git_check = Some(token);
        let project = self.project();
        let root = project.root.clone();
        let unsaved = project.buffers.values().any(project::Buffer::dirty);
        let recovery = project.drafts.is_some();
        let searches = project.chat().agent.web_search();
        let prompt = launch.prompt.text.clone();
        let wanted = name.clone();
        let check = cx.background_executor().spawn(async move {
            let task = match &wanted {
                Some(name) => task::prepare(&root, name, ""),
                None => task::propose(&root, &prompt),
            }?;
            Ok::<_, &'static str>(Facts {
                changed: task::uncommitted(&root)? || unsaved,
                rules_stay: task::settings_stay(&task),
                task,
                recovery,
                searches,
            })
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = check.await;
            let _ = this.update_in(cx, move |app, w, cx| {
                cx.notify();
                let current = owner.upgrade().is_some();
                if current {
                    app.git_check = None;
                    app.notice.settle();
                }
                if !app.holds(&launch, w) || !current {
                    // A newer check reports for itself.
                    if app.git_check.is_none() {
                        app.tell(app.whereabouts(&launch));
                    }
                    return;
                }
                match (result, name) {
                    (Ok(facts), _) => app.confirm_launch(launch, facts, w, cx),
                    (Err(message), Some(name)) => {
                        app.name_launch(launch, name, Some(message), w, cx)
                    }
                    (Err(message), None) => app.fail(format!("{message} {KEPT}")),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn name_launch(
        &mut self,
        launch: Arc<Launch>,
        name: String,
        error: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut picker = Picker {
            task: Some(Choice::current(&self.project().root)),
            launch: Some(launch),
            task_error: error.map(|message| (name.clone(), message)),
            ..Default::default()
        };
        picker.search(&name);
        self.focus_editor(window, cx);
        self.show_choice(picker, &name, 27, window, cx);
        cx.notify();
    }

    fn confirm_launch(
        &mut self,
        launch: Arc<Launch>,
        facts: Facts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let provider = launch.plan.as_ref().map_or("", choice::Plan::provider);
        let agreed = self.project().chat().agent.agreed(provider);
        let modes = modes(agreed, facts.rules_stay);
        let title = match &launch.plan {
            Some(plan) => format!("Send via {} in a new worktree?", plan.model()),
            None => "Run the offline fixture in a new worktree?".into(),
        };
        let mut buttons = vec![PromptButton::cancel("Cancel")];
        buttons.extend(modes.iter().map(|mode| {
            PromptButton::new(match mode {
                _ if modes.len() == 1 => "Create and send",
                agent::Mode::ReadOnly => "Read only",
                agent::Mode::Review => "Review actions",
                agent::Mode::Alone => "Work without asking",
            })
        }));
        // On macOS Space uses the last button, so it must not send.
        buttons.push(PromptButton::new("Change name…"));
        let text = self.note_limit(detail(&facts, &modes, launch.plan.as_ref()));
        let answer = window.prompt(PromptLevel::Warning, &title, Some(&text), &buttons, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await.unwrap_or(0);
            let _ = this.update_in(cx, move |app, w, cx| {
                app.confirming = false;
                cx.notify();
                if choice == 0 {
                    return;
                }
                if !app.holds(&launch, w) {
                    app.tell(app.whereabouts(&launch));
                    return;
                }
                match modes.get(choice - 1) {
                    Some(&mode) => app.create_launch(launch, facts, mode, w, cx),
                    None => app.name_launch(launch, facts.task.branch, None, w, cx),
                }
            });
        })
        .detach();
    }

    fn create_launch(
        &mut self,
        launch: Arc<Launch>,
        facts: Facts,
        mode: agent::Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.creating_worktree {
            self.tell(format!("{WAIT} {KEPT}"));
            return;
        }
        // Holds off quitting during Git's write, as for any new worktree.
        self.creating_worktree = true;
        self.tell(format!("Creating worktree {}…", facts.task.branch));
        let task = facts.task.clone();
        let told = facts.rules_stay;
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let path = task::create(&task)?;
                    let same = told || !task::settings_missing(&task, &path);
                    Ok::<_, &'static str>((path, same))
                })
                .await;
            let _ = this.update_in(cx, move |app, w, cx| {
                app.creating_worktree = false;
                cx.notify();
                let here = app.holds(&launch, w);
                let name = &facts.task.branch;
                match result {
                    Err(message) => app.fail(format!("{message} {}", app.whereabouts(&launch))),
                    // The answer was given for the rules in force here.
                    Ok((_, false)) => app.fail(format!(
                        "Created {name}, but {RULES_MISSING} {} Use Switch worktree to open {name}.",
                        app.whereabouts(&launch)
                    )),
                    Ok((path, _)) if here => {
                        app.start_launch(&launch, &facts, &path, mode, w, cx)
                    }
                    Ok(_) => app.tell(format!(
                        "Created {name}. {} Use Switch worktree to open {name}.",
                        app.whereabouts(&launch)
                    )),
                }
            });
        })
        .detach();
    }

    fn start_launch(
        &mut self,
        launch: &Launch,
        facts: &Facts,
        path: &Path,
        mode: agent::Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = &facts.task.branch;
        let from = self.index;
        let chat = self.project().selected;
        let choice = self.project().chat().agent.choice.clone();
        self.prepare(&Command::Pick);
        self.end_composition();
        if !self.open(path, window, cx) {
            let why = self.notice.problem.take().unwrap_or_default();
            self.fail(format!("Created {name}, but it did not open. {why} {KEPT}"));
            return;
        }
        // A project that was open at this path before may hold other work.
        let project = self.project_mut();
        let old = project.chat();
        if !old.draft_idle()
            || old.has_draft()
            || !old.follow_ups.is_empty()
            || old.agent.session.is_some()
            || old.has_messages()
        {
            project.new_chat();
        }
        let agent = &mut project.chat_mut().agent;
        agent.choice = choice;
        agent.set_web_search(false);
        let _ = agent.agree(mode);
        let provider = launch.plan.as_ref().map_or("", choice::Plan::provider);
        agent.consent = Some(provider.into());
        self.display(window, cx);
        if self.project().allows_turn(mode) {
            self.start_turn(
                mode,
                launch.plan.as_ref(),
                launch.prompt.clone(),
                window,
                cx,
            );
        }
        if !self.project().chat().agent.running() {
            let why = self.notice.problem.take();
            let why = why.unwrap_or_else(|| "Another turn is running there.".into());
            self.index = from;
            self.display(window, cx);
            self.fail(format!(
                "Created {name}, but the agent did not start. {why} {KEPT}"
            ));
            return;
        }
        // Copy the running prompt before its first chat's copy goes.
        if facts.recovery
            && self.project().drafts.is_none()
            && let Ok(data) = drafts::data_dir()
        {
            self.begin_recovery(&data, false, false, window, cx);
        }
        let _ = self.project().flush_recovery(false);
        self.projects[from].chat_mut().release_draft();
        self.editor.forget(&format!("chat {from} {chat}"));
        self.tell(format!("Sent in a new worktree on {name}."));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent::Mode;

    #[test]
    fn a_remembered_choice_is_dropped_with_the_rules_it_was_made_under() {
        let all = [Mode::ReadOnly, Mode::Review, Mode::Alone];
        for mode in all {
            assert!(modes(Some(mode), false) == [mode]);
            assert!(modes(Some(mode), true) == all);
        }
        assert!(modes(None, false) == all && modes(None, true) == all);
    }

    #[test]
    fn the_review_states_the_place_the_permission_and_what_stays_behind() {
        let repo = task::fixture();
        let main = repo.0.join("two words").join("main");
        let facts = |changed, rules_stay, recovery| Facts {
            task: task::propose(&main, "Fix the tide").unwrap(),
            changed,
            rules_stay,
            recovery,
            searches: recovery,
        };
        let plain = facts(false, false, false);
        let text = detail(&plain, &[Mode::Alone], None);
        for part in [
            "fix-the-tide",
            plain.task.head.as_str(),
            plain.task.path.to_str().unwrap(),
            "the agent works without asking, as in this chat",
            work::ACCESS,
            CHECKOUT,
        ] {
            assert!(text.contains(part), "missing {part:?} in {text}");
        }
        for part in ["uncommitted", RULES_STAY, "recovery", "Web search"] {
            assert!(!text.contains(part), "{part:?} in {text}");
        }
        let text = detail(&facts(true, true, true), &modes(None, true), None);
        for part in [
            "Choose what",
            "uncommitted",
            RULES_STAY,
            "recovery",
            "Web search is off",
        ] {
            assert!(text.contains(part), "missing {part:?} in {text}");
        }
    }
}
