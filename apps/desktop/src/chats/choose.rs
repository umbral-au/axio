//! Which chat a project shows, and where a new, a saved or an earlier window's chat goes.
use crate::project::{Added, Chat, Project};

impl Project {
    pub fn chat(&self) -> &Chat {
        &self.work.chats[self.selected]
    }

    pub fn chat_mut(&mut self) -> &mut Chat {
        &mut self.work.chats[self.selected]
    }

    pub fn choose_chat(&mut self, index: usize) {
        self.collapsed = false;
        self.selected = index;
        self.chat_mut().archived = false;
        self.chat_mut().unread = false;
        self.work.expanded = false;
    }

    pub fn restore(&mut self, row: crate::saved::Saved, parts: Vec<crate::saved::Part>) -> usize {
        if let Some(i) = self
            .work
            .chats
            .iter()
            .position(|c| c.agent.session.as_ref() == Some(&row.id))
        {
            return i;
        }
        let mut chat = Chat {
            data: crate::chats::ChatData {
                title: row.title,
                transcript: Some(parts),
                saved_agent: row.agent.as_ref().map(|a| a.name.clone()),
                ..Default::default()
            },

            ..Default::default()
        };
        // Its transcript does not say which model it had.
        chat.agent.choice = self.chat().agent.choice.clone();
        chat.agent.choice.agent = row.agent;
        self.apply_organization(&mut chat, &row.key);
        self.attach_queue(&mut chat, &row.key, crate::drafts::now());
        self.left.retain(|left| left.key != row.key);
        chat.agent.session = Some(row.id);
        self.work.chats.push(chat);
        self.work.chats.len() - 1
    }

    /// Shows a turn that an earlier window started, in the chat it belongs to.
    pub fn place_turn(&mut self, mut turn: Chat) -> usize {
        let session = turn.agent.session.clone();
        let open =
            self.work.chats.iter_mut().position(|c| {
                session.is_some() && c.agent.session == session && !c.agent.running()
            });
        if let Some(i) = open {
            let chat = &mut self.work.chats[i];
            chat.unread |= turn.unread;
            chat.agent.adopt(turn.agent);
            return i;
        }
        if let Some(id) = session {
            let key = crate::drafts::fingerprint(id.as_bytes());
            self.apply_organization(&mut turn, &key);
            self.attach_queue(&mut turn, &key, crate::drafts::now());
            self.left.retain(|left| left.key != key);
            turn.archived = false;
        }
        turn.agent.choice = crate::choice::Choice {
            agent: turn.agent.choice.agent.take(),
            ..self.chat().agent.choice.clone()
        };
        turn.added = Added::default();
        self.work.chats.push(turn);
        self.work.chats.len() - 1
    }

    /// Selects a chat that is open already, with the draft kept for it.
    pub fn return_to(&mut self, chat: usize) {
        let from = self.selected;
        let own = self.returning.take().is_some_and(|(n, _)| n == from);
        let collapsed = self.collapsed;
        if own && from != chat && self.chat().has_draft() && !self.work.chats[chat].has_draft() {
            self.shift_draft(chat);
        } else {
            self.choose_chat(chat);
        }
        self.collapsed = collapsed;
    }

    /// Reserve a separate slot, for example for each draft during recovery.
    pub fn new_chat(&mut self) {
        self.put_chat(self.work.chats.len(), self.chat().agent.next(true));
    }

    /// New chat can reuse a slot unless a read or recording still belongs to it.
    pub fn start_chat(&mut self, agent: crate::agent::Agent, recording: Option<usize>) {
        let chats = &self.work.chats;
        let unused = chats.iter().enumerate().find(|&(n, chat)| {
            chat.untouched()
                && self.awaiting != Some(n)
                && self.returning.as_ref().is_none_or(|r| r.0 != n)
                && recording != Some(n)
        });
        self.put_chat(unused.map_or(chats.len(), |(n, _)| n), agent);
    }

