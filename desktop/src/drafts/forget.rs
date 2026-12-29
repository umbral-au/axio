//! What Axio keeps about a chat outside its session goes just before the
//! session does. A crash in between leaves a chat without its name or draft,
//! never a name or a draft without its chat.
use super::*;
use crate::project::Chat;
use crate::saved::delete::{self, Outcome, Unsent};
use crate::{Axio, Context, PromptButton, PromptLevel, Window, work};

impl Project {
    /// The saved session of a chat that can be deleted now, or why it cannot.
    fn deletable(&self, n: usize) -> Result<&str, &'static str> {
        let chat = &self.work.chats[n];
        if chat.agent.running() {
            return Err("Stop this chat first. Nothing was deleted.");
        }
        if self.loading {
            return Err("Wait for history to finish loading.");
        }
        let id = chat.agent.session.as_deref();
        id.ok_or("Axio has nothing saved of this chat yet.")
    }

    /// Takes the chat with this session out of the window, along with every
    /// local copy about it. If one of those cannot go, all of it stays.
    pub(super) fn take_chat(&mut self, data: &Path, n: usize, now: u64) -> io::Result<Chat> {
        let id = self.work.chats[n].agent.session.clone();
        let id = id.ok_or_else(reject)?;
        let key = fingerprint(id.as_bytes());
        let empty = Chat {
            deleted: true,
            ..Default::default()
        };
        let chat = std::mem::replace(&mut self.work.chats[n], empty);
        let erased = self
            .drop_choice(&key, now)
            .and_then(|()| self.drop_queue(data, &key, now))
            .and_then(|()| self.drop_draft(data, &key, now));
        if let Err(error) = erased {
            self.put_back(data, n, chat, now);
            return Err(error);
        }
        self.left.retain(|left| left.key != key);
        self.returning.take_if(|(at, own)| *at == n || *own == key);
        self.unlist(&id);
        if self.selected == n {
            match self.matching("", false).first() {
                Some(&next) => self.choose_chat(next),
                None => self.new_chat(),
            }
        }
        Ok(chat)
    }

    /// Returns a chat that was not deleted after all.
    pub(super) fn put_back(&mut self, data: &Path, n: usize, chat: Chat, now: u64) {
        self.work.chats[n] = chat;
        // The chat is whole without its name, and the window still has that.
        let _ = self.remember_chat(data, n, now);
        let _ = self.save_queues(now);
    }

    // A draft of an open chat goes by its place. One that nobody recovered yet
    // can name the chat it was shown with.
    fn drop_draft(&mut self, data: &Path, key: &str, now: u64) -> io::Result<()> {
        if self.drafts.is_some() {
            return self.flush_recovery(false).map(drop);
        }
        if !Store::available(data, &self.root) {
            return Ok(());
        }
        let mut store = Store::open(data, &self.root, now)?;
        let mut entries = store.entries.clone();
        entries.retain(|_, (draft, _)| draft.shown.as_deref() != Some(key));
        if entries.len() != store.entries.len() {
            store.version = store.write(&entries, store.layout.as_ref())?;
            store.entries = entries;
        }
        Ok(())
    }

    /// Takes a deleted chat out of the lists of saved chats.
    pub(super) fn unlist(&mut self, id: &str) {
        self.organized.retain(|row| row.id != id);
        let found = self.saved_matches.iter_mut().map(|(_, page)| page);
        for page in self.catalog.iter_mut().chain(found) {
            page.rows.retain(|row| row.id != id);
            page.matches.remove(id);
        }
        // Each later page now starts one chat further on.
        self.catalog.take_if(|page| page.paged());
        self.saved_matches.take_if(|(_, page)| page.paged());
    }
}

