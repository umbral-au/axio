use super::*;
pub use crate::chats::SavedRead;

impl Axio {
    pub fn switch_to_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.archived = false;
        self.input = None;
        self.manage = false;
        let home = group::home(&self.projects, self.index);
        self.projects[home].collapsed = false;
        if self.compact(window) {
            self.project_mut().dock = None;
        }
        self.display_chat(window, cx);
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| {
                if app.editor.focused(window, cx) {
                    app.focus_editor(window, cx);
                }
            });
        });
    }
    /// After a chat left the list, shows the first one of its heading.
    pub fn show_next_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let home = group::home(&self.projects, self.index);
        let rows = group::rows(&self.projects, home, "", false, (0, 0));
        if let Some(&(i, n)) = rows.first()
            && (i, n) != (self.index, self.project().selected)
        {
            self.index = i;
            self.project_mut().choose_chat(n);
            self.display(window, cx);
        }
    }
    pub fn follow_reply(&mut self) {
        self.project_mut().chat_mut().reading = None;
        self.transcript.follow();
    }

    // Hand the chat on screen to the conversation view when it has changed.
    pub fn sync_transcript(&mut self) {
        self.show_chat(false)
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
            for answer in &chat.agent.history {
                (answer.prompt.len(), answer.text.len(), answer.status).hash(&mut state);
                (answer.cause, answer.details).hash(&mut state);
                (&answer.tools, answer.unlisted()).hash(&mut state);
                answer.review.hash(&mut state);
            }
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
                (Some("copy"), Some(i), None) => {
                    return self.act(Command::Chats(chats::Command::CopyAnswer(i)), window, cx);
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
                (Some(kind @ ("step" | "all")), Some(i), Some(id)) => {
                    if let Some(answer) = self.project_mut().chat_mut().agent.history.get_mut(i)
                        && if kind == "all" {
                            answer.widen(id as u64)
                        } else {
                            answer.toggle(id as u64)
                        }
                    {
                        self.show_chat(true);
                    }
                    cx.notify();
                    return;
                }
                (Some("code"), Some(i), Some(n)) => chat
                    .agent
                    .history
                    .get(i)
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
                let answer = ask::choose(
                    PromptLevel::Info,
                    "Open this link in your browser?",
                    &address,
                    vec![(None, "Cancel"), (Some(()), "Open link")],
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
            - if self.sidebar {
                ui::sidebar_width(self.sidebar_width, width)
            } else {
                px(0.)
            }
            - px(16.);
        ui::dock_width(self.dock_width, available).is_none()
    }
    pub fn show_field(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        if self.input == Some(field) {
            self.cancel_field(window, cx);
            return;
        }
        self.end_message_search();
        self.sidebar = true;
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
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| {
                if app.input.is_some() {
                    window.focus(&app.field.view.focus_handle(cx), cx);
                    app.field.focus_text();
                }
            });
        });
    }
    pub fn cancel_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_message_search();
        self.input = None;
        self.focus_surface(window, cx);
    }
    pub fn apply_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field.text();
        let title = text.trim();
        if self.input != Some(Field::Rename) {
            return;
        }
        if (title.is_empty() && self.project().chat().custom_title.is_empty())
            || title.chars().count() > 80
            || title
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            self.fail("Use a single line of 1–80 characters.");
            return;
        }
        if self.project().chat().label() != title {
            let chat = self.project_mut().chat_mut();
            chat.custom_title = title.into();
            self.remember_current(self.project().selected);
        }
        self.cancel_field(window, cx);
    }
}
