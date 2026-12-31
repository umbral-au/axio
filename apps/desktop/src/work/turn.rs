use super::*;
use crate::chats::asked::Asked;

impl Project {
    // A review may modify this working tree. Keep it exclusive until its
    // child has exited, including the interval after Stop closes the pipe.
    pub fn allows_turn(&self, mode: agent::Mode) -> bool {
        self.allows_turn_in(self.selected, mode)
    }

    pub(super) fn allows_turn_in(&self, chat: usize, mode: agent::Mode) -> bool {
        let chat = &self.work.chats[chat];
        let selected = &chat.agent;
        if self.changes.git_writing
            || self.root.as_os_str().is_empty()
            || selected.running()
            || chat.archived
        {
            return false;
        }
        let mut running = self
            .work
            .chats
            .iter()
            .map(|c| &c.agent)
            .filter(|a| a.running());
        let Some(other) = running.next() else {
            return true;
        };
        mode == agent::Mode::ReadOnly
            && running.next().is_none()
            && selected.choice.agent.is_none()
            && !other.needs_folder()
            && other.target().is_some()
            && (selected.session.is_none() || selected.session != other.session)
    }
}

impl Axio {
    /// Says so if the chat on screen is only there until its saved one loads.
    pub fn still_loading(&mut self) -> bool {
        let p = self.project();
        let waits = p.awaiting == Some(p.selected);
        if waits {
            self.tell("Draft kept. The chat is still loading.");
        }
        waits
    }

    pub fn can_confirm(&mut self, window: &Window) -> bool {
        if self.index == 0 || self.work().expanded || self.decision_pending(window) {
            return false;
        }
        if self.still_loading() {
            return false;
        }
        if !self.project().allows_turn(agent::Mode::ReadOnly) {
            self.tell("Draft kept. Wait for the active turn or open Activity.");
            return false;
        }
        if let Err(wrong) = self.project().chat().message() {
            self.fail(wrong);
            return false;
        }
        true
    }