impl Axio {
    /// Says what goes with the chat on screen and asks before any of it does.
    pub fn confirm_delete_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        let (i, n) = (self.index, self.project().selected);
        let p = self.project();
        let id = match p.deletable(n) {
            Ok(id) => id.to_owned(),
            Err(why) => return self.tell(why),
        };
        let root = p.root.clone();
        let (folder, session) = (root.clone(), id.clone());
        let looked = cx.background_executor().spawn(async move {
            let exe = work::executable().map_err(|_| "Could not find the bundled engine.")?;
            let contents = delete::contents(&exe, &folder, &session)?;
            Ok::<_, &str>((exe, contents))
        });
        // Another chat can be on screen by the time there is an answer.
        let shown = move |app: &Self, id: &str| {
            let p = app.project();
            app.index == i && p.root == root && p.selected == n && p.deletable(n) == Ok(id)
        };
        cx.spawn_in(window, async move |this, cx| {
            let looked = looked.await;
            let asked = this.update_in(cx, |app, window, cx| {
                if !shown(app, &id) || app.decision_pending(window) || app.picker.is_some() {
                    return None;
                }
                cx.notify();
                let (exe, contents) = match looked {
                    Ok(looked) => looked,
                    Err(why) => {
                        app.fail(why);
                        return None;
                    }
                };
                app.capture();
                let chat = app.project().chat();
                let unsent = Unsent {
                    draft: chat.has_draft(),
                    queued: chat.follow_ups.len(),
                };
                let answer = window.prompt(
                    PromptLevel::Warning,
                    &format!("Delete “{}” for good?", chat.label()),
                    Some(&delete::question(&contents, unsent)),
                    &[
                        PromptButton::cancel("Keep chat"),
                        PromptButton::new("Delete chat"),
                    ],
                    cx,
                );
                app.confirming = true;
                Some((exe, contents, answer))
            });
            let Ok(Some((exe, contents, answer))) = asked else {
                return;
            };
            let yes = matches!(answer.await, Ok(1));
            let taken = this.update_in(cx, |app, window, cx| {
                app.confirming = false;
                cx.notify();
                if !yes {
                    return None;
                }
                if !shown(app, &id) {
                    app.fail("The chat changed after you were asked. Nothing was deleted.");
                    return None;
                }
                let chat = app.clear_chat(&id, window, cx)?;
                // Nothing else is asked, and Axio stays open, until it is done.
                app.confirming = true;
                Some((app.project().root.clone(), chat))
            });
            let Ok(Some((root, chat))) = taken else {
                return;
            };
            let session = id.clone();
            let deleting = cx
                .background_executor()
                .spawn(async move { delete::delete(&exe, &root, &session, &contents) });
            let outcome = deleting.await;
            let _ = this.update(cx, |app, cx| {
                app.confirming = false;
                cx.notify();
                let p = &mut app.projects[i];
                match outcome {
                    Outcome::Deleted { all } => {
                        p.unlist(&id);
                        app.tell(if all {
                            "Chat deleted."
                        } else {
                            "Chat deleted. Axio removes what is left of its files the next time it lists chats."
                        });
                    }
                    Outcome::Kept(why) => {
                        if let Ok(data) = data_dir() {
                            p.put_back(&data, n, chat, now());
                        }
                        app.fail(why);
                    }
                }
            });
        })
        .detach();
    }

    // Takes the chat on screen out of the window and out of Axio's own files.
    fn clear_chat(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Chat> {
        self.capture();
        self.close_find();
        let (i, n) = (self.index, self.project().selected);
        let cleared = data_dir().and_then(|data| {
            let recent = recent::leave_chat(&data, &fingerprint(id.as_bytes()), now())?;
            Ok((recent, self.project_mut().take_chat(&data, n, now())?))
        });
        let Ok((recent, chat)) = cleared else {
            self.fail("Axio could not clear what it keeps about this chat, such as its name or draft. Close other Axio windows, then try again. Nothing was deleted.");
            return None;
        };
        self.recent = recent;
        self.editor.forget(&format!("chat {i} {n}"));
        self.switch_to_chat(window, cx);
        self.save_place();
        Some(chat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drafts::tests as kit;
    use crate::project::{FollowUp, fixture};
    use crate::saved::{Search, page};

    const WORDS: [&str; 5] = [
        "Reef name",
        "reef draft",
        "reef next",
        "reef prompt",
        "reef-session",
    ];

    fn row(id: &str) -> crate::saved::Saved {
        crate::saved::Saved {
            title: format!("{id} prompt"),
            ..kit::history_row(id)
        }
    }

    /// Every file under `dir` in one text.
    fn everything(dir: &Path) -> String {
        let mut text = String::new();
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                text += &everything(&path);
            } else {
                text += &kit::stored(&path);
            }
        }
        text
    }

    /// A project with two chats. All that Axio can keep about them is on disk.
    fn two(root: &Path, data: &Path) -> Project {
        let mut p = Project::open(root).unwrap();
        p.keep = Some(Keep::Drafts);
        p.enable_recovery(data, false, None).unwrap();
        p.enable_queues(data, false, now()).unwrap();
        for (id, name) in [("lagoon-session", "Lagoon"), ("reef-session", "Reef")] {
            let word = name.to_lowercase();
            let n = p.restore(row(id), vec![]);
            let chat = &mut p.work.chats[n];
            chat.custom_title = format!("{name} name");
            chat.pinned = true;
            chat.note = format!("{word} draft");
            chat.follow_ups
                .push_back(FollowUp::new(&format!("{word} next"), now()));
            p.remember_chat(data, n, now()).unwrap();
        }
        p.choose_chat(2);
        p.save_queues(now()).unwrap();
        p.flush_recovery(false).unwrap();
        p
    }

    /// The two chats as every list of saved chats has them.
    fn listed(p: &mut Project) {
        let line = |id| {
            let found = json!({"role":"reply","excerpt":"low tide"});
            json!({"id":id,"first":"When?","turns":1,"state":"ready","match":found}).to_string()
        };
        let out = [line("lagoon-session"), line("reef-session")].join("\n");
        let search = Search::messages("tide");
        p.catalog = Some(page(&out, 0, None).unwrap());
        p.saved_matches = Some((search.clone(), page(&out, 0, Some(&search)).unwrap()));
        p.organized = vec![row("lagoon-session"), row("reef-session")];
    }

    #[test]
    fn a_chat_without_a_saved_session_or_with_one_that_is_loading_waits() {
        let mut p = Project::default();
        assert!(p.deletable(0).is_err());
        let n = p.restore(row("reef-session"), vec![]);
        assert_eq!(p.deletable(n), Ok("reef-session"));
        p.loading = true;
        assert!(p.deletable(n).is_err());
    }

    #[test]
    fn a_deleted_chat_leaves_no_trace_and_the_others_stay_as_they_were() {
        let (root, data) = (fixture(), fixture());
        let mut p = two(&root, &data);
        listed(&mut p);
        let before = everything(&data);
        let key = fingerprint(b"reef-session");
        let place = |p: &Project| format!("{:?}", place::rows(std::slice::from_ref(p), 0, now()));
        assert!(place(&p).contains(&key));
        for word in ["Reef name", "reef draft", "reef next", &key] {
            assert!(before.contains(word), "{word} is not kept to begin with");
        }
        let taken = p.take_chat(&data, 2, now()).unwrap();
        assert_eq!(taken.agent.session.as_deref(), Some("reef-session"));
        let after = everything(&data);
        for word in WORDS.iter().copied().chain([key.as_str()]) {
            assert!(!after.contains(word), "{word} is still on disk");
        }
        for word in ["Lagoon name", "lagoon draft", "lagoon next"] {
            assert!(after.contains(word), "{word} went as well");
        }
        assert!(!place(&p).contains(&key));
        // Nor does any list lead to it, while the other chats keep their rows.
        assert!(p.organized.iter().all(|row| row.id != "reef-session"));
        let (_, found) = p.saved_matches.as_ref().unwrap();
        for page in [p.catalog.as_ref().unwrap(), found] {
            assert!(page.rows.iter().all(|row| row.id == "lagoon-session"));
            assert!(!page.matches.contains_key("reef-session"));
        }
        assert_eq!(p.matching("", false), [1, 0]);
        assert_eq!(p.work.chats[1].note, "lagoon draft");
        // Later saves bring nothing back.
        p.save_queues(now()).unwrap();
        p.flush_recovery(false).unwrap();
        let after = everything(&data);
        assert!(!WORDS.iter().any(|word| after.contains(word)) && !after.contains(&key));
    }

    #[test]
    fn an_empty_place_is_no_chat_to_choose_or_to_move_a_draft_to() {
        let (root, data) = (fixture(), fixture());
        let mut p = two(&root, &data);
        p.take_chat(&data, 2, now()).unwrap();
        assert!(p.work.chats[2].deleted && !p.work.chats[2].draft_idle());
        assert!(p.matching("", true).is_empty());
        assert_ne!(p.selected, 2, "a deleted chat stays on screen");
        let names = crate::ui::chat_names(&p.work.chats);
        assert_eq!(
            names[0],
            Chat::default().label(),
            "counted with the gone one"
        );
    }

    #[test]
    fn the_only_chat_makes_room_for_an_empty_one() {
        let (root, data) = (fixture(), fixture());
        let mut p = Project::open(&root).unwrap();
        let n = p.restore(row("reef-session"), vec![]);
        p.work.chats[0].archived = true;
        p.choose_chat(n);
        p.take_chat(&data, n, now()).unwrap();
        assert!(!p.chat().deleted && !p.chat().archived);
        assert!(!p.chat().has_messages() && p.chat().agent.session.is_none());
        assert!(!data.join("desktop").exists(), "a file for nothing");
    }

    #[test]
    fn a_chat_that_was_not_deleted_gets_everything_back() {
        let (root, data) = (fixture(), fixture());
        let mut p = two(&root, &data);
        let before = everything(&data);
        let taken = p.take_chat(&data, 2, now()).unwrap();
        p.put_back(&data, 2, taken, now());
        p.flush_recovery(false).unwrap();
        for word in ["Reef name", "reef draft", "reef next"] {
            assert!(before.contains(word) && everything(&data).contains(word));
        }
        assert_eq!(p.work.chats[2].label(), "Reef name");
        assert!(p.work.chats[2].pinned && !p.work.chats[2].deleted);
        assert!(p.matching("", false).contains(&2));
    }

    // Something else changed a file, so what is in it is not certain.
    #[test]
    fn a_copy_that_cannot_go_keeps_the_chat() {
        let (root, data) = (fixture(), fixture());
        for file in [
            CHAT_FILE,
            DRAFT_FILE,
            Location("desktop/queues", "queues.json"),
        ] {
            let _ = fs::remove_dir_all(data.join("desktop"));
            let mut p = two(&root, &data);
            let path = file.path(&data, &p.root);
            let mut raw = fs::read(&path).unwrap();
            raw.push(b' ');
            fs::write(&path, &raw).unwrap();
            assert!(p.take_chat(&data, 2, now()).is_err(), "{path:?}");
            let chat = &p.work.chats[2];
            assert_eq!(chat.agent.session.as_deref(), Some("reef-session"));
            assert!(chat.note == "reef draft" && chat.follow_ups.len() == 1);
            assert_eq!(p.selected, 2);
        }
        let _ = fs::remove_dir_all(data.join("desktop"));
        let mut p = two(&root, &data);
        p.organization = None;
        p.organization_unavailable = true;
        assert!(p.take_chat(&data, 2, now()).is_err());
    }

    // Copies that wait for the person to choose recovery are files as well.
    #[test]
    fn copies_that_nobody_recovered_yet_go_too() {
        let (root, data) = (fixture(), fixture());
        let mut p = two(&root, &data);
        p.finish_recovery();
        drop(p);
        let mut p = Project::open(&root).unwrap();
        p.open_organization(&data, now()).unwrap();
        p.check_queues(&data, now());
        assert!(p.queues_found);
        let n = p.restore(row("reef-session"), vec![]);
        p.take_chat(&data, n, now()).unwrap();
        let after = everything(&data);
        for word in ["Reef name", "reef draft", "reef next"] {
            assert!(!after.contains(word), "{word} is still on disk");
        }
        assert!(after.contains("Lagoon name") && after.contains("lagoon next"));
        assert!(p.queues_found);
    }

    #[test]
    fn the_places_to_return_to_lose_the_chat_and_keep_the_project() {
        let (root, data) = (fixture(), fixture());
        let p = two(&root, &data);
        recent::remember(&data, &p.root, Some("reef-session"), now()).unwrap();
        let key = fingerprint(b"reef-session");
        let rows = recent::leave_chat(&data, &key, now()).unwrap();
        assert!(rows.len() == 1 && rows[0].path == p.root && rows[0].chat.is_none());
        let kept = kit::stored(&data.join("desktop/recent/index/projects.json"));
        assert!(!kept.contains(&key), "{kept}");
        assert!(recent::load(&data, now()).unwrap() == rows);
        // Another chat's shortcut is left alone.
        recent::remember(&data, &p.root, Some("lagoon-session"), now()).unwrap();
        let rows = recent::leave_chat(&data, &key, now()).unwrap();
        assert!(rows[0].chat.is_some());
    }
}
