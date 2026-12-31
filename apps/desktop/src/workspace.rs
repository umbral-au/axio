use super::*;
pub use crate::chats::SavedRead;

/// Everything about the turns that the conversation shows.
pub(crate) fn hash_answers(agent: &agent::Agent, state: &mut impl std::hash::Hasher) {
    use std::hash::Hash;
    agent.silent().hash(state);
    for answer in &agent.history {
        (answer.prompt.len(), answer.text.len(), answer.status).hash(state);
        (&answer.cause, answer.details, answer.joined).hash(state);
        (&answer.notice, &answer.usage, &answer.other).hash(state);
        answer.news.hash(state);
        (&answer.tools, answer.unlisted()).hash(state);
        (&answer.review, answer.questions.is_some()).hash(state);
    }
}

impl Axio {
    pub fn follow_reply(&mut self) {
        self.project_mut().chat_mut().reading = None;
        // A direct send asks to follow before its first draw. Queued and
        // resumed turns arrive through sync alone. Answering a question
        // continues the turn already on screen.
        let here = self.reader.as_ref().is_some_and(|(project, chat, _)| {
            (*project, *chat) == (self.index, self.project().selected)
        });
        let turn = self.project().chat().agent.latest_id;
        let sent = here && self.transcript.events.new_turn(turn);
        self.transcript.follow(if sent { turn } else { 0 });
    }