    // Only a scripted run has no plan.
    pub fn confirm_turn(
        &mut self,
        plan: Option<choice::Plan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_confirm(window) {
            return;
        }
        let Ok(message) = self.project().chat().message() else {
            return;
        };
        let sent = models::list::Purpose::Send(message.clone());
        let check = models::list::Check::new(self.project().chat(), sent);
        let session = self.project().chat().agent.session.clone();
        let provider = plan.as_ref().map_or("", choice::Plan::provider).to_owned();
        let agreed = self.project().chat().agent.agreed(&provider);
        if let Some(mode) = agreed.filter(|&mode| self.project().allows_turn(mode)) {
            self.start_turn(mode, plan.as_ref(), message, window, cx);
            return;
        }
        let can_review = self.project().allows_turn(agent::Mode::Review);
        let (title, mut detail) = match &plan {
            None => (
                "Run the offline fixture?".to_owned(),
                "The local scripted provider will run through the bundled engine.".to_owned(),
            ),
            Some(choice::Plan::Other(plan)) => {
                let root = &self.project().root;
                (
                    format!("Send to {}?", plan.name()),
                    format!(
                        "Project on this device\n{}\n\n{}",
                        root.display(),
                        plan.detail_in(root)
                    ),
                )
            }
            Some(choice::Plan::Own(plan)) => (
                plan.title(),
                format!(
                    "{}\n\n{}",
                    plan.detail(),
                    consent_detail(&self.project().root)
                ),
            ),
        };
        let choices = match &plan {
            Some(choice::Plan::Other(plan)) => plan.choices(),
            _ if can_review => MODES.to_vec(),
            _ => MODES[..1].to_vec(),
        };
        if choices.is_empty() {
            return self.fail("This agent offers no available mode. Nothing was sent.");
        }
        if matches!(plan, Some(choice::Plan::Other(_))) {
            detail.push_str(&format!("\n\n{}", agents::REMEMBERED));
        } else if can_review {
            detail.push_str(&format!("\n\n{REMEMBERED}"));
            if self.project().chat().agent.web_search() {
                detail.push_str(&format!("\n\n{UNSEARCHES}"));
            }
        } else {
            detail.push_str("\n\nAnother chat is running in this folder. Both turns must be read only. Each uses its own session.");
        }
        let decision = decision::ask(&title, &detail, choices, window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let mode = decision.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                let Some(mode) = mode else { return };
                app.capture();
                if let Some(what) = check.left(app.project().chat()) {
                    app.tell(format!("Nothing sent. {what} while Axio asked."));
                    return cx.notify();
                }
                if !app.project().chat().still_says(&message) {
                    app.tell("Draft kept. It changed while Axio asked, so send it again.");
                    return cx.notify();
                }
                if app.project().chat().agent.session != session || !app.project().allows_turn(mode)
                {
                    app.tell("Draft kept. Wait for the active turn or open Activity.");
                    return cx.notify();
                }
                if matches!(plan, Some(choice::Plan::Other(_))) {
                    // A program or account may have changed while the question was open.
                    let purpose = models::list::Purpose::Send(message.clone());
                    app.list_models(purpose, window, cx, move |app, list, window, cx| {
                        app.capture();
                        let p = app.project();
                        if !p.chat().still_says(&message)
                            || p.chat().agent.session != session
                            || !p.allows_turn(mode)
                        {
                            return app.tell("Draft kept. The chat changed while Axio checked the agent.");
                        }
                        let checked = list
                            .map_err(str::to_owned)
                            .and_then(|list| list.plan(&p.chat().agent.choice))
                            .and_then(|plan| plan.with(message.pictures.len()));
                        let plan = match checked {
                            Ok(plan) if plan.provider() == provider => plan,
                            Ok(_) => return app.fail(
                                "The agent or its account changed. Review it again. Nothing was sent.",
                            ),
                            Err(e) => return app.fail(e),
                        };
                        let agent = &mut app.project_mut().chat_mut().agent;
                        let _ = agent.agree(mode);
                        agent.consent = Some(provider);
                        app.start_turn(mode, Some(&plan), message, window, cx);
                    });
                    return;
                }
                // Read only was the one choice while another chat runs, so it
                // says nothing about the turns after this one.
                let mut unsearched = false;
                if can_review {
                    let agent = &mut app.project_mut().chat_mut().agent;
                    unsearched = agent.agree(mode);
                    agent.consent = Some(provider);
                }
                app.start_turn(mode, plan.as_ref(), message, window, cx);
                if unsearched && app.project().chat().agent.running() {
                    app.tell(UNSEARCHED);
                }
            });
        })
        .detach();
    }

    pub(crate) fn start_turn(
        &mut self,
        mode: agent::Mode,
        plan: Option<&choice::Plan>,
        message: Message,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.project().selected;
        match self.launch_turn(self.index, selected, mode, plan, message) {
            Ok(()) => {
                let chat = self.project_mut().chat_mut();
                chat.note.clear();
                chat.pictures = Default::default();
                chat.recalled = None;
                self.follow_reply();
                self.display_chat(window, cx);
                self.watch_work(window, cx);
            }
            Err(e) => {
                self.fail(queue::not_started(e));
                cx.notify()
            }
        }
    }

    // Gives back a message whose agent never got it. Only the user sends it.
    pub(crate) fn give_back(&mut self, i: usize, n: usize, cx: &mut Context<Self>) {
        if let Some(said) = self.return_message(i, n, cx) {
            self.tell(said);
        }
    }

    pub(crate) fn return_message(
        &mut self,
        i: usize,
        n: usize,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let agent = &self.projects[i].work.chats[n].agent;
        if !agent.undelivered
            || self
                .setting_up
                .as_ref()
                .is_some_and(|s| s.awaits(agent.latest_id))
        {
            return None;
        }
        let here = (i, n) == (self.index, self.project().selected);
        if here {
            self.capture_prompt();
        }
        let chat = &mut self.projects[i].work.chats[n];
        let back = chat.take_back()?;
        let name = chat.agent.history.last().map_or("The agent", |a| a.who());
        let place = match here {
            true => String::new(),
            false => format!(" in “{}”", chat.label()),
        };
        let now = match back {
            true => "It’s back in the message box.",
            false => "Your newer draft stays, so it’s only in the conversation.",
        };
        let said = format!("{name} didn’t get your message{place}. {now}");
        if here && back {
            self.fill_chat(cx);
        }
        cx.notify();
        Some(said)
    }

    // Leaves the draft and the view alone, since the chat can be off screen.
    fn launch_turn(
        &mut self,
        project: usize,
        chat: usize,
        mode: agent::Mode,
        plan: Option<&choice::Plan>,
        message: Message,
    ) -> std::io::Result<()> {
        let turn = self.prepare_turn(project, chat, mode, plan, message)?;
        let chat = &mut self.projects[project].work.chats[chat];
        chat.launch(turn).map_err(agent::Prepared::discarded)
    }

    pub(super) fn prepare_turn(
        &self,
        project: usize,
        chat: usize,
        mode: agent::Mode,
        plan: Option<&choice::Plan>,
        message: Message,
    ) -> std::io::Result<agent::Prepared> {
        let path = executable()?;
        let project = &self.projects[project];
        let agent = &project.work.chats[chat].agent;
        check_recipient(agent, plan, &project.root, mode)?;
        let own = match plan {
            Some(choice::Plan::Other(other)) => {
                let cmd = agent::other_command(&path, &project.root);
                return agent.prepare_other(cmd, mode, other.who(), message);
            }
            Some(choice::Plan::Own(own)) => Some(own),
            None => None,
        };
        let mut cmd = agent::command(&path, &project.root, own.map(choice::Own::model), mode);
        if let Some(plan) = own {
            cmd.args(["--reasoning", plan.reasoning()]);
        }
        // The engine passes this on to the commands it runs.
        #[cfg(unix)]
        if let Some(path) = crate::shell::path() {
            cmd.env("PATH", path);
        }
        let used = plan.map(choice::Plan::label).unwrap_or_default();
        project.work.chats[chat]
            .agent
            .prepare(cmd, mode, used, message)
    }

    /// Changes what this chat's next turns may do. It sends nothing.
    pub fn choose_access(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.project().chat().agent.running() || self.decision_pending(window)
        {
            return;
        }
        let (asked, named) = Asked::about(self.project().chat());
        let agent = &self.project().chat().agent;
        // The answer still applies if the queue or the model changed. A
        // waiting message must not start with the old rights instead.
        let chosen = agent.choice.agent.as_ref().map(|a| a.id.clone());
        let now = current_access(agent);
        let allowed = agent.allowed().map_or(String::new(), |allowed| {
            format!(", {allowed}. Any choice here takes that back.")
        });
        let search = if agent.web_search() {
            format!("\n\n{UNSEARCHES}")
        } else {
            String::new()
        };
        let Some((access, choices)) = access_for(&self.agents, &self.project().root, agent) else {
            return self.tell("Axio asks what this agent may do when you send a message.");
        };
        let detail =
            format!("{named}\n\nNow: {now}{allowed}\n\n{access}{search}\n\nThis sends nothing.");
        let decision = decision::ask("What may this chat do?", &detail, choices, window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let mode = decision.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                let Some(mode) = mode else { return };
                if let Some(why) = asked.left(app.project().chat()) {
                    app.fail(why);
                    return cx.notify();
                }
                let agent = &app.project().chat().agent;
                if agent.choice.agent.as_ref().map(|a| &a.id) != chosen.as_ref() {
                    let now = current_access(agent);
                    app.fail(format!(
                        "Nothing changed. This chat now uses another agent. Access is set to “{now}”. Choose again."
                    ));
                    return cx.notify();
                }
                app.focus_editor(window, cx);
                let unsearched = app.project_mut().chat_mut().agent.agree(mode);
                let mut said = format!("This chat: {}. Nothing sent.", mode.label());
                if unsearched {
                    said = format!("{said} {UNSEARCHED}");
                }
                app.tell(said);
                cx.notify();
            });
        })
        .detach();
    }

    /// Switches web search on for this chat, once the user knows what that
    /// means, or off. It sends nothing.
    pub fn choose_web_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.decision_pending(window) {
            return;
        }
        let (asked, named) = Asked::about(self.project().chat());
        let agent = &mut self.project_mut().chat_mut().agent;
        if !agent.offers_web_search() {
            return;
        }
        if agent.web_search() {
            agent.set_web_search(false);
            self.tell("Web search is off for this chat. Nothing sent.");
            return cx.notify();
        }
        let detail = format!("{named}\n\n{}", searching(agent.choice.model.as_deref()));
        let decision = decision::ask(
            "Let this chat search the web?",
            &detail,
            vec![("Switch on", ())],
            window,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let on = decision.await.is_some();
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                if !on {
                    return;
                }
                let chat = app.project().chat();
                let unable = (!chat.agent.offers_web_search())
                    .then_some("Nothing changed. This chat can’t search the web now.");
                if let Some(why) = asked.left(chat).or(unable) {
                    app.fail(why);
                    return cx.notify();
                }
                app.focus_editor(window, cx);
                app.project_mut().chat_mut().agent.set_web_search(true);
                app.tell("Web search is on for this chat. Nothing sent.");
                cx.notify();
            });
        })
        .detach();
    }
}

