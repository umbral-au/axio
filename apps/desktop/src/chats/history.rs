//! Saved chats in the window: their list, a search in them, and opening one at its match or page.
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
            if i != 0 && !self.projects[i].history.loading {
                self.projects[i].history.reply_search = true;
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
                .history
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
        if index == 0 || p.history.loading {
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
            listed
                .or(p.history.catalog.as_ref())
                .map_or(0, |p| p.offset)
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
                .history
                .saved_matches
                .take_if(|(old, _)| Some(&*old) != search.as_ref());
        }
        self.projects[index].history.loading = true;
        let page_focus = window.focused(cx).filter(|_| {
            requested.is_none() && self.chat_browser.focus.contains_focused(window, cx)
        });
        let lookup = search.clone();
        let replies = search
            .as_ref()
            .is_some_and(|s| s.scope == saved::Scope::Messages);
        let cancel = (replies && requested.is_none())
            .then(std::sync::Arc::<std::sync::atomic::AtomicBool>::default);
        self.projects[index].history.message_scan = cancel.clone();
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
                p.history.message_scan = None;
                p.history.loading = false;
                match result {
                    Err(e) => {
                        if on_screen {
                            app.fail(e);
                        }
                    }
                    Ok(History::List(rows, asked, organized)) => {
                        let current = on_screen
                            && archived == app.archived
                            && (!replies || p.history.reply_search)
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
                            p.history.saved_matches = Some((search, rows));
                        } else {
                            p.history.catalog = Some(rows);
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
                                !p.history.loading && p.visible_saved(key, archived).is_empty()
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
        if p.history.loading || self.confirming || self.input.is_some() || self.covered() {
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
        self.project_mut().history.loading = true;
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
                p.history.loading = false;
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
