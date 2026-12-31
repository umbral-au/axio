//! Send the open prompt in a new worktree after one review. The prompt stays
//! in its chat until the engine has started, so a failure never moves it. One
//! that waited for a set-up stays until the engine says that its turn began.
use super::branches::CHECKOUT;
use super::name::name_for;
use crate::models::list::{Check, Purpose};
use crate::pictures::Message;
use crate::*;
use changes::worktrees::{made::Made, setup, task};
use std::sync::Arc;

const KEPT: &str = "Nothing sent. Your prompt is still in this chat.";
const WAIT: &str = "Wait for Git to finish with the other worktree.";
const SETTING_UP: &str =
    "Axio still sets up a new worktree. Wait for it, or cancel it from Commands.";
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
    /// What the new worktree gets before the agent starts.
    setup: setup::Plan,
}

/// A reviewed prompt that goes out once its worktree is set up.
pub(super) struct Waiting {
    launch: Arc<Launch>,
    facts: Facts,
    mode: agent::Mode,
}

/// A remembered choice was made with the project's own rules in force. If
/// some may stay behind, the user chooses again.
fn modes_for(
    plan: Option<&choice::Plan>,
    agreed: Option<agent::Mode>,
    rules_stay: bool,
) -> Vec<agent::Mode> {
    match plan {
        Some(choice::Plan::Other(agent)) => {
            agent.choices().into_iter().map(|(_, mode)| mode).collect()
        }
        _ => match agreed {
            Some(mode) if !rules_stay => vec![mode],
            _ => vec![
                agent::Mode::ReadOnly,
                agent::Mode::Review,
                agent::Mode::Alone,
            ],
        },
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
    if let Some(review) = facts.setup.review() {
        parts.push(review);
    }
    if !facts.setup.is_empty() {
        parts.push("The agent starts when that has worked.".into());
    }
    let other = matches!(plan, Some(choice::Plan::Other(_)));
    parts.push(match modes {
        [mode] if !other => format!(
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
    if !other {
        parts.push(work::ACCESS.into());
        if facts.rules_stay {
            parts.push(RULES_STAY.into());
        }
    }
    match plan {
        Some(choice::Plan::Own(plan)) => parts.extend([plan.detail(), work::PROVIDER.into()]),
        Some(choice::Plan::Other(plan)) => parts.push(plan.detail()),
        None => {
            parts.push("The local scripted provider will run through the bundled engine.".into())
        }
    }
    if facts.searches && !other {
        parts.push("Web search is off in the new folder until you switch it on there.".into());
    }
    if facts.recovery {
        parts.push("Draft recovery is on here, so it turns on for the new folder too.".into());
    }
    parts.push(CHECKOUT.into());
    parts.push(if other {
        agents::REMEMBERED.into()
    } else {
        "Axio remembers what the agent may do in the new folder until you close that project. It asks again if you change provider.".into()
    });
    parts.join("\n\n")
}

impl Waiting {
    /// Re-list in the finished worktree. Set-up can change what is there.
    pub(super) fn checked(&self, made: &Made) -> Result<Option<choice::Plan>, String> {
        let Some(choice::Plan::Other(approved)) = &self.launch.plan else {
            return Ok(self.launch.plan.clone());
        };
        made.open()?;
        let choice = self.launch.check.choice();
        let list = models::list::listed(&made.folder, Some(choice))?;
        let plan = list.plan(choice)?.with(self.launch.prompt.pictures.len())?;
        if let choice::Plan::Other(found) = &plan
            && approved.accepts_worktree(found)
        {
            found.check_in(&made.folder, self.mode)?;
            return Ok(Some(plan));
        }
        Err("The agent, account or project settings changed. Review the new worktree before sending.".into())
    }
}

impl Axio {
    /// Why no other worktree can be made, removed or left behind now.
    pub fn worktree_busy(&self) -> Option<&'static str> {
        if self.creating_worktree {
            return Some(WAIT);
        }
        let running = self.setting_up.as_ref().is_some_and(|s| s.running());
        running.then_some(SETTING_UP)
    }

    pub fn send_in_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        if !self.can_move_draft() || self.work().expanded {
            self.tell("Write a prompt in an idle project chat first.");
            return;
        }
        if let Some(why) = self.worktree_busy() {
            self.tell(why);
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

    /// The project and the chat that the prompt is still in.
    pub(super) fn home(&self, waiting: &Waiting) -> Option<(usize, usize)> {
        self.chat_of(&waiting.launch)
    }

    fn chat_of(&self, launch: &Launch) -> Option<(usize, usize)> {
        let mut projects = self.projects.iter().enumerate();
        projects.find_map(|(i, p)| {
            let mut chats = p.work.chats.iter();
            let chat = chats.position(|c| launch.check.owns(c) && c.still_says(&launch.prompt));
            Some((i, chat?))
        })
    }

    /// Where a prompt is that could not go out.
    pub(super) fn still(&self, waiting: &Waiting) -> String {
        self.whereabouts(&waiting.launch)
    }

    /// Whether the chat of the prompt is open and unchanged.
    pub(super) fn waits_here(&mut self, waiting: &Waiting, window: &Window) -> bool {
        self.holds(&waiting.launch, window)
    }

    /// Takes a prompt out of its chat, once its turn has begun elsewhere.
    pub(super) fn sent(&mut self, waiting: &Waiting, cx: &mut Context<Self>) {
        self.capture_prompt();
        // The user can have gone back to it.
        let shown = self.home(waiting) == Some((self.index, self.project().selected));
        self.release(&waiting.launch, &waiting.facts.task.branch);
        if shown {
            self.fill_chat(cx);
        }
    }

    fn release(&mut self, launch: &Launch, name: &str) {
        // One that the user changed in the meantime is another prompt.
        if let Some((project, chat)) = self.chat_of(launch) {
            self.projects[project].work.chats[chat].release_draft();
            self.editor.forget(&format!("chat {project} {chat}"));
        }
        if let Some(choice::Plan::Other(plan)) = &launch.plan {
            self.tell(format!(
                "Starting {} in a new worktree on {name}.",
                plan.name()
            ));
        } else {
            self.tell(format!("Sent in a new worktree on {name}."));
        }
    }

    // Names no chat, since its title can repeat the prompt.
    fn whereabouts(&self, launch: &Launch) -> String {
        match self.chat_of(launch).map(|(project, _)| project) {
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
        if let Some(why) = self.worktree_busy() {
            self.tell(format!("{why} {KEPT}"));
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
                None => task::propose(&root, &name_for(&prompt)),
            }?;
            Ok::<_, &'static str>(Facts {
                changed: task::uncommitted(&root)? || unsaved,
                rules_stay: task::settings_stay(&task),
                setup: super::setup::plan(&root)?,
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
                    (Ok(facts), _) => {
                        match super::setup::undecided(app.setting_up.as_ref(), &facts.setup) {
                            Some(why) => app.tell(format!("{why} {KEPT}")),
                            None => app.confirm_launch(launch, facts, w, cx),
                        }
                    }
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

    fn confirm_launch(
        &mut self,
        launch: Arc<Launch>,
        facts: Facts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let provider = launch.plan.as_ref().map_or("", choice::Plan::provider);
        let agreed = self.project().chat().agent.agreed(provider);
        let modes = modes_for(launch.plan.as_ref(), agreed, facts.rules_stay);
        if modes.is_empty() {
            return self.fail("This agent offers no available mode. Nothing was sent.");
        }
        let title = match &launch.plan {
            Some(choice::Plan::Own(plan)) => {
                format!("Send via {} in a new worktree?", plan.model())
            }
            Some(choice::Plan::Other(plan)) => {
                format!("Send to {} in a new worktree?", plan.name())
            }
            None => "Run the offline fixture in a new worktree?".into(),
        };
        let label = |mode| match mode {
            _ if modes.len() == 1 && !matches!(launch.plan, Some(choice::Plan::Other(_))) => {
                "Create and send"
            }
            agent::Mode::ReadOnly => "Read only",
            agent::Mode::Review => "Review actions",
            agent::Mode::Alone => "Work without asking",
        };
        let sends = modes.iter().map(|&mode| (label(mode), Some(mode)));
        let answers = sends.chain([("Change name…", None)]).collect();
        let text = self.note_limit(detail(&facts, &modes, launch.plan.as_ref()));
        let answer = decision::ask(&title, &text, answers, window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await;
            let _ = this.update_in(cx, move |app, w, cx| {
                app.confirming = false;
                cx.notify();
                let Some(mode) = choice else { return };
                if !app.holds(&launch, w) {
                    app.tell(app.whereabouts(&launch));
                    return;
                }
                match mode {
                    Some(mode) => app.create_launch(launch, facts, mode, w, cx),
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
        if let Some(why) = self.worktree_busy() {
            self.tell(format!("{why} {KEPT}"));
            return;
        }
        // Holds off quitting during Git's write, as for any new worktree.
        self.creating_worktree = true;
        self.tell(format!("Creating worktree {}…", facts.task.branch));
        let task = facts.task.clone();
        let told = facts.rules_stay || matches!(launch.plan, Some(choice::Plan::Other(_)));
        let waiting = Waiting {
            launch,
            facts,
            mode,
        };
        cx.spawn_in(window, async move |this, cx| {
            let (waiting, result) = cx
                .background_executor()
                .spawn(async move {
                    let result = task::create(&task).map(|made| {
                        let same = told || !task::settings_missing(&task, &made);
                        let check = if same && waiting.facts.setup.is_empty() {
                            waiting.checked(&made)
                        } else {
                            Ok(None)
                        };
                        (made, same, check)
                    });
                    (waiting, result)
                })
                .await;
            let _ = this.update_in(cx, move |app, w, cx| {
                app.creating_worktree = false;
                cx.notify();
                let Waiting { launch, facts, .. } = &waiting;
                let here = app.holds(launch, w);
                let name = &facts.task.branch;
                match result {
                    Err(message) => app.fail(format!("{message} {}", app.whereabouts(launch))),
                    // The answer was given for the rules in force here.
                    Ok((_, false, _)) => app.fail(format!(
                        "Created {name}, but {RULES_MISSING}{} {} Use Switch worktree to open {name}.",
                        if facts.setup.is_empty() {
                            ""
                        } else {
                            " It was not set up."
                        },
                        app.whereabouts(launch)
                    )),
                    Ok((made, _, _)) if !facts.setup.is_empty() => {
                        let plan = facts.setup.clone();
                        let set_up = super::setup::SetUp::new(made, plan, Some(waiting));
                        app.begin_set_up(set_up, here, w, cx);
                    }
                    Ok((made, _, check)) if here => {
                        match app.start_waiting(&waiting, &made, check, w, cx) {
                            Ok(_) => app.release(launch, name),
                            Err(why) => app.fail(why),
                        }
                    }
                    Ok(_) => app.tell(format!(
                        "Created {name}. {} Use Switch worktree to open {name}.",
                        app.whereabouts(launch)
                    )),
                }
            });
        })
        .detach();
    }

    pub(super) fn start_waiting(
        &mut self,
        waiting: &Waiting,
        made: &Made,
        check: Result<Option<choice::Plan>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<u64, String> {
        let Waiting {
            launch,
            facts,
            mode,
        } = waiting;
        let mode = *mode;
        let name = &facts.task.branch;
        let plan = check.map_err(|why| not_started(name, &why))?;
        let from = self.index;
        let choice = self.project().chat().agent.choice.clone();
        // Another folder can have taken its place meanwhile. That one is not
        // opened, and the user agreed to nothing in it.
        if let Err(why) = made.open() {
            return Err(format!("Created {name}, but it did not open. {why} {KEPT}"));
        }
        self.prepare(&Command::Chats(chats::Command::Pick));
        self.end_composition();
        if !self.open(&made.folder, window, cx) {
            let why = self.notice.problem.take().unwrap_or_default();
            return Err(format!("Created {name}, but it did not open. {why} {KEPT}"));
        }
        let agent = agent_for_launch(self.project_mut());
        agent.choice = choice;
        agent.set_web_search(false);
        let _ = agent.agree(mode);
        let provider = plan.as_ref().map_or("", choice::Plan::provider);
        agent.consent = Some(provider.into());
        self.display(window, cx);
        // The same once more, right before the prompt goes there.
        let same = made.open();
        if same.is_ok() && self.project().allows_turn(mode) {
            self.start_turn(mode, plan.as_ref(), launch.prompt.clone(), window, cx);
        }
        if !self.project().chat().agent.running() {
            self.project_mut().chat_mut().agent.forget_rights();
            let why = same.err().map(str::to_owned);
            let why = why.or_else(|| self.notice.problem.take());
            let why = why.unwrap_or_else(|| "Another turn is running there.".into());
            self.index = from;
            self.display(window, cx);
            return Err(not_started(name, &why));
        }
        // Copy the running prompt before its first chat's copy goes.
        if facts.recovery
            && self.project().drafts.is_none()
            && let Ok(data) = drafts::data_dir()
        {
            self.begin_recovery(&data, false, false, window, cx);
        }
        let _ = self.project().flush_recovery(false);
        cx.notify();
        Ok(self.project().chat().agent.latest_id)
    }
}

fn not_started(name: &str, why: &str) -> String {
    format!("Created {name}, but the agent did not start. {why} {KEPT}")
}

// A project that was open at this path before may hold other work.
fn agent_for_launch(project: &mut Project) -> &mut agent::Agent {
    let old = project.chat();
    if !old.untouched() {
        project.new_chat();
    }
    &mut project.chat_mut().agent
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent::Mode;

    #[test]
    fn a_failed_check_after_creation_names_the_new_worktree_and_keeps_the_prompt() {
        assert_eq!(
            not_started("fix-the-tide", "Codex isn’t signed in."),
            "Created fix-the-tide, but the agent did not start. Codex isn’t signed in. Nothing sent. Your prompt is still in this chat."
        );
    }

    #[test]
    fn a_worktree_launch_preserves_a_chat_the_user_set_up() {
        type Setup = fn(&mut project::Chat);
        let cases: [(&str, Setup); 7] = [
            ("model", |chat| {
                chat.agent.choice.model = Some("openai:tide".into());
                let _ = chat.agent.chose_model(&Default::default());
            }),
            ("reasoning", |chat| {
                chat.agent.choice.reasoning = Some("low");
                let _ = chat.agent.chose_model(&Default::default());
            }),
            ("rights", |chat| {
                let _ = chat.agent.agree(Mode::ReadOnly);
            }),
            ("web search", |chat| chat.agent.set_web_search(true)),
            ("name", |chat| chat.custom_title = "Keep".into()),
            ("pin", |chat| chat.pinned = true),
            ("agent", |chat| chat.saved_agent = Some("Harbour".into())),
        ];
        let mut reused = Vec::new();
        for (name, setup) in cases {
            let mut p = Project::default();
            setup(p.chat_mut());
            let _ = agent_for_launch(&mut p).agree(Mode::Alone);
            if p.selected == 0 || p.work.chats[0].agent.access == Some(Mode::Alone) {
                reused.push(name);
            }
        }
        assert!(reused.is_empty(), "reused chats with {reused:?}");
    }

    #[test]
    fn a_worktree_launch_can_use_a_chat_with_only_inherited_settings() {
        let mut p = Project::default();
        let _ = p.chat_mut().agent.agree(Mode::ReadOnly);
        p.new_chat();
        agent_for_launch(&mut p);
        assert_eq!((p.selected, p.work.chats.len()), (1, 2));
    }

    #[test]
    fn a_remembered_choice_is_dropped_with_the_rules_it_was_made_under() {
        let all = [Mode::ReadOnly, Mode::Review, Mode::Alone];
        for mode in all {
            assert!(modes_for(None, Some(mode), false) == [mode]);
            assert!(modes_for(None, Some(mode), true) == all);
        }
        assert!(modes_for(None, None, false) == all && modes_for(None, None, true) == all);
    }

    #[test]
    fn the_review_states_the_place_the_permission_and_what_stays_behind() {
        let repo = task::fixture::fixture();
        let main = repo.0.join("two words").join("main");
        let facts = |changed, rules_stay, recovery| Facts {
            task: task::propose(&main, &name_for("Fix the tide")).unwrap(),
            changed,
            rules_stay,
            recovery,
            searches: recovery,
            setup: setup::prepare(&main, &Default::default()).unwrap(),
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
        // Every file and the command, and nothing about them if none is chosen.
        assert!(!text.contains("ignored file") && !text.contains("has worked"));
        std::fs::write(main.join(".git/info/exclude"), "*.local\n").unwrap();
        let files = ["a.local", "b c.local"].map(str::to_owned).to_vec();
        for name in &files {
            std::fs::write(main.join(name), "KEY=tide").unwrap();
        }
        let chosen = crate::drafts::setup::Setup {
            files,
            command: "npm ci".into(),
        };
        let ready = Facts {
            setup: setup::prepare(&main, &chosen).unwrap(),
            ..facts(false, false, false)
        };
        let text = detail(&ready, &[Mode::Alone], None);
        for part in [
            "Copies 2 ignored files",
            "\na.local (8 bytes)\nb c.local (8 bytes)\n",
            "Then runs this",
            "\nnpm ci\n",
            "The agent starts when that has worked.",
        ] {
            assert!(text.contains(part), "missing {part:?} in {text}");
        }
        assert!(!text.contains("KEY=tide"));
        let text = detail(&facts(true, true, true), &modes_for(None, None, true), None);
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

    #[test]
    fn a_worktree_offers_only_the_agents_own_modes_and_promises() {
        let repo = task::fixture::fixture();
        let main = repo.0.join("two words").join("main");
        let facts = Facts {
            task: task::propose(&main, &name_for("Fix the tide")).unwrap(),
            changed: false,
            rules_stay: true,
            recovery: false,
            searches: false,
            setup: setup::prepare(&main, &Default::default()).unwrap(),
        };
        let plan = choice::Plan::Other(Box::new(agents::tests::plan(&["review", "alone"])));
        let modes = modes_for(Some(&plan), Some(Mode::ReadOnly), facts.rules_stay);
        assert_eq!(modes, [Mode::Review, Mode::Alone]);
        let text = detail(&facts, &modes, Some(&plan));
        assert!(text.contains(agents::ASKS), "{text}");
        assert!(
            !text.contains(work::ACCESS) && !text.contains(RULES_STAY),
            "{text}"
        );
        assert!(
            text.contains("this chat") && text.contains("account"),
            "{text}"
        );
    }
}
