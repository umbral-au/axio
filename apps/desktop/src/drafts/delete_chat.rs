//! Asks before a chat goes for good, and brings it back into the window if its session stays.
use super::forget::Taken;
use super::*;
use crate::saved::delete::{self, Outcome};
use crate::{Axio, Context, Window, decision, work};

const BUSY: &str = "Axio could not clear what it keeps about this chat, such as its name or draft. Close other Axio windows, then try again. Nothing was deleted.";

impl Project {
    pub(super) fn deletion_problem(&self) -> &'static str {
        if self.queue_undo.is_some() {
            "The chat was kept, but some follow-ups may be in this window only. Check the free disk space and recover follow-ups before closing."
        } else {
            BUSY
        }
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
                    app.fail(p.deletion_problem());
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
                app.project_mut().history.loading = true;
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
                        } else if p.queue_undo.is_some() {
                            let problem = p.deletion_problem();
                            app.fail(problem);
                        } else {
                            app.fail(format!("{why} Axio could not save its name, draft or follow-ups again, so copy important text."));
                        }
                        app.reload_recent(&data);
                    }
                }
                app.projects[i].history.deletion_finished();
                app.list_chats(i, cx);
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
            self.fail(self.project().deletion_problem());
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