/// What switching web search on means with `model`, or with either kind of
/// model while the chat follows the CLI's settings.
pub(super) fn searching(model: Option<&str>) -> String {
    let costs = match model.map(choice::on_plan) {
        Some(true) => WITH_A_PLAN.into(),
        Some(false) => WITH_A_KEY.into(),
        None => format!("{WITH_A_KEY}\n\n{WITH_A_PLAN}"),
    };
    format!(
        "The model decides when to search and writes the words itself. They go to your model's provider and its search. They can contain something from this chat or your project, and Axio shows them after each search.\n\n{costs}\n\nA web page can try to make the model do something. So a chat that works without asking cannot search the web, and while search is on Axio asks before every command, also one you allowed in this chat.\n\nIt stays on for this chat until you switch it off or close the project. This sends nothing."
    )
}

pub(super) fn consent_detail(root: &std::path::Path) -> String {
    format!(
        "Project on this device\n{}\n\n{PROVIDER}\n\n{}",
        root.display(),
        access(root)
    )
}

// What the agent may do in a folder, and what is missing there.
pub(super) fn access(root: &std::path::Path) -> String {
    if crate::project::in_git(root) {
        ACCESS.into()
    } else {
        format!("{ACCESS}\n\n{NO_GIT}")
    }
}

fn current_access(agent: &agent::Agent) -> &'static str {
    agent
        .access
        .map_or("Asks when you send", agent::Mode::label)
}