    fn put_chat(&mut self, n: usize, agent: crate::agent::Agent) {
        let next = Chat {
            agent,
            ..Default::default()
        };
        if n == self.work.chats.len() {
            self.work.chats.push(next);
        } else {
            self.work.chats[n] = next;
        }
        self.choose_chat(n);
    }

    pub fn archive_chat(&mut self) {
        if self.chat().agent.running() || !self.chat().follow_ups.is_empty() {
            return;
        }
        self.chat_mut().archived = true;
        self.chat_mut().agent.forget_allowed();
        if let Some(&i) = self.matching("", false).first() {
            self.choose_chat(i);
        } else {
            self.new_chat();
        }
    }

    pub fn matching(&self, query: &str, archived: bool) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        let project_match = self.root.to_string_lossy().to_lowercase().contains(&query);
        let mut rows: Vec<_> = self
            .work
            .chats
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, chat)| {
                chat.archived == archived
                    && !chat.deleted
                    && (project_match
                        || chat.label().to_lowercase().contains(&query)
                        || chat.prompt_preview(&query).is_some()
                        || self.saved_hit(chat, &query))
            })
            .map(|(i, _)| i)
            .collect();
        rows.sort_by_key(|&i| !self.work.chats[i].pinned);
        rows
    }

    pub fn choose_for_chat(&mut self, choice: crate::choice::Choice) -> bool {
        let chat = self.chat_mut();
        if choice.agent.as_ref().map(|a| &a.id) == chat.agent.choice.agent.as_ref().map(|a| &a.id) {
            chat.agent.choice = choice;
            return false;
        }
        if !chat.keeps_agent() {
            chat.changed_agent();
            chat.agent.choice = choice;
            return false;
        }
        // The old queue stays with its agent, even when a draft moves.
        if !chat.follow_ups.is_empty() {
            chat.flow = crate::work::queue::Flow::Held;
        }
        let mut agent = chat.agent.next(false);
        agent.choice = choice;
        let _ = agent.chose_model(&chat.agent.choice);
        let from = self.selected;
        self.put_chat(self.work.chats.len(), agent);
        let to = std::mem::replace(&mut self.selected, from);
        self.shift_draft(to);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chats::chat::turn;
    use crate::project::fixture;

    #[test]
    fn a_turn_from_an_earlier_window_goes_to_its_chat_or_a_new_one() {
        let mut p = Project::default();
        p.chat_mut().note = "half a thought".into();
        p.work.chats.push(turn(Some("bay"), "first"));
        let mut later = turn(Some("bay"), "second");
        later.unread = true;
        assert_eq!(p.place_turn(later), 1);
        assert_eq!(p.work.chats[1].prompts(), ["first", "second"]);
        assert!(p.work.chats[1].unread);
        // Nothing connects a turn that named no chat to one that has none.
        assert_eq!(p.place_turn(turn(None, "third")), 2);
        assert_eq!(p.place_turn(turn(Some("reef"), "fourth")), 3);
        assert_eq!((p.selected, p.work.chats.len()), (0, 4));

        // The next launch goes back to that chat, and so does its draft.
        p.returning = Some((0, "key".into()));
        p.return_to(3);
        assert_eq!((p.selected, p.chat().note.as_str()), (3, "half a thought"));
        assert!(p.work.chats[0].note.is_empty() && p.returning.is_none());
        // A draft that belongs elsewhere stays there.
        p.return_to(1);
        assert_eq!(p.selected, 1);
        assert_eq!(p.work.chats[3].note, "half a thought");
    }

    #[test]
    fn new_chat_skips_drafts_pictures_queues_names_turns_recordings_and_pending_reads() {
        let mut p = Project::default();
        p.work.chats.resize_with(10, Default::default);
        p.awaiting = Some(0);
        p.returning = Some((1, "bay".into()));
        let chats = &mut p.work.chats;
        chats[2].note = " ".into();
        chats[3].pictures.reserve(1).unwrap();
        chats[4]
            .follow_ups
            .push_back(crate::chats::FollowUp::new("later", 1));
        chats[5].custom_title = "Keep".into();
        chats[6].agent.history.push(Default::default());
        chats[7].pinned = true;
        chats[8].agent.session = Some("tidal".into());
        for _ in 0..2 {
            p.start_chat(Default::default(), Some(9));
            assert_eq!((p.selected, p.work.chats.len()), (10, 11));
            assert!(p.chat().untouched());
        }
    }

    #[test]
    fn new_chat_preserves_a_saved_agent() {
        let mut p = Project::default();
        p.chat_mut().saved_agent = Some("Harbour".into());
        p.start_chat(Default::default(), None);
        assert_eq!(p.work.chats[0].saved_agent.as_deref(), Some("Harbour"));
        assert_eq!(p.selected, 1);
    }

    #[test]
    fn new_chat_keeps_web_search_in_the_chat_that_chose_it() {
        let mut p = Project::default();
        p.chat_mut().agent.set_web_search(true);
        p.start_chat(p.chat().agent.next(true), None);
        assert!(p.work.chats[0].agent.web_search());
        assert!(!p.chat().agent.web_search());
        assert_eq!(p.selected, 1);
        p.work.chats[0].agent.set_web_search(false);
        assert!(!p.work.chats[0].untouched());
    }

    #[test]
    fn new_chat_preserves_a_model_or_level_chosen_in_another_chat() {
        for model in [true, false] {
            let mut p = Project::default();
            let agent = &mut p.chat_mut().agent;
            let before = agent.choice.clone();
            if model {
                agent.choice.model = Some("openai:tide".into());
            } else {
                agent.choice.reasoning = Some("low");
            }
            assert!(!agent.chose_model(&before));
            let choice = agent.choice.clone();
            p.work.chats.push(Chat::default());
            p.choose_chat(1);
            p.chat_mut().note = "lamp".into();
            p.start_chat(p.chat().agent.next(true), None);
            assert_eq!(p.work.chats[0].agent.choice, choice);
            p.choose_chat(0);
            for _ in 0..2 {
                p.start_chat(p.chat().agent.next(true), None);
                assert_eq!(p.selected, 2);
                assert_eq!(p.chat().agent.choice, choice);
            }
            // Picking the value it inherited is still an explicit choice.
            assert!(!p.chat_mut().agent.chose_model(&choice));
            p.start_chat(p.chat().agent.next(true), None);
            assert_eq!(p.selected, 3);
        }
    }

    #[test]
    fn new_chat_preserves_both_the_previous_draft_and_loaded_file() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.edit("unsaved".into());
        p.chat_mut().note = "unfinished".into();
        p.new_chat();
        assert_eq!(p.chat().note, "");
        assert_eq!(p.current().unwrap().text, "unsaved");
        assert!(p.dirty());
        p.chat_mut().note = "second".into();
        p.choose_chat(0);
        assert_eq!(p.chat().note, "unfinished");
        p.choose_chat(1);
        assert_eq!(p.chat().note, "second");
    }

    #[test]
    fn sidebar_search_and_archive_do_not_delete_drafts() {
        let mut p = Project::default();
        p.chat_mut().note = "initial".into();
        p.new_chat();
        p.chat_mut().title = "Review time zones".into();
        p.chat_mut().pinned = true;
        assert_eq!(p.matching("", false), [1, 0]);
        assert_eq!(p.matching("TIME", false), [1]);
        p.archive_chat();
        assert_ne!(p.selected, 1);
        assert!(p.matching("time", false).is_empty());
        assert_eq!(p.matching("time", true), [1]);
        p.choose_chat(1);
        assert!(!p.chat().archived);
        assert!(p.dirty());
    }

    #[test]
    fn reopening_a_saved_chat_leaves_a_draft_in_its_original_chat() {
        let mut p = Project::default();
        p.chat_mut().note = "not sent".into();
        let row = crate::saved::Saved {
            id: "local-01".into(),
            key: crate::drafts::fingerprint(b"local-01"),
            title: "Night shift".into(),
            state: "ready",
            turns: 2,
            modified: String::new(),
            agent: None,
        };
        let i = p.restore(
            row.clone(),
            vec![crate::saved::Part::Reply("first export".into())],
        );
        assert_eq!(p.selected, 0);
        assert_eq!(p.chat().note, "not sent");
        p.choose_chat(i);
        assert_eq!(p.chat().agent.session.as_deref(), Some("local-01"));
        assert_eq!(
            p.chat().transcript.as_ref().unwrap(),
            &[crate::saved::Part::Reply("first export".into())]
        );
        assert_eq!(p.chat().label(), "Night shift");
        p.chat_mut().note = "follow-up".into();
        assert_eq!(
            p.restore(row, vec![crate::saved::Part::Reply("second export".into())]),
            i
        );
        assert_eq!(p.chat().note, "follow-up");
        assert_eq!(p.work.chats.len(), 2);
    }

    #[test]
    fn every_new_chat_of_a_project_starts_with_the_model_chosen_there() {
        let chosen = crate::choice::Choice {
            model: Some("openai:gpt-tide".into()),
            reasoning: Some("low"),
            ..Default::default()
        };
        let mut p = Project::default();
        p.chat_mut().agent.choice = chosen.clone();
        p.new_chat();
        let row = |id: &str| crate::saved::Saved {
            id: id.into(),
            key: crate::drafts::fingerprint(id.as_bytes()),
            title: String::new(),
            turns: 1,
            state: "ready",
            modified: String::new(),
            agent: None,
        };
        p.restore(row("saved"), Vec::new());
        p.place_turn(Chat::default());
        assert_eq!(p.work.chats.len(), 4);
        for chat in &p.work.chats {
            assert_eq!(chat.agent.choice, chosen);
        }
    }

    #[test]
    fn another_agent_gets_a_new_chat_that_takes_the_draft_along() {
        use crate::{agents::Other, choice::Choice};
        let reef = Other {
            id: "reef".into(),
            name: "Reef".into(),
        };
        let other = Choice {
            agent: Some(reef.clone()),
            ..Default::default()
        };
        let mut p = Project::default();
        // What one agent may do says nothing about another.
        let may = |p: &mut Project| {
            let agent = &mut p.chat_mut().agent;
            let _ = agent.agree(crate::agent::Mode::Alone);
            agent.consent = Some("somebody".into());
        };
        let asks =
            |p: &Project| p.chat().agent.access.is_none() && p.chat().agent.consent.is_none();
        p.chat_mut().note = "draft".into();
        may(&mut p);
        assert!(!p.choose_for_chat(other.clone()), "nothing was said yet");
        assert_eq!((p.selected, p.work.chats.len()), (0, 1));
        assert!(asks(&p), "an empty chat kept the rights of the other agent");
        may(&mut p);

        p.chat_mut().agent.session = Some("s-1".into());
        let model = Choice {
            model: Some("cove:shell".into()),
            ..other.clone()
        };
        assert!(!p.choose_for_chat(model), "the agent stays the same");
        assert!(
            !asks(&p),
            "another model ended the rights of the same agent"
        );
        p.new_chat();
        assert!(
            p.chat().agent.consent.is_none(),
            "a new chat must ask again"
        );
        p.work.chats.pop();
        p.selected = 0;
        assert!(p.choose_for_chat(Choice::default()));
        assert!(p.chat().agent.configured, "the explicit choice was lost");
        assert!(asks(&p), "a new chat took the rights of the other agent");
        assert_eq!((p.selected, p.work.chats.len()), (1, 2));
        assert_eq!(p.chat().note, "draft");
        assert!(p.chat().agent.session.is_none() && p.chat().agent.choice.agent.is_none());
        let old = &p.work.chats[0];
        assert!(old.note.is_empty() && old.agent.choice.agent == Some(reef));
    }
}
