//! The line about turns that go on because neither a stop nor an answer got
//! to them. Each one stays in it until something does, or the turn is over.
use super::*;

// `chats` also says which one is on screen, where a single turn needs no name.
fn line<'a>(chats: impl Iterator<Item = (&'a Chat, bool)>) -> Option<String> {
    let mut all = chats.filter_map(|(chat, shown)| Some((chat, shown, chat.agent.unheard()?)));
    let (first, shown, why) = all.next()?;
    let mut names = first.label();
    let mut several = false;
    for (chat, ..) in all {
        several = true;
        names.push_str(&format!("”, “{}", chat.label()));
    }
    Some(if several {
        format!(
            "Axio could not get through to these turns, so they may still be running: “{names}”. {}",
            agent::UNHEARD
        )
    } else if shown {
        why.into()
    } else {
        format!("{names}: {why}")
    })
}

impl Axio {
    fn unheard(&self) -> Option<String> {
        let open = self.projects.iter().enumerate().flat_map(|(i, p)| {
            let chats = p.work.chats.iter().enumerate();
            chats.map(move |(n, chat)| (chat, (i, n) == (self.index, p.selected)))
        });
        line(open.chain(self.returned.iter().map(|r| (&r.chat, false))))
    }

    /// Says which turns go on if the user has yet to read that of one. True if
    /// so.
    pub fn say_unheard(&mut self) -> bool {
        let mut news = false;
        for chat in self.chats_mut() {
            news |= chat.agent.unsaid();
        }
        if news && let Some(line) = self.unheard() {
            self.fail(line);
        }
        news
    }

    /// Brings that line up to date. True if it changed. One that the user has
    /// dismissed does not come back by itself.
    pub fn heard(&mut self) -> bool {
        if self.say_unheard() {
            return true;
        }
        let said = &self.notice.problem;
        if !said.as_deref().is_some_and(agent::unheard) {
            return false;
        }
        let line = self.unheard();
        let changed = line != *said;
        self.notice.problem = line;
        changed
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::agent::tests::{end_engines, left_behind};
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    fn until(chat: &mut Chat, what: &str, is: impl Fn(&Chat) -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !is(chat) {
            assert!(Instant::now() < end, "waited too long: {what}");
            chat.agent.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn each_turn_stays_in_the_line_until_something_got_to_it_or_it_ended() {
        let data = project::fixture();
        let events = [
            json!({"type":"turn.started","session":"bay","version":1}),
            json!({"type":"desktop.review","request":1,"call_id":"c1","tool":"shell","path":"","preview":"make"}),
        ];
        let set = |dir: &Path, mode| {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let mut chats = Vec::new();
        let mut turns = Vec::new();
        for title in ["Reef", "Shore", "Lagoon"] {
            let (dir, engine) = left_behind(&data, Some(agent::Mode::Review), None, &events);
            let mut chat = Chat::default();
            chat.agent.attach(&dir).unwrap();
            chat.custom_title = title.into();
            until(&mut chat, "the question", |it| it.agent.asks().is_some());
            set(&dir, 0o500);
            chats.push(chat);
            turns.push((dir, Some(engine)));
        }
        // The first one is on screen.
        let said = |chats: &[Chat]| line(chats.iter().enumerate().map(|(n, chat)| (chat, n == 0)));
        assert_eq!(said(&chats), None);
        let mut names = String::new();
        for (n, between) in ["", "”, “", "”, “"].into_iter().enumerate() {
            let agent = &mut chats[n].agent;
            let (id, request) = agent.asks().unwrap();
            // The last one could be told neither a no nor to stop.
            if n < 2 {
                agent.stop_target(id).unwrap_err();
            } else {
                assert!(!agent.decide(id, request, false));
            }
            assert!(agent.unsaid() && !agent.unsaid());
            let now = said(&chats).unwrap();
            assert!(agent::unheard(&now), "{now}");
            names.push_str(&format!("{between}{}", chats[n].custom_title));
            assert_eq!(now.contains(&format!(": “{names}”. ")), n > 0, "{now}");
            assert_eq!(now.starts_with("Axio could not pass on your stop"), n == 0);
        }

        // An answer gets through to the second one.
        set(&turns[1].0, 0o700);
        let (id, request) = chats[1].agent.asks().unwrap();
        assert!(chats[1].agent.decide(id, request, false));
        let now = said(&chats).unwrap();
        assert!(now.contains(": “Reef”, “Lagoon”. "), "{now}");
        // The first one ends by itself.
        end_engines(turns[0].1.take());
        until(&mut chats[0], "its end", |it| !it.agent.running());
        let now = said(&chats).unwrap();
        assert!(
            now.starts_with("Lagoon: Axio could pass on neither"),
            "{now}"
        );
        // The last one can be stopped.
        set(&turns[2].0, 0o700);
        let id = chats[2].agent.target().unwrap();
        assert!(chats[2].agent.stop_target(id).unwrap());
        assert_eq!(said(&chats), None);
        end_engines(turns.into_iter().filter_map(|(_, engine)| engine));
    }
}