type Modes = Vec<(&'static str, agent::Mode)>;

fn access_for(
    known: &agents::Agents,
    root: &Path,
    agent: &agent::Agent,
) -> Option<(String, Modes)> {
    let Some(other) = &agent.choice.agent else {
        return Some((access(root), MODES.to_vec()));
    };
    if known.checking || known.problem.is_some() || !known.here(root) {
        return None;
    }
    let plan = agents::Plan::new(other, &known.found).ok()?;
    let modes = plan.choices();
    (!modes.is_empty()).then(|| (plan.detail_in(root), modes))
}

#[test]
fn changing_access_never_offers_another_agents_permissions() {
    use crate::agent::Mode;
    let root = crate::project::fixture();
    let other = crate::project::fixture();
    let mut agent = agent::Agent::default();
    let mut known = agents::Agents::default();
    let (words, modes) = access_for(&known, &root, &agent).unwrap();
    assert!(words.contains(ACCESS));
    assert_eq!(modes, MODES);
    let codex = agents::tests::found("codex", "Codex", "ready");
    agent.choice.agent = Some(codex.agent.clone());
    assert!(access_for(&known, &root, &agent).is_none());
    known.for_test(&root, vec![codex]);
    assert!(access_for(&known, &other, &agent).is_none());
    let (words, modes) = access_for(&known, &root, &agent).unwrap();
    assert!(words.contains(agents::ASKS) && !words.contains(ACCESS));
    assert_eq!(modes, [("Review actions", Mode::Review)]);
    known.checking = true;
    assert!(access_for(&known, &root, &agent).is_none());
}

#[derive(Debug)]
pub(super) struct Refusal(String);

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refusal {}

fn check_recipient(
    agent: &agent::Agent,
    plan: Option<&choice::Plan>,
    root: &Path,
    mode: agent::Mode,
) -> std::io::Result<()> {
    let refused = |why| std::io::Error::other(Refusal(why));
    match (&agent.choice.agent, plan) {
        (None, Some(choice::Plan::Own(_)) | None) => Ok(()),
        (Some(chosen), Some(choice::Plan::Other(other)))
            if other.id() == chosen.id && agent.agreed(other.recipient()) == Some(mode) =>
        {
            other.check_in(root, mode).map_err(refused)
        }
        _ => Err(refused("Review this agent before sending.".into())),
    }
}

#[test]
fn the_last_check_never_falls_back_to_a_different_agent() {
    use crate::agent::Mode;
    let dir = crate::project::fixture();
    let root = &*dir;
    let mut agent = agent::Agent::default();
    assert!(check_recipient(&agent, None, root, Mode::Review).is_ok());
    let codex = agents::tests::found("codex", "Codex", "ready");
    agent.choice.agent = Some(codex.agent);
    let refused = check_recipient(&agent, None, root, Mode::Review).unwrap_err();
    assert_eq!(
        queue::not_started(refused),
        "Review this agent before sending."
    );
    let plan = choice::Plan::Other(Box::new(agents::tests::running_plan().in_folder(root)));
    let _ = agent.agree(Mode::Review);
    agent.consent = Some(plan.provider().into());
    assert!(check_recipient(&agent, Some(&plan), root, Mode::Review).is_err());
    agent.choice.agent = Some(agents::tests::found("reef", "Reef", "ready").agent);
    assert!(check_recipient(&agent, Some(&plan), root, Mode::Review).is_ok());
    assert!(check_recipient(&agent, Some(&plan), root, Mode::ReadOnly).is_err());
    let other = crate::project::fixture();
    let refused = check_recipient(&agent, Some(&plan), &other, Mode::Review).unwrap_err();
    assert_eq!(
        queue::not_started(refused),
        "The folder or its settings changed. Send again to review them."
    );
    agent.consent = None;
    assert!(check_recipient(&agent, Some(&plan), root, Mode::Review).is_err());
}
