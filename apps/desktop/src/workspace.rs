use super::*;

enum History {
    // A page, then the chats asked for by key and those found.
    List(saved::Page, Vec<String>, Vec<saved::Saved>),
    Transcript(saved::Saved, saved::Transcript),
}

pub enum SavedRead {
    Page(usize),
    Search(saved::Search),
    Refresh,
}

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
    /// The projects under the heading of the one on screen.
    pub fn folders_here(&self) -> Vec<usize> {
        group::members(&self.projects, group::home(&self.projects, self.index))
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

    pub fn refresh_visible(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.index;
        let p = self.project_mut();
        if p.dock == Some(Dock::Changes) {
            return self.refresh_changes(window, cx);
        }
        if !p.editing() {
            self.refresh_files(false, window, cx);
            return;
        }
        let root = p.root.clone();
        let name = p.active.clone().unwrap();
        let read = cx.background_executor().spawn(async move {
            let data = project::regular(&root, &name).and_then(|path| project::read_text(&path));
            (name, data)
        });
        // A later check, save, reload or removal cancels delivery of this read.
        p.editor_scan = Some(cx.spawn_in(window, async move |this, cx| {
            let (name, data) = read.await;
            let _ = this.update_in(cx, move |app, _, cx| {
                let p = &mut app.projects[index];
                p.editor_scan = None;
                if index != app.index || !p.editing() || p.active.as_ref() != Some(&name) {
                    return;
                }
                app.apply_disk_read(&name, data, cx);
            });
        }));
    }

    fn apply_disk_read(
        &mut self,
        name: &str,
        data: std::io::Result<String>,
        cx: &mut Context<Self>,
    ) {
        // A native keystroke can precede its change notification.
        if !self.project().review {
            self.capture_file();
        }
        let p = &mut self.projects[self.index];
        let b = p.buffers.get_mut(name).unwrap();
        let changed = b.observe_disk(data);
        p.stale |= changed;
        if p.review {
            if !changed {
                return;
            }
            self.document
                .review(project::diff(b.baseline(), &b.text), cx);
        } else if !b.keep_edits()
            && let Some(location) = self.document.location()
            && let Some(project::Conflict::Changed(next)) = &b.conflict
        {
            let relocate = |at| project::position::relocate(&b.text, next, at);
            let cursor = relocate(self.document.cursor());
            let viewport = self.document.viewport().map(|mut view| {
                view.at = relocate(view.at);
                view
            });
            let selection = self.document.selection().and_then(|range| {
                project::Selection::surviving(
                    &b.text,
                    next,
                    range,
                    location.anchor > location.caret,
                )
            });
            b.text.clone_from(next);
            b.original.clone_from(next);
            b.conflict = None;
            p.stale = true;
            let key = self.file_key();
            let text = &self.project().current().unwrap().text;
            self.document
                .set(text, (1, "File editor"), cursor, &key, cx);
            if let Some(at) = selection {
                self.document.restore_location(at);
            }
            if let Some(view) = viewport {
                self.document.restore_viewport(view);
            }
            let at = self.document.location();
            self.project_mut().remember_selection(at);
            self.capture_layout();
            self.tell(format!("Reloaded {name} after a change on disk."));
        } else if !changed {
            return;
        }
        if self.find.surface == Some(find::Surface::Document) {
            self.update_find(2);
        }
        cx.notify();
    }

    // Replacing the task cancels delivery of the previous listing. A folder
    // toggle or project removal also drops the task, so a late disk read
    // cannot reopen a collapsed branch or replace another project's list.
    pub fn refresh_files(&mut self, reveal: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.project().dock != Some(Dock::Files) {
            return;
        }
        let index = self.index;
        let p = self.project_mut();
        let mut scan = p.files.scan(&p.root);
        if reveal && let Some(dir) = p.active.as_deref().and_then(|f| Path::new(f).parent()) {
            scan.reveal(dir);
        }
        let read = cx.background_executor().spawn(async move { scan.read() });
        p.file_scan = Some(cx.spawn_in(window, async move |this, cx| {
            let listing = read.await;
            let _ = this.update_in(cx, move |app, _, cx| {
                let p = &mut app.projects[index];
                p.file_scan = None;
                match listing {
                    Ok(tree) => p.files = tree,
                    Err(_) if index == app.index && p.dock == Some(Dock::Files) => {
                        app.fail("Could not refresh Files. Check the project folder.");
                    }
                    Err(_) => {}
                }
                cx.notify();
            });
        }));
    }

    pub fn compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 || self.project().comparing {
            return;
        }
        let p = self.project_mut();
        p.comparing = true;
        p.patch = None;
        p.stale = false;
        self.inspect(self.index, window, cx);
    }

    /// Compares again behind the list on screen if something changed since.
    /// Events ask for this, never a timer.
    pub fn refresh_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checking = self.git_check.is_some();
        let p = self.project_mut();
        if p.dock != Some(Dock::Changes)
            || p.snapshot.is_none()
            || !p.stale
            || p.inspecting
            || p.git_writing
            || checking
        {
            return;
        }
        p.stale = false;
        self.inspect(self.index, window, cx);
    }

    // Only one worker reads Git for a project. What is asked for while it
    // runs starts when it ends.
    fn inspect(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let p = &mut self.projects[index];
        if std::mem::replace(&mut p.inspecting, true) {
            return;
        }
        let root = p.root.clone();
        let scope = p.change_scope;
        let reference = p.reference.clone();
        let replaces = p.comparing;
        self.refresh_branch(index, cx);
        let task = cx.background_executor().spawn(async move {
            match reference.as_deref() {
                Some(changes::Reference::Branch(b)) => changes::inspect_since(&root, b),
                Some(changes::Reference::Commit(c)) => changes::history::inspect(&root, c),
                None => changes::inspect_scope(&root, scope),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                let p = &mut app.projects[index];
                p.inspecting = false;
                cx.notify();
                if p.comparing && !replaces {
                    // Another list was chosen meanwhile.
                    return app.inspect(index, window, cx);
                }
                let again = p.stale;
                if replaces {
                    p.finish_comparison(result);
                    if p.patch.is_none() {
                        p.change_scroll.set_offset(gpui::Point::default());
                    }
                } else {
                    p.refresh_comparison(result);
                    // The next frame draws the list, the one after it can move it.
                    cx.on_next_frame(window, move |_, window, cx| {
                        cx.on_next_frame(window, move |app, _, cx| {
                            app.projects[index].settle_row();
                            cx.notify();
                        });
                    });
                }
                if again && index == app.index {
                    app.refresh_changes(window, cx);
                }
            });
        })
        .detach();
    }

    /// Reads whose worktree a folder is and on which branch, after something
    /// that could have changed it. Git isn't started for this. The disk may be
    /// slow, so the window doesn't wait for it.
    pub fn refresh_branch(&mut self, index: usize, cx: &mut Context<Self>) {
        let p = &mut self.projects[index];
        if !p.git || !p.linking.begin() {
            return;
        }
        let (root, folder) = (p.root.clone(), p.root.clone());
        let read = cx
            .background_executor()
            .spawn(async move { group::Linked::read(&folder) });
        cx.spawn(async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |app, cx| {
                let p = &mut app.projects[index];
                if p.root != root {
                    return;
                }
                if p.linking.end() {
                    app.refresh_branch(index, cx);
                }
                if group::relate(&mut app.projects, index, found, app.index) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn find_saved_prompt(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let lower = query.to_lowercase();
        if self.project().chat().prompt_preview(&lower).is_some() {
            self.project_mut().chat_mut().reveal_prompt(&lower);
            self.sync_transcript();
            self.find.field.set(query, (6, "Find"), 0, "", cx);
            self.run_find(find::Command::Show, window, cx);
            self.update_find(3);
        }
    }

    // Go to the message a reply search listed. The page can hold other
    // matches, so say why when that one can't be shown.
    fn find_saved_message(
        &mut self,
        query: &str,
        hit: Option<saved::Hit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let found = self.project_mut().chat_mut().reveal_message(query, hit);
        self.sync_transcript();
        if hit.is_some_and(|hit| hit.continues) {
            // The page ends inside the match.
            self.transcript.latest();
        }
        let ordinal = found?;
        self.find.field.set(query, (6, "Find"), 0, "", cx);
        self.run_find(find::Command::Show, window, cx);
        if matches!(
            self.find.surface,
            Some(find::Surface::Conversation | find::Surface::Prompt)
        ) && !self.show_message(query, ordinal)
        {
            return Err("The conversation changed before the match could be shown.");
        }
        Ok(())
    }

    // Open a chat that is already in this window at its match.
    pub fn open_match(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        let lower = query.to_lowercase();
        let p = self.project();
        let chat = p.chat();
        if p.message_match(chat, &lower).is_some() {
            let saved = chat.saved_cursor.is_some();
            self.end_message_search();
            if saved {
                let search = saved::Search::messages(query);
                self.read_saved_page(SavedRead::Search(search), window, cx);
            } else if let Err(message) = self.find_saved_message(&query, None, window, cx) {
                self.tell(message);
            }
        } else if p.saved_hit(chat, &lower) && chat.prompt_preview(&lower).is_none() {
            let search = saved::Search::questions(query);
            self.read_saved_page(SavedRead::Search(search), window, cx);
        } else {
            self.find_saved_prompt(&query, window, cx);
        }
    }

    pub fn end_message_search(&mut self) {
        for project in &mut self.projects {
            project.end_message_search();
        }
    }

    // Replies can hold file contents and command output, so each search of
    // them is its own request.
    pub fn search_messages(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        for i in self.folders_here() {
            if i != 0 && !self.projects[i].loading {
                self.projects[i].reply_search = true;
                let search = saved::Search::messages(query.to_lowercase());
                self.request_saved(i, None, Some(search), None, window, cx);
            }
        }
    }

    pub fn load_saved(
        &mut self,
        index: usize,
        id: Option<String>,
        query: Option<String>,
        page: Option<saved::Direction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let search = query.map(|text| {
            let query = text.to_lowercase();
            // A result or another page belongs to the search that listed it.
            self.projects[index]
                .saved_matches
                .as_ref()
                .map(|(search, _)| search)
                .filter(|search| search.query == query && (id.is_some() || page.is_some()))
                .cloned()
                .unwrap_or_else(|| saved::Search::questions(query))
        });
        self.request_saved(index, id, search, page, window, cx);
    }

    // Only an explicit request asks the CLI to read and redact local sessions.
    fn request_saved(
        &mut self,
        index: usize,
        id: Option<String>,
        search: Option<saved::Search>,
        page: Option<saved::Direction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = &self.projects[index];
        if index == 0 || p.loading {
            return;
        }
        let selected = p.selected;
        let root = p.root.clone();
        let query = search.as_ref().map(|s| s.query.clone());
        let requested = if let Some(id) = id {
            let Some(row) = p
                .visible_saved(query.as_deref().unwrap_or_default(), self.archived)
                .into_iter()
                .find(|s| s.id == id)
            else {
                return;
            };
            Some(row.clone())
        } else {
            None
        };
        let listed = p.saved_page(query.as_deref().unwrap_or_default());
        // A local title match can come from an unfiltered catalog page.
        let filter = if requested.is_some() && listed.is_none() {
            None
        } else {
            search.clone()
        };
        let offset = if let Some(direction) = page {
            let Some(offset) = listed.and_then(|p| p.offset_for(direction)) else {
                return;
            };
            offset
        } else if requested.is_some() {
            listed.or(p.catalog.as_ref()).map_or(0, |p| p.offset)
        } else {
            0
        };
        if requested.as_ref().is_some_and(|s| s.state != "ready") {
            self.fail("This chat is unavailable. Refresh the list after it becomes ready.");
            return;
        }
        let keys = p.wanted_chats();
        let archived = self.archived;
        // A chat listed for its name alone may hold no match to show.
        let matched = requested.as_ref().is_some_and(|row| {
            let query = query.as_deref().unwrap_or_default();
            p.saved_match(&row.id, query).is_some()
        });
        if requested.is_some() {
            self.end_message_search();
        } else if page.is_none() && search.is_some() {
            // Results of another scope must not stand in for these.
            self.projects[index]
                .saved_matches
                .take_if(|(old, _)| Some(&*old) != search.as_ref());
        }
        self.projects[index].loading = true;
        let page_focus = window.focused(cx).filter(|_| {
            requested.is_none() && self.chat_browser.focus.contains_focused(window, cx)
        });
        let lookup = search.clone();
        let replies = search
            .as_ref()
            .is_some_and(|s| s.scope == saved::Scope::Messages);
        let cancel = (replies && requested.is_none())
            .then(std::sync::Arc::<std::sync::atomic::AtomicBool>::default);
        self.projects[index].message_scan = cancel.clone();
        let scan = cancel.clone();
        let task = cx.background_executor().spawn(async move {
            let exe = work::executable().map_err(|_| "Could not find the bundled engine.")?;
            match requested {
                None => {
                    let rows = if let Some(cancel) = scan {
                        saved::listing_until(
                            &|| saved::base(&exe, &root),
                            filter.as_ref(),
                            offset,
                            Some(&cancel),
                        )?
                    } else {
                        saved::list(&exe, &root, filter.as_ref(), offset)?
                    };
                    let organized = saved::selected(&exe, &root, &keys)?;
                    Ok(History::List(rows, keys, organized))
                }
                Some(s) if keys.contains(&s.key) => {
                    saved::transcript_selected(&exe, &root, &s.id, lookup.as_ref())
                        .map(|text| History::Transcript(s, text))
                }
                Some(s) => saved::transcript(&exe, &root, &s.id, filter.as_ref(), offset)
                    .map(|text| History::Transcript(s, text)),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
                    return;
                }
                app.capture();
                let pending = app.decision_pending(window);
                let covered = app.covered();
                let listed = app.folders_here();
                let on_screen = listed.contains(&index);
                let p = &mut app.projects[index];
                p.message_scan = None;
                p.loading = false;
                match result {
                    Err(e) => {
                        if on_screen {
                            app.fail(e);
                        }
                    }
                    Ok(History::List(rows, asked, organized)) => {
                        let current = on_screen
                            && archived == app.archived
                            && (!replies || p.reply_search)
                            && query.as_ref().is_none_or(|q| {
                                app.input == Some(Field::Search)
                                    && app.field.text().trim().to_lowercase() == *q
                            });
                        if query.is_some() && !current {
                            cx.notify();
                            return;
                        }
                        let key = query.as_deref().unwrap_or_default();
                        if page.is_some()
                            && !p.saved_page(key).is_some_and(|old| old.adjacent(&rows))
                        {
                            if current {
                                app.fail("Saved history changed. Refresh history or search again.");
                            }
                            cx.notify();
                            return;
                        }
                        let newer = rows.offset > 0;
                        let older = rows.offset_for(saved::Direction::Older).is_some();
                        let paged = newer || older;
                        p.found_chats(&asked, organized);
                        if let Some(search) = search {
                            p.saved_matches = Some((search, rows));
                        } else {
                            p.catalog = Some(rows);
                        }
                        let visible = p.visible_saved(key, archived);
                        let known = visible.is_empty();
                        if current && page_focus.is_some_and(|focus| focus.is_focused(window)) {
                            if let Some(row) = visible.first() {
                                app.chat_browser
                                    .focus_row(format!("saved-{index}-{}", row.id));
                            } else if !archived && newer {
                                app.chat_browser
                                    .focus_row(ui::page_row("Newer chats", index));
                            } else if !archived && older {
                                app.chat_browser
                                    .focus_row(ui::page_row("Older chats", index));
                            }
                        }
                        // Of several folders, the last answer speaks for all.
                        let known = known
                            && listed.iter().all(|&i| {
                                let p = &app.projects[i];
                                !p.loading && p.visible_saved(key, archived).is_empty()
                            });
                        if current && known {
                            app.tell(if paged {
                                "All chats on this page are already open or archived."
                            } else {
                                "No other saved chats match in this folder."
                            });
                        }
                    }
                    Ok(History::Transcript(row, parts)) => {
                        let current = app.index == index
                            && app.archived == archived
                            && p.selected == selected
                            && app.input.is_none()
                            && !covered
                            && app.find.surface.is_none()
                            && !pending;
                        // Restoring an archived row also changes a saved preference.
                        // Leaving that view withdraws the restore request.
                        if archived && !current {
                            cx.notify();
                            return;
                        }
                        let count = p.work.chats.len();
                        let restored = p.restore(row, parts.parts);
                        // A chat that was already open keeps its own page.
                        let hit = parts.hit.filter(|_| restored == count);
                        if restored == count {
                            let chat = &mut p.work.chats[restored];
                            chat.saved_cursor = Some(parts.cursor);
                            chat.saved_recall = parts.recall;
                        }
                        if current {
                            let unarchive = p.work.chats[restored].archived;
                            p.choose_chat(restored);
                            if unarchive {
                                app.remember_current(restored);
                            }
                            app.switch_to_chat(window, cx);
                            match search {
                                Some(search) if search.scope == saved::Scope::Messages => {
                                    let found =
                                        app.find_saved_message(&search.query, hit, window, cx);
                                    if let Err(message) = found
                                        && matched
                                    {
                                        app.tell(message);
                                    }
                                }
                                Some(search) => {
                                    app.find_saved_prompt(&search.query, window, cx);
                                }
                                None => {}
                            }
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Axio {
    pub fn read_saved_page(
        &mut self,
        request: SavedRead,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = self.index;
        let p = self.project();
        let selected = p.selected;
        let chat = p.chat();
        let (Some(current), Some(id)) = (chat.saved_cursor.clone(), chat.agent.session.clone())
        else {
            return;
        };
        if p.loading || self.confirming || self.input.is_some() || self.covered() {
            return;
        }
        if chat.agent.running() {
            self.tell("Wait for this turn to finish before paging through saved messages.");
            cx.notify();
            return;
        }
        let root = p.root.clone();
        let mut target = current.clone();
        let refresh = matches!(request, SavedRead::Refresh);
        let search = match request {
            SavedRead::Search(search) => Some(search),
            SavedRead::Page(page) if page > 0 && page <= current.pages && page != current.page => {
                target.page = page;
                None
            }
            SavedRead::Refresh if chat.can_refresh() => None,
            _ => return,
        };
        let needle = search.clone();
        let session = id.clone();
        self.project_mut().loading = true;
        self.close_find();
        self.tell("Reading saved messages…");
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let exe = work::executable().map_err(|_| "Could not find the bundled engine.")?;
            if refresh {
                saved::transcript_selected(&exe, &root, &session, None)
            } else {
                saved::turn_page(&exe, &root, &session, &target, needle.as_ref(), None)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                let pending = app.decision_pending(window);
                let covered = app.covered();
                let p = &mut app.projects[index];
                p.loading = false;
                cx.notify();
                if app.notice.text == "Reading saved messages…" {
                    app.notice.settle();
                }
                if app.index != index
                    || p.selected != selected
                    || pending
                    || app.input.is_some()
                    || covered
                    || app.find.surface.is_some()
                    || p.chat().agent.running()
                    || (refresh && !p.chat().can_refresh())
                    || p.chat().agent.session.as_ref() != Some(&id)
                    || p.chat().saved_cursor.as_ref() != Some(&current)
                {
                    return;
                }
                let history = match result {
                    Ok(data) => data,
                    Err(message) => {
                        app.fail(message);
                        return;
                    }
                };
                let chat = p.chat_mut();
                if refresh {
                    chat.saved_recall = history.recall;
                    app.editor.set_prompts(&chat.recall());
                } else if chat.saved_recall != history.recall {
                    app.fail("Saved chat changed. Use Refresh saved chat or reopen the project.");
                    return;
                }
                let latest = history.cursor.page == history.cursor.pages;
                chat.show_saved(history.parts, history.cursor);
                app.sync_transcript();
                if let Some(search) = search {
                    if search.scope == saved::Scope::Messages {
                        let found = app.find_saved_message(&search.query, history.hit, window, cx);
                        if let Err(message) = found {
                            app.tell(message);
                        }
                        return;
                    }
                    app.find_saved_prompt(&search.query, window, cx);
                    if app.find.surface.is_none() {
                        app.tell("No matching question on the saved chat’s active branch.");
                    }
                } else if latest {
                    app.transcript.latest();
                } else {
                    app.transcript.start();
                }
            });
        })
        .detach();
    }
}