    // Hand the chat on screen to the conversation view when it has changed.
    pub fn sync_transcript(&mut self) {
        self.show_chat(false);
        let agent = &self.project().chat().agent;
        self.transcript.time(
            agent.running().then(|| agent.reply_time()),
            agent.thinking_below(),
        );
    }
    // `hold` keeps every row above a change in view where it is.
    fn show_chat(&mut self, hold: bool) {
        use std::hash::{Hash, Hasher};
        // Folding takes lines away, so it waits while somebody reads.
        let on_screen = self.reader.as_ref().is_some_and(|(project, index, _)| {
            (*project, *index) == (self.index, self.project().selected)
        });
        let reads = if on_screen {
            !self.transcript.following()
        } else {
            self.project().chat().reading.is_some()
        };
        if !reads && !hold {
            self.project_mut().chat_mut().agent.fold();
        }
        let chat = self.project().chat();
        let reusable = !chat.agent.running();
        let mut state = std::collections::hash_map::DefaultHasher::new();
        let review = chat
            .agent
            .pending_review()
            .filter(|(_, review)| review.open);
        (self.index, self.project().selected, review.is_some()).hash(&mut state);
        // An open review only displays the pending request. Draft edits
        // must not send the reader back to the beginning of its preview.
        if let Some((run, request)) = review {
            (run, request).hash(&mut state);
        } else {
            chat.has_draft().hash(&mut state);
            (chat.agent.latest_id, chat.agent.running()).hash(&mut state);
            chat.agent
                .turn_review
                .as_ref()
                .map(std::sync::Arc::as_ptr)
                .hash(&mut state);
            chat.transcript.as_ref().map(Vec::len).hash(&mut state);
            chat.saved_start().hash(&mut state);
            chat.saved_cursor.hash(&mut state);
            (chat.earlier, chat.agent.held(), chat.agent.alone()).hash(&mut state);
            hash_answers(&chat.agent, &mut state);
            #[cfg(feature = "voice-local")]
            chat.dialogue.revision.hash(&mut state);
        }
        let seen = state.finish();
        if seen != self.shown {
            let owner = review.is_none().then(|| {
                (
                    self.index,
                    self.project().selected,
                    chat.saved_cursor.clone(),
                )
            });
            let key = match review {
                Some((run, review)) => format!("review {run} {}", review.request),
                None => format!(
                    "chat {} {} {}",
                    self.index,
                    self.project().selected,
                    chat.saved_cursor.as_ref().map_or(0, |c| c.page)
                ),
            };
            let blocks = transcript::blocks(chat, reusable);
            let turns = &chat.agent.history;
            self.transcript.events.reply(
                owner.is_some() && owner == self.reader,
                chat.agent.latest_id,
                turns.last().map_or("", |turn| turn.text.as_str()),
            );
            // The view still belongs to the previous chat until set(). Project
            // and chat slots are stable. Closing a project empties its slot.
            if let Some((project, index, page)) = self.reader.take()
                && let Some(chat) = self
                    .projects
                    .get_mut(project)
                    .filter(|p| !p.root.as_os_str().is_empty())
                    .and_then(|p| p.work.chats.get_mut(index))
                && chat.saved_cursor == page
                && !hold
            {
                chat.reading = self.transcript.reading();
            }
            if hold {
                self.transcript.hold();
            }
            self.transcript.set(&key, &blocks);
            if owner.is_none() {
                self.transcript.start();
            } else if let Some(place) = self.project_mut().chat_mut().reading.take() {
                self.transcript.restore(&place);
            }
            self.reader = owner;
            self.shown = seen;
            if matches!(
                self.find.surface,
                Some(find::Surface::Conversation | find::Surface::Prompt)
            ) {
                self.update_find(2);
            }
        }
    }
    // Act on a link from the conversation. A reply chooses the link's text,
    // so nothing opens outside the project without showing where it leads.
    pub fn follow(&mut self, href: &str, window: &mut Window, cx: &mut Context<Self>) {
        let number = |s: Option<&str>| s.and_then(|s| s.parse::<usize>().ok());
        if let Some(action) = href.strip_prefix("axio:") {
            if let Some((kind @ ("reuse" | "queue-reuse"), run)) = action.split_once('/')
                && let Ok(id) = run.parse::<u64>()
            {
                return self.act(
                    Command::Prompt(prompt::Command::ReusePrompt(id, kind == "queue-reuse")),
                    window,
                    cx,
                );
            }
            let mut parts = action.split('/');
            let (name, a, b) = (parts.next(), number(parts.next()), number(parts.next()));
            let chat = self.project().chat();
            if let Some(target) = chat.agent.turn_files()
                && let Some(action) = crate::turn_files::Action::parse(href, target.run)
            {
                return self.act(
                    Command::Turns(turns::Command::Files(action, target.run)),
                    window,
                    cx,
                );
            }
            if name == Some("changes") {
                if self.index != 0 && chat.agent.changes_link().as_deref() == Some(href) {
                    self.act(
                        Command::Changes(changes::Command::CompareScope(changes::Scope::All)),
                        window,
                        cx,
                    );
                }
                return;
            }
            if name == Some("history") {
                if let Some(target) = chat.saved_cursor.as_ref().and_then(|c| c.target(href)) {
                    self.read_saved_page(SavedRead::Page(target), window, cx);
                }
                return;
            }
            let code = match (name, a, b) {
                (Some("earlier"), Some(before), None) => {
                    if self.project_mut().chat_mut().earlier(before) {
                        self.sync_transcript();
                        self.transcript.start();
                        cx.notify();
                    }
                    return;
                }
                (Some("go-on"), Some(turn), None) => {
                    return self.act(
                        Command::Turns(turns::Command::GoOn(turn as u64)),
                        window,
                        cx,
                    );
                }
                (Some("stop"), Some(turn), None) => {
                    if chat.agent.target() == Some(turn as u64) {
                        self.act(Command::Turns(turns::Command::Stop), window, cx);
                    }
                    return;
                }
                (Some("copy"), Some(turn), None) => {
                    let command = chats::Command::CopyAnswer(turn as u64);
                    return self.act(Command::Chats(command), window, cx);
                }
                (Some("doctor"), None, None) => {
                    return self.act(Command::Terminal(terminal::Command::Doctor), window, cx);
                }
                (Some("access"), None, None) => {
                    return self.act(Command::Turns(turns::Command::Access), window, cx);
                }
                (Some("key"), None, None) => {
                    return self.act(Command::Settings(settings::Command::MissingKey), window, cx);
                }
                (Some("chatgpt"), None, None) => {
                    return self.act(Command::Settings(settings::Command::SignIn), window, cx);
                }
                (Some("details"), Some(i), None) => {
                    if let Some(answer) = self.project_mut().chat_mut().agent.history.get_mut(i) {
                        answer.details = !answer.details;
                        self.show_chat(true);
                    }
                    cx.notify();
                    return;
                }
                (Some("plan"), Some(i), None) => {
                    if let Some(answer) = self.project_mut().chat_mut().agent.history.get_mut(i)
                        && let Some(other) = &mut answer.other
                    {
                        other.whole_plan = !other.whole_plan;
                        self.show_chat(true);
                    }
                    cx.notify();
                    return;
                }
                (Some(kind @ ("step" | "all" | "helper")), Some(i), Some(id)) => {
                    if let Some(answer) = self.project_mut().chat_mut().agent.history.get_mut(i)
                        && match kind {
                            "all" => answer.widen(id as u64),
                            "helper" => answer.toggle_helper(id as u64),
                            _ => answer.toggle(id as u64),
                        }
                    {
                        self.show_chat(true);
                    }
                    cx.notify();
                    return;
                }
                (Some("code"), Some(turn), Some(n)) => chat
                    .agent
                    .history
                    .iter()
                    .find(|answer| answer.id == turn as u64)
                    .and_then(|answer| transcript::code_in(answer, n)),
                (Some("saved-code"), Some(i), Some(n)) => {
                    if chat.saved_code_link(i, n) != href {
                        return;
                    }
                    match chat.transcript.as_ref().and_then(|parts| parts.get(i)) {
                        Some(saved::Part::Reply(text)) => transcript::code(text, n),
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(code) = code {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(code));
                self.tell("Code copied");
                let turn = a.filter(|_| name == Some("code")).map(|turn| turn as u64);
                self.mark_copied(href.to_owned(), turn);
                cx.notify();
            }
            return;
        }
        match markdown::target(&self.project().root, href) {
            markdown::Target::File(path) => {
                let command = match markdown::link_position(href, &path) {
                    Some((line, column)) => {
                        Command::Files(files::Command::OpenAt(path, line, column))
                    }
                    None => Command::Files(files::Command::Open(path)),
                };
                self.act(command, window, cx)
            }
            markdown::Target::Web(address) => {
                if self.decision_pending(window) {
                    return;
                }
                let answer = decision::ask(
                    "Open this link in your browser?",
                    &address,
                    vec![("Open link", ())],
                    window,
                    cx,
                );
                self.confirming = true;
                cx.spawn_in(window, async move |this, cx| {
                    let open = answer.await.is_some();
                    let _ = this.update_in(cx, move |app, _, cx| {
                        app.confirming = false;
                        if open {
                            cx.open_url(&address);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            markdown::Target::Refused => {
                self.fail("That link does not lead to a project file or a web page.");
                cx.notify();
            }
        }
    }
    pub fn compact(&self, window: &Window) -> bool {
        let width = window.viewport_size().width;
        let available = width
            - if self.layout.sidebar {
                ui::sidebar_width(self.layout.sidebar_width, width)
            } else {
                px(0.)
            }
            - px(16.);
        ui::dock_width(self.layout.dock_width, available).is_none()
    }

    /// Whether the next frame takes the pane away, because there is no room for
    /// it beside the chat that somebody works in.
    pub(crate) fn makes_way(&self, window: &Window, cx: &App) -> bool {
        let pane = self.project().dock.map(|dock| (self.index, dock));
        // One that opened since the last look stays in front.
        let beside = pane.is_some() && pane == self.layout.beside;
        beside && self.compact(window) && self.in_chat(window, cx)
    }

    /// Keeps the chat on screen while somebody works in it. Only `render` calls
    /// it, because clicks go to what is on screen until the next frame.
    pub(crate) fn keep_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fits = !self.compact(window);
        let makes_way = self.makes_way(window, cx);
        if makes_way {
            // What was typed in the file goes into its tab first.
            self.capture();
            self.layout.refresh = None;
        }
        let back = self.project_mut().share(fits, makes_way);
        let pane = self.project().dock.map(|dock| (self.index, dock));
        self.layout.beside = pane.filter(|_| fits);
        if back {
            // Before anything else. With the editor as the pane, `capture` writes
            // what that shows into this project's tab, and after a switch it can
            // still show another project's file.
            self.show_file(cx);
            self.find_in_edited_file();
            // Waits, so that dragging the edge to and fro reads it once.
            let pause = std::time::Duration::from_millis(200);
            let pause = cx.background_executor().timer(pause);
            let shown = |app: &Self| {
                let p = app.project();
                (p.root.clone(), p.dock, p.active.clone())
            };
            let back = shown(self);
            self.layout.refresh = Some(cx.spawn_in(window, async move |this, cx| {
                pause.await;
                let _ = this.update_in(cx, |app, window, cx| {
                    // Whatever is there instead was read when it opened.
                    if shown(app) == back {
                        app.look_again(window, cx);
                    }
                });
            }));
        }
    }

    /// Whether the keyboard is in the chat, or goes back there once the page or
    /// the list in front of it closes.
    fn in_chat(&self, window: &Window, cx: &App) -> bool {
        let front = match &self.page {
            Some(page) => page.restore(),
            None => self.picker.as_ref().and_then(|list| list.restore()),
        };
        let Some(at) = front.cloned().or_else(|| window.focused(cx)) else {
            return false;
        };
        let searched = self.find.surface;
        at == self.editor.view.focus_handle(cx)
            || at == self.transcript.view.focus_handle(cx)
            || self.of_card(&at, window, cx)
            || matches!(
                searched,
                Some(find::Surface::Conversation | find::Surface::Prompt)
            ) && at == self.find.field.view.focus_handle(cx)
    }

    pub fn show_field(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        if self.input == Some(field) {
            self.cancel_field(window, cx);
            return;
        }
        self.end_message_search();
        self.close_field();
        self.layout.sidebar = true;
        self.input = Some(field);
        let text = if field == Field::Rename {
            self.project().chat().label()
        } else {
            String::new()
        };
        self.field.set(
            &text,
            if field == Field::Rename {
                (5, "Chat name")
            } else {
                (4, "Search chats")
            },
            text.encode_utf16().count(),
            "",
            cx,
        );
        self.type_in_field(window, cx);
    }
    pub fn cancel_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_message_search();
        self.close_field();
        if self.page.is_none() && self.work().expanded {
            // The next Return would run what waits in the shell.
            window.focus(&self.focus, cx);
        } else {
            self.focus_surface(window, cx);
        }
    }
}
