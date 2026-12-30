//! What Axio keeps about a chat outside its session goes just before the
//! session does. A crash in between leaves a chat without its name or draft,
//! never a name or a draft without its chat.
use super::*;
use crate::project::Chat;
use crate::saved::delete::{self, Outcome, Unsent};
use crate::{Axio, Context, Window, decision, work};

/// A chat on its way out. The rest is what only the disk had about it, for the
/// case that the chat stays after all.
#[derive(Default)]
pub(super) struct Taken {
    chat: Chat,
    choice: Option<chats::Preference>,
    queue: Option<queues::Row>,
    drafts: BTreeMap<String, (Draft, u64)>,
    // Whether the project's shortcut led to the chat.
    shortcut: bool,
}

const BUSY: &str = "Axio could not clear what it keeps about this chat, such as its name or draft. Close other Axio windows, then try again. Nothing was deleted.";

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
    pub(super) fn take_chat(&mut self, data: &Path, n: usize, now: u64) -> io::Result<Taken> {
        let id = self.work.chats[n].agent.session.clone();
        let id = id.ok_or_else(reject)?;
        let key = fingerprint(id.as_bytes());
        let mut empty = Chat {
            deleted: true,
            ..Default::default()
        };
        empty.agent.choice = self.work.chats[n].agent.choice.clone();
        let mut taken = Taken {
            chat: std::mem::replace(&mut self.work.chats[n], empty),
            ..Default::default()
        };
        if let Err(error) = self.erase_traces(data, &key, &mut taken, now) {
            self.put_back(data, n, taken, now)?;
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
        Ok(taken)
    }

    fn erase_traces(
        &mut self,
        data: &Path,
        key: &str,
        taken: &mut Taken,
        now: u64,
    ) -> io::Result<()> {
        taken.choice = self.drop_choice(data, key, now)?;
        taken.queue = self.drop_queue(data, key, now)?;
        taken.drafts = self.drop_drafts(data, key, now)?;
        taken.shortcut = recent::leave_chat(data, key, now)?;
        Ok(())
    }

    /// Returns a chat that was not deleted after all. The chat is whole even
    /// if one of the copies about it cannot be saved again.
    pub(super) fn put_back(
        &mut self,
        data: &Path,
        n: usize,
        taken: Taken,
        now: u64,
    ) -> io::Result<()> {
        let id = taken.chat.agent.session.as_deref();
        let key = id.map(|id| fingerprint(id.as_bytes()));
        self.work.chats[n] = taken.chat;
        let key = key.ok_or_else(reject)?;
        let choice = match taken.choice {
            Some(choice) => self.return_choice(data, &key, choice, now),
            None => self.remember_chat(data, n, now).map(drop),
        };
        let queue = match taken.queue {
            Some(row) => self.return_queue(data, row, now),
            None => self.save_queues(now).map(drop),
        };
        let drafts = self.return_drafts(data, taken.drafts, now);
        let shortcut = match taken.shortcut {
            true => recent::return_to(data, &self.root, &key, now),
            false => Ok(()),
        };
        choice.and(queue).and(drafts).and(shortcut)
    }

    /// What was written in the chat and never sent, also in copies that the
    /// user has not chosen to recover.
    fn unsent(&self, data: &Path, n: usize, key: &str, now: u64) -> io::Result<Unsent> {
        let chat = &self.work.chats[n];
        let mut unsent = Unsent {
            draft: chat.has_draft(),
            queued: chat.follow_ups.len() + self.unrecovered(data, key, now)?,
        };
        if self.drafts.is_none() && Store::available(data, &self.root) {
            let store = Store::open(data, &self.root, now)?;
            unsent.draft |= store.entries.values().any(|entry| shown_in(entry, key));
        }
        Ok(unsent)
    }

    // A draft of an open chat goes by its place. One that nobody recovered yet
    // can name the chat it was shown with. Returns those.
    fn drop_drafts(
        &mut self,
        data: &Path,
        key: &str,
        now: u64,
    ) -> io::Result<BTreeMap<String, (Draft, u64)>> {
        if self.drafts.is_some() {
            return self.flush_recovery(false).map(|_| BTreeMap::new());
        }
        if !Store::available(data, &self.root) {
            return Ok(BTreeMap::new());
        }
        let mut store = Store::open(data, &self.root, now)?;
        let (own, rest) = std::mem::take(&mut store.entries)
            .into_iter()
            .partition::<BTreeMap<_, _>, _>(|(_, entry)| shown_in(entry, key));
        if !own.is_empty() {
            store.write(&rest, store.layout.as_ref())?;
        }
        Ok(own)
    }

    fn return_drafts(
        &mut self,
        data: &Path,
        drafts: BTreeMap<String, (Draft, u64)>,
        now: u64,
    ) -> io::Result<()> {
        if drafts.is_empty() {
            return self.flush_recovery(false).map(drop);
        }
        let store = Store::open(data, &self.root, now)?;
        let mut entries = store.entries.clone();
        entries.extend(drafts);
        store.write(&entries, store.layout.as_ref()).map(drop)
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

fn shown_in((draft, _): &(Draft, u64), key: &str) -> bool {
    draft.shown.as_deref() == Some(key)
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
            let data = data_dir().map_err(|_| "Could not find Axio’s data folder.")?;
            let contents = delete::contents(&exe, &data, &folder, &session)?;
            Ok::<_, &str>((exe, data, contents))
        });
        // Another chat can be on screen by the time there is an answer.
        let shown = move |app: &Self, id: &str| {
            let p = app.project();
            app.index == i && p.root == root && p.selected == n && p.deletable(n) == Ok(id)
        };
        cx.spawn_in(window, async move |this, cx| {
            let looked = looked.await;
            let asked = this.update_in(cx, |app, window, cx| {
                if !shown(app, &id) || app.decision_pending(window) || app.covered() {
                    return None;
                }
                cx.notify();
                let (exe, data, contents) = match looked {
                    Ok(looked) => looked,
                    Err(why) => {
                        app.fail(why);
                        return None;
                    }
                };
                app.capture();
                let p = app.project();
                let Ok(unsent) = p.unsent(&data, n, &fingerprint(id.as_bytes()), now()) else {
                    app.fail(BUSY);
                    return None;
                };
                let chat = p.chat();
                let answer = decision::ask_or(
                    "Keep chat",
                    &format!("Delete “{}” for good?", chat.label()),
                    &delete::question(contents.as_ref(), unsent),
                    vec![("Delete chat", ())],
                    window,
                    cx,
                );
                app.confirming = true;
                Some((exe, data, contents, answer))
            });
            let Ok(Some((exe, data, contents, answer))) = asked else {
                return;
            };
            let yes = answer.await.is_some();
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
                let taken = app.clear_chat(&data, window, cx)?;
                // Nothing else is asked, and Axio stays open, until it is done.
                // No list of saved chats is read, which could still have it.
                app.confirming = true;
                app.project_mut().loading = true;
                let root = app.project().root.clone();
                app.show_next_chat(window, cx);
                Some((root, taken))
            });
            let Ok(Some((root, taken))) = taken else {
                return;
            };
            let (session, folder) = (id.clone(), data.clone());
            let deleting = cx.background_executor().spawn(async move {
                match contents {
                    Some(contents) => delete::delete(&exe, &folder, &root, &session, &contents),
                    None => Outcome::Deleted { all: true },
                }
            });
            let outcome = deleting.await;
            let _ = this.update(cx, |app, cx| {
                app.confirming = false;
                cx.notify();
                let p = &mut app.projects[i];
                p.loading = false;
                match outcome {
                    Outcome::Deleted { all } => {
                        p.unlist(&id);
                        app.tell(if all {
                            "Chat deleted."
                        } else {
                            "Chat deleted. Axio removes what is left of its files the next time it starts."
                        });
                    }
                    Outcome::Kept(why) => {
                        if p.put_back(&data, n, taken, now()).is_ok() {
                            app.fail(why);
                        } else {
                            app.fail(format!("{why} Axio could not save its name, draft or follow-ups again, so copy important text."));
                        }
                        app.reload_recent(&data);
                    }
                }
            });
        })
        .detach();
    }

    // Another window can hold the file for a moment. The old list is then
    // better than none.
    fn reload_recent(&mut self, data: &Path) {
        if let Ok(rows) = recent::load(data, now()) {
            self.recent = rows;
        }
    }

    // Takes the chat on screen out of the window and out of Axio's own files.
    fn clear_chat(
        &mut self,
        data: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Taken> {
        self.capture();
        self.close_find();
        let (i, n) = (self.index, self.project().selected);
        let Ok(taken) = self.project_mut().take_chat(data, n, now()) else {
            self.fail(BUSY);
            return None;
        };
        self.reload_recent(data);
        self.switch_to_chat(window, cx);
        // The switch sets the text of the chat aside.
        self.editor.forget(&format!("chat {i} {n}"));
        self.save_place();
        Some(taken)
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

    /// All that Desktop keeps in one text. The data folder of a test also holds
    /// the plain files of a made-up project, which Windows could not unseal.
    fn everything(data: &Path) -> String {
        under(&data.join("desktop"))
    }

    /// A lease is always empty, and Windows refuses to read it while its store
    /// is open.
    fn under(dir: &Path) -> String {
        let mut text = String::new();
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                text += &under(&path);
            } else if !path.ends_with(".lease") {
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
    fn the_chat_after_the_only_one_was_deleted_keeps_its_model() {
        let (root, data) = (fixture(), fixture());
        let mut p = Project::open(&root).unwrap();
        let agent = &mut p.chat_mut().agent;
        agent.session = Some("reef-session".into());
        agent.choice.model = Some("openai:gpt-tide".into());
        p.take_chat(&data, 0, now()).unwrap();
        let agent = &p.chat().agent;
        assert!(p.selected == 1 && agent.session.is_none());
        assert_eq!(agent.choice.model.as_deref(), Some("openai:gpt-tide"));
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
        assert_eq!(taken.chat.agent.session.as_deref(), Some("reef-session"));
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
        recent::remember(&data, &p.root, Some("reef-session"), now()).unwrap();
        let before = everything(&data);
        let taken = p.take_chat(&data, 2, now()).unwrap();
        let key = fingerprint(b"reef-session");
        assert!(!everything(&data).contains(&key));
        p.put_back(&data, 2, taken, now()).unwrap();
        for word in ["Reef name", "reef draft", "reef next", &key] {
            assert!(before.contains(word) && everything(&data).contains(word));
        }
        let shortcut = recent::load(&data, now()).unwrap().remove(0);
        assert_eq!(shortcut.chat.as_ref(), Some(&key));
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

    // They go in this order: name, follow-ups, draft, shortcut. What went
    // before the one that can't is on disk again.
    #[test]
    fn a_chat_that_stays_has_its_other_copies_again() {
        let queues = Location("desktop/queues", "queues.json");
        let gone = |step: usize| {
            let (root, data) = (fixture(), fixture());
            let mut p = two(&root, &data);
            recent::remember(&data, &p.root, Some("reef-session"), now()).unwrap();
            let shortcut = data.join("desktop/recent/index/projects.json");
            let files = [CHAT_FILE, queues, DRAFT_FILE].map(|file| file.path(&data, &p.root));
            let key = fingerprint(b"reef-session");
            let words = ["Reef name", "reef next", "reef draft", &key];
            let has = |n: usize| {
                let path = files.get(n).unwrap_or(&shortcut);
                kit::stored(path).contains(words[n])
            };
            assert!((0..4).all(has));
            let path = files.get(step).unwrap_or(&shortcut);
            kit::store(path, "changed elsewhere");
            assert!(p.take_chat(&data, 2, now()).is_err(), "step {step}");
            assert_eq!(kit::stored(path), "changed elsewhere");
            for n in (0..4).filter(|&n| n != step) {
                assert!(has(n), "step {step} lost {}", words[n]);
            }
            let chat = &p.work.chats[2];
            assert!(chat.note == "reef draft" && chat.follow_ups.len() == 1);
            assert_eq!(chat.label(), "Reef name");
        };
        (0..4).for_each(gone);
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
        let key = fingerprint(b"reef-session");
        let unsent = p.unsent(&data, n, &key, now()).unwrap();
        assert!(unsent.draft && unsent.queued == 1, "{unsent:?}");
        let before = everything(&data);
        let taken = p.take_chat(&data, n, now()).unwrap();
        let after = everything(&data);
        for word in ["Reef name", "reef draft", "reef next"] {
            assert!(!after.contains(word), "{word} is still on disk");
        }
        for word in ["Lagoon name", "lagoon draft", "lagoon next"] {
            assert!(after.contains(word), "{word} went as well");
        }
        assert!(p.queues_found);
        // This window never had them, so only the disk can give them back.
        p.put_back(&data, n, taken, now()).unwrap();
        let after = everything(&data);
        for word in ["Reef name", "reef draft", "reef next", &key] {
            assert!(before.contains(word) && after.contains(word), "{word}");
        }
        assert_eq!(p.unsent(&data, n, &key, now()).unwrap(), unsent);
    }

    // The file of names came after this window had looked for one.
    #[test]
    fn a_name_from_another_window_goes_and_comes_back() {
        let (root, data) = (fixture(), fixture());
        let mut p = Project::open(&root).unwrap();
        p.open_organization(&data, now()).unwrap();
        let n = p.restore(row("reef-session"), vec![]);
        drop(two(&root, &data));
        let taken = p.take_chat(&data, n, now()).unwrap();
        let after = everything(&data);
        assert!(!after.contains("Reef name") && after.contains("Lagoon name"));
        p.put_back(&data, n, taken, now()).unwrap();
        assert!(everything(&data).contains("Reef name"));
        // While that window has it open, the chat stays.
        let mut other = Project::open(&root).unwrap();
        other.open_organization(&data, now()).unwrap();
        assert!(p.take_chat(&data, n, now()).is_err() && !p.work.chats[n].deleted);
        drop(other);
    }

    #[test]
    fn the_places_to_return_to_lose_the_chat_and_keep_the_project() {
        let (root, data) = (fixture(), fixture());
        let p = two(&root, &data);
        recent::remember(&data, &p.root, Some("reef-session"), now()).unwrap();
        let key = fingerprint(b"reef-session");
        assert!(recent::leave_chat(&data, &key, now()).unwrap());
        let rows = recent::load(&data, now()).unwrap();
        assert!(rows.len() == 1 && rows[0].path == p.root && rows[0].chat.is_none());
        let kept = kit::stored(&data.join("desktop/recent/index/projects.json"));
        assert!(!kept.contains(&key), "{kept}");
        // Another chat's shortcut is left alone.
        recent::remember(&data, &p.root, Some("lagoon-session"), now()).unwrap();
        assert!(!recent::leave_chat(&data, &key, now()).unwrap());
        assert!(recent::load(&data, now()).unwrap()[0].chat.is_some());
    }
}
