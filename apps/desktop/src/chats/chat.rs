//! One chat: its draft, the messages that wait, and what it shows of its conversation.
use crate::pictures::{Message, Tray};
use std::sync::Arc;

#[derive(Default)]
pub struct Chat {
    // This chat's alone, and never another's, whatever becomes of its place.
    pub own: Arc<()>,
    pub reading: Option<crate::transcript::Reading>,
    #[cfg(feature = "voice-local")]
    pub dialogue: crate::conversation::Dialogue,
    pub agent: crate::agent::Agent,
    // Kept in this window only, not in the draft's recovery copy.
    pub pictures: Tray,
    pub queue_version: Arc<()>,
    /// The turn whose undelivered message is already in this draft.
    pub returned_turn: Option<u64>,
    pub flow: crate::work::queue::Flow,
    pub data: ChatData,
}

/// What a chat is without its agent and its pictures: plain text, marks and
/// places. Nothing in it holds a process, a lock or a file.
#[derive(Default)]
pub struct ChatData {
    pub added: Added,
    pub cursor: usize,
    pub note: String,
    pub follow_ups: std::collections::VecDeque<FollowUp>,
    // The draft's former place in the queue, until it is sent or emptied.
    pub recalled: Option<usize>,
    pub title: String,
    pub unread: bool,
    pub custom_title: String,
    pub remember_pending: bool,
    pub pinned: bool,
    pub archived: bool,
    // The empty place of a chat that was deleted. Other chats keep theirs, as
    // commands and work under way name a chat by its place.
    pub deleted: bool,
    pub transcript: Option<Vec<crate::saved::Part>>,
    // The turn that each part of it is from, as `saved::Transcript` has it.
    pub saved_turns: Vec<Option<String>>,
    pub earlier_parts: usize,
    pub earlier: Earlier,
    pub saved_cursor: Option<crate::saved::Cursor>,
    pub saved_recall: Vec<String>,
    // The other agent that a chat opened from the saved ones belongs to.
    pub saved_agent: Option<String>,
}

impl std::ops::Deref for Chat {
    type Target = ChatData;
    fn deref(&self) -> &ChatData {
        &self.data
    }
}

impl std::ops::DerefMut for Chat {
    fn deref_mut(&mut self) -> &mut ChatData {
        &mut self.data
    }
}

/// Orders chats across folders, including new chats that reuse an older slot.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Added(u64);

impl Default for Added {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

/// The messages from before a turn that an earlier window started. Its chat
/// cannot be read while the turn is at work.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Earlier {
    #[default]
    Shown,
    Waits,
    Reading,
    Failed,
}

pub const MAX_FOLLOW_UPS: usize = 8;

// Queued text never changes in place. Loading and queueing it again makes a
// new item, so its age counts from the last time the user queued it.
#[derive(Clone, PartialEq)]
pub struct FollowUp {
    pub text: Arc<str>,
    pub queued: u64,
    // Missing on older copies, which were all written for Axio.
    pub agent: Option<String>,
    // Likely to hold a secret. It stays in this window.
    pub private: bool,
}

impl FollowUp {
    pub fn new(text: &str, queued: u64) -> Self {
        Self {
            text: text.into(),
            queued,
            agent: None,
            private: crate::drafts::sensitive("", text),
        }
    }
}

// A queued command names one snapshot of one chat, even when several
// messages have the same text or a chat is removed and its row is reused.
#[derive(Clone)]
pub struct Queued {
    version: Arc<()>,
    pub index: usize,
}

const RECENT_PARTS: usize = 200;

impl Chat {
    pub fn draft_idle(&self) -> bool {
        !self.archived
            && !self.deleted
            && !self.agent.running()
            && self.agent.pending_prompt().is_none()
            && self.agent.asks().is_none()
    }

    /// What of the draft another chat would get, in words.
    pub fn draft_words(&self) -> &'static str {
        match (self.note.is_empty(), self.pictures.len()) {
            (true, 0) => "",
            (false, 0) => "your draft",
            (true, 1) => "your picture",
            (true, _) => "your pictures",
            (false, 1) => "your draft and its picture",
            (false, _) => "your draft and its pictures",
        }
    }

    /// Whether the agent here is fixed, because it has got a message.
    pub fn keeps_agent(&self) -> bool {
        self.agent.session.is_some() || self.transcript.is_some() || !self.agent.history.is_empty()
    }

    pub fn has_draft(&self) -> bool {
        !self.note.is_empty() || !self.pictures.is_empty()
    }

    /// The draft as one send would carry it, or why it cannot go yet.
    pub fn message(&self) -> Result<Message, &'static str> {
        if self.pictures.reading() {
            return Err("A picture is still being added. Send again in a moment.");
        }
        if self.note.trim().is_empty() && !self.pictures.is_empty() {
            return Err("Write a few words to go with the picture first.");
        }
        crate::prompt::sendable(&self.note)?;
        Ok(Message {
            text: self.note.clone(),
            pictures: self.pictures.ready(),
        })
    }

    /// Whether the draft is still the one that `message` was made from.
    pub fn still_says(&self, message: &Message) -> bool {
        self.message().is_ok_and(|now| now == *message)
    }

    /// Takes the draft out of this chat, for another chat to hold.
    pub fn release_draft(&mut self) -> (String, usize, Tray) {
        if !self.has_messages()
            && self.agent.session.is_none()
            && self.title.starts_with("Recovered · ")
        {
            self.title.clear();
        }
        self.drop_draft();
        (
            std::mem::take(&mut self.note),
            std::mem::take(&mut self.cursor),
            std::mem::take(&mut self.pictures),
        )
    }
    // A saved snapshot cannot replace a turn seen only in this window, or
    // establish which of the live turns made it to disk.
    pub fn can_refresh(&self) -> bool {
        self.saved_cursor.is_some()
            && self.agent.session.is_some()
            && self.agent.history.is_empty()
            && !self.agent.running()
    }

    /// Returns an unsent message once, without replacing a later draft.
    pub fn take_back(&mut self) -> Option<bool> {
        if !std::mem::take(&mut self.agent.undelivered) {
            return None;
        }
        if self.has_draft() || self.archived || self.deleted {
            return Some(false);
        }
        let answer = self.agent.history.last()?;
        let (text, pictures) = (answer.prompt.clone(), answer.pictures.clone());
        self.returned_turn = Some(self.agent.latest_id);
        self.note = text;
        self.cursor = self.note.encode_utf16().count();
        self.pictures.put(pictures);
        self.recalled = (!self.follow_ups.is_empty()).then_some(0);
        Some(true)
    }

    pub fn retry_target(&self, run: u64) -> Option<&crate::agent::Answer> {
        self.agent.history.last().filter(|a| {
            run != 0 && self.agent.latest_id == run && !self.agent.running() && !a.complete()
        })
    }

    pub fn queue_for_retry(&mut self, run: u64) -> Result<(), &'static str> {
        let answer = self
            .retry_target(run)
            .ok_or("This turn is no longer available to retry.")?;
        if self.returned_turn == Some(run) && self.note == answer.prompt {
            return Err("This message is in the message box already.");
        }
        let (prompt, pictures) = (answer.prompt.clone(), answer.pictures.clone());
        self.queue()?;
        self.cursor = prompt.encode_utf16().count();
        self.note = prompt;
        self.pictures.put(pictures);
        Ok(())
    }

    pub fn can_queue(&self) -> Result<(), &'static str> {
        if self.note.trim().is_empty() {
            return Err("Write a follow-up first.");
        }
        if !self.pictures.is_empty() {
            return Err(
                "A message with a picture can’t wait in the queue. Send it when this turn is done, or remove the picture.",
            );
        }
        if self.note.len() > 64 * 1024 || self.follow_ups.len() >= MAX_FOLLOW_UPS {
            return Err("Keep up to eight follow-ups per chat, each at most 64 KiB.");
        }
        Ok(())
    }

    pub fn queue(&mut self) -> Result<(), &'static str> {
        self.can_queue()?;
        let note = std::mem::take(&mut self.note);
        let end = self.follow_ups.len();
        // An edited message keeps its turn.
        self.returned_turn = None;
        let at = self.recalled.take();
        if end == 0 && at.is_none() {
            self.flow = Default::default();
        }
        let mut item = FollowUp::new(&note, crate::drafts::now());
        item.agent = self.agent.choice.agent.as_ref().map(|a| a.id.clone());
        self.follow_ups
            .insert(at.map_or(end, |at| at.min(end)), item);
        self.queue_version = Arc::default();
        self.cursor = 0;
        Ok(())
    }
    pub fn queued(&self, index: usize) -> Queued {
        Queued {
            version: self.queue_version.clone(),
            index,
        }
    }
    pub fn contains_queued(&self, item: &Queued) -> bool {
        Arc::ptr_eq(&self.queue_version, &item.version) && item.index < self.follow_ups.len()
    }
    pub fn make_next(&mut self, item: &Queued) -> bool {
        if !self.contains_queued(item) || item.index == 0 {
            return false;
        }
        self.follow_ups.make_contiguous()[..=item.index].rotate_right(1);
        self.queue_version = Arc::default();
        true
    }
    pub fn recall_next(&mut self) -> Result<FollowUp, &'static str> {
        self.load_queued(&self.queued(0))
    }
    pub fn load_queued(&mut self, item: &Queued) -> Result<FollowUp, &'static str> {
        if !self.contains_queued(item) {
            return Err("Open the current follow-up queue.");
        }
        if self.has_draft() {
            return Err("Finish or queue the current draft first.");
        }
        let loaded = self
            .follow_ups
            .remove(item.index)
            .ok_or("No follow-ups in this chat.")?;
        self.note = loaded.text.to_string();
        self.recalled = Some(item.index);
        self.queue_version = Arc::default();
        self.cursor = self.note.encode_utf16().count();
        Ok(loaded)
    }
    pub fn saved_code_link(&self, part: usize, block: usize) -> String {
        let mut link = format!("axio:saved-code/{part}/{block}");
        if let Some(c) = &self.saved_cursor {
            link.push_str(&format!("/{}/{}", c.page, c.snapshot));
        }
        link
    }

    /// Who the saved messages are from. A chat stays with one agent.
    pub fn answers(&self) -> &str {
        let known = self.saved_agent.as_deref();
        known.unwrap_or_else(|| self.agent.history.last().map_or("Axio", |turn| turn.who()))
    }

    /// The place of the first saved message that shows, or 0 if all do.
    pub fn saved_start(&self) -> usize {
        let shown: Vec<_> = self.saved_parts().map(|(at, _)| at).collect();
        match shown
            .len()
            .saturating_sub(RECENT_PARTS + self.earlier_parts)
        {
            0 => 0,
            hidden => shown[hidden],
        }
    }

    pub fn earlier(&mut self, before: usize) -> bool {
        if before == 0 || before != self.saved_start() {
            return false;
        }
        self.earlier_parts += before.min(RECENT_PARTS);
        true
    }

    pub fn reveal_prompt(&mut self, query: &str) {
        let start = self.saved_start();
        if let Some(parts) = &self.transcript
            && let Some(at) = parts[..start].iter().position(|part|
                matches!(part, crate::saved::Part::Question(text) if text.to_lowercase().contains(query))
            )
        {
            self.reveal_part(at);
        }
    }

    fn reveal_part(&mut self, at: usize) {
        let start = self.saved_start();
        let hidden = start.saturating_sub(at);
        self.earlier_parts += (hidden.div_ceil(RECENT_PARTS) * RECENT_PARTS).min(start);
    }

    /// Shows the message at `hit`, which the exporter found on the saved page,
    /// and returns the number Find gives it. Without one, looks for `query` in
    /// the live turns, which follow the saved ones.
    pub fn reveal_message(
        &mut self,
        query: &str,
        hit: Option<crate::saved::Hit>,
    ) -> Result<usize, &'static str> {
        if let Some(hit) = hit {
            self.reveal_part(hit.part);
        }
        let start = self.saved_start();
        let below = self.below();
        // One that the page leaves out is found in its turn below.
        if let Some(hit) = hit.filter(|hit| !self.stands_below(hit.part, &below)) {
            let parts = self.transcript.as_deref().unwrap_or_default();
            let number = hit.ordinal(parts, start, query)?;
            let left_out = (start..hit.part).filter(|at| self.stands_below(*at, &below));
            let hidden: usize = left_out.map(|at| parts[at].hits(query)).sum();
            return Ok(number - hidden);
        }
        let shown = self.saved_parts().filter(|(at, _)| *at >= start);
        let prior: usize = shown.map(|(_, part)| part.hits(query)).sum();
        self.live_match(query).map(|position| prior + position)
    }

    // Search excludes tool output and local dialogue, but Find numbers
    // visible matches in both, in the order the conversation shows them.
    fn live_match(&self, query: &str) -> Result<usize, &'static str> {
        let mut before = 0;
        let mut hidden = false;
        let count = |text: &str| crate::find::message_count(text, query);
        let lower = query.to_lowercase();
        #[cfg(feature = "voice-local")]
        let local_hits = |index| {
            self.dialogue
                .turns
                .iter()
                .filter(|t| t.after == index)
                .map(|turn| count(&crate::markdown::clean(&turn.question)) + count(&turn.answer))
                .sum::<usize>()
        };
        #[cfg(not(feature = "voice-local"))]
        let local_hits = |_: usize| 0usize;
        for (index, answer) in self.agent.history.iter().enumerate() {
            before += local_hits(index);
            let questions = count(&answer.prompt);
            if questions > 0 && answer.prompt.to_lowercase().contains(&lower) {
                return Ok(before + 1);
            }
            before += questions;
            for piece in answer.pieces() {
                match piece {
                    crate::agent::Piece::Text(text) => {
                        let replies: usize = crate::markdown::parse(text)
                            .iter()
                            .map(|b| count(&b.text()))
                            .sum();
                        if text.to_lowercase().contains(&lower) {
                            if replies > 0 {
                                return Ok(before + 1);
                            }
                            hidden = true;
                        }
                        before += replies;
                    }
                    crate::agent::Piece::Steps(steps) => {
                        before += answer.tools[steps]
                            .iter()
                            .map(|step| {
                                let runs = crate::transcript::output(0, step);
                                count(&runs.iter().map(|r| &*r.text).collect::<String>())
                            })
                            .sum::<usize>();
                    }
                    crate::agent::Piece::Word(word) => {
                        let text = crate::markdown::clean(&word.text);
                        let words = count(&text);
                        // An answer to a question is no message of the saved chat.
                        let sent = word.answers.is_none();
                        if sent && words > 0 && text.to_lowercase().contains(&lower) {
                            return Ok(before + 1);
                        }
                        before += words;
                    }
                    crate::agent::Piece::Unlisted(_) | crate::agent::Piece::Note(_) => {}
                }
            }
            if hidden {
                return Err(
                    "The match is in a link or formatting that the conversation does not show.",
                );
            }
            if !answer.cause.is_empty() && answer.details {
                before += count(&answer.diagnostic);
            }
        }
        Err("No matching message is visible here. Try a shorter phrase or reopen the saved chat.")
    }

    // Follow the transcript order, including spoken and restored questions.
    // Drafts and answers never enter recall.
    pub fn prompts(&self) -> Vec<&str> {
        self.questions(false)
    }

    pub fn recall(&self) -> Vec<&str> {
        self.questions(true)
    }

    fn questions(&self, recall: bool) -> Vec<&str> {
        use crate::saved::Part;
        let mut questions = Vec::new();
        if recall && self.saved_cursor.is_some() {
            questions.extend(self.saved_recall.iter().map(String::as_str));
        } else {
            for (_, part) in self.saved_parts() {
                match part {
                    Part::Question(text) => questions.push(text.as_str()),
                    Part::Fragment {
                        question: true,
                        text,
                        ..
                    } if !recall => questions.push(text.as_str()),
                    _ => {}
                }
            }
        }
        for i in 0..=self.agent.history.len() {
            #[cfg(feature = "voice-local")]
            questions.extend(
                self.dialogue
                    .turns
                    .iter()
                    .filter(|t| t.after == i)
                    .map(|t| t.question.as_str()),
            );
            if let Some(answer) = self.agent.history.get(i) {
                questions.push(answer.prompt.as_str());
            }
        }
        questions.retain(|s| !s.trim().is_empty());
        questions.dedup();
        questions
    }

    // Match the question only. A reply may quote private file contents.
    pub fn prompt_preview(&self, query: &str) -> Option<String> {
        if query.is_empty() {
            return None;
        }
        self.prompts().into_iter().find_map(|prompt| {
            let lower = prompt.to_lowercase();
            let pos = lower.find(query)?;
            // Case folding can expand a Unicode scalar. Count the original
            // characters instead of slicing the original at a folded offset.
            let mut length = 0;
            let before = prompt
                .chars()
                .take_while(|c| {
                    length += c.to_lowercase().map(char::len_utf8).sum::<usize>();
                    length <= pos
                })
                .count();
            let mut start = before.saturating_sub(8);
            if start > 0 {
                // Keep the end of a long identifier if there is no word break.
                if let Some(space) = prompt
                    .chars()
                    .skip(start)
                    .take(before - start)
                    .position(char::is_whitespace)
                {
                    start += space + 1;
                }
            }
            let snippet: String = prompt
                .chars()
                .skip(start)
                .take(60)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            Some(if start > 0 {
                format!("…{snippet}")
            } else {
                snippet
            })
        })
    }

    /// Nothing was asked, written or arranged here yet.
    pub fn untouched(&self) -> bool {
        self.draft_idle()
            && !self.has_draft()
            && !self.has_messages()
            && !self.agent.configured
            && self.saved_agent.is_none()
            && self.agent.session.is_none()
            && self.follow_ups.is_empty()
            && self.title.is_empty()
            && self.custom_title.is_empty()
            && !self.pinned
    }

    pub fn has_messages(&self) -> bool {
        #[cfg(feature = "voice-local")]
        if !self.dialogue.turns.is_empty() {
            return true;
        }
        !self.agent.history.is_empty() || self.transcript.is_some()
    }
    pub fn label(&self) -> String {
        if !self.custom_title.is_empty() {
            return self.custom_title.clone();
        }
        if !self.title.is_empty() {
            return self.title.clone();
        }
        let prompt = self.agent.history.first().map_or(&self.note, |a| &a.prompt);
        #[cfg(feature = "voice-local")]
        let prompt = self
            .dialogue
            .turns
            .first()
            .filter(|t| t.after == 0)
            .map_or(prompt, |t| &t.question);
        let first = prompt
            .lines()
            .map(str::trim)
            .find(|s| !s.is_empty())
            .unwrap_or("New chat");
        first.chars().filter(|c| !c.is_control()).take(80).collect()
    }
}

/// A chat with one turn in it.
#[cfg(test)]
pub(super) fn turn(session: Option<&str>, prompt: &str) -> Chat {
    let mut chat = Chat::default();
    chat.agent.session = session.map(str::to_owned);
    let mut answer = crate::agent::Answer::default();
    answer.prompt = prompt.into();
    chat.agent.history.push(answer);
    chat
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Project, fixture};

    #[test]
    fn recall_and_search_only_use_questions_in_this_chat() {
        use crate::saved::Part::{Question, Reply};
        let mut p = Project::default();
        p.chat_mut().title = "Original".into();
        p.chat_mut().transcript = Some(vec![
            Question("Earlier ☃".into()),
            Reply("secret answer".into()),
            Question("Earlier ☃".into()),
            Question("  ".into()),
        ]);
        let mut answer = crate::agent::Answer::default();
        answer.prompt = "Later Δ".into();
        p.chat_mut().agent.history.push(answer);
        #[cfg(feature = "voice-local")]
        p.chat_mut().dialogue.begin(2, "Local", 0);
        assert_eq!(
            p.chat().prompts(),
            if cfg!(feature = "voice-local") {
                vec!["Earlier ☃", "Local", "Later Δ"]
            } else {
                vec!["Earlier ☃", "Later Δ"]
            }
        );
        p.new_chat();
        assert!(p.chat().prompts().is_empty());
        assert_eq!(p.matching("earlier ☃", false), vec![0]);
        assert_eq!(p.matching("later δ", false), vec![0]);
        assert!(p.matching("secret answer", false).is_empty());
    }

    #[test]
    fn chat_search_shows_the_matching_prompt_in_context_without_answers() {
        let chat = Chat {
            data: ChatData {
                transcript: Some(vec![
                    crate::saved::Part::Question("An early note".into()),
                    crate::saved::Part::Reply("Only in a reply".into()),
                    crate::saved::Part::Question(
                        "A long introduction 🌊 into the details\nFind TOPAZ island".into(),
                    ),
                ]),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(chat.prompt_preview("").is_none());
        assert!(chat.prompt_preview("only in a reply").is_none());
        let snippet = chat.prompt_preview("topaz").unwrap();
        assert!(snippet.contains("TOPAZ island"));
        assert!(!snippet.contains('\n'));
        assert!(snippet.starts_with('…'));
        assert_eq!(snippet, "…Find TOPAZ island");
    }

    #[test]
    fn live_message_search_skips_matching_tool_output_and_hidden_destinations() {
        let mut chat = Chat::default();
        let mut answer = crate::agent::Answer::default();
        answer.prompt = "When?".into();
        answer.tools.push(crate::agent::Step {
            output: "tide tide".into(),
            ..Default::default()
        });
        answer.text = "Low **tide** at noon. [here](https://example.invalid/squall)".into();
        chat.agent.history.push(answer);
        let mut later = crate::agent::Answer::default();
        later.prompt = "A squall?".into();
        chat.agent.history.push(later);
        assert_eq!(chat.reveal_message("tide", None), Ok(3));
        assert!(
            chat.reveal_message("squall", None)
                .unwrap_err()
                .contains("link")
        );
    }

    #[test]
    fn live_search_counts_matches_in_the_order_the_conversation_shows_them() {
        let step = |id, result, output: &str| crate::agent::Step {
            id,
            result,
            output: output.into(),
            ..Default::default()
        };
        let mut answer = crate::agent::Answer::default();
        answer.prompt = "When?".into();
        answer.tools = vec![
            // Find does not see output that is folded away.
            step(1, "Done", "tide tide"),
            step(2, "Failed", "tide"),
        ];
        answer.text = "Low tide.".into();
        let mut chat = Chat::default();
        chat.agent.history.push(answer);
        assert_eq!(chat.reveal_message("tide", None), Ok(2));
        assert!(chat.agent.history[0].toggle(1));
        assert_eq!(chat.reveal_message("tide", None), Ok(4));

        // Find sees only the two ends of a long output until all of it shows.
        let long = ["one", "tide", "two"].join("\n");
        let step = &mut chat.agent.history[0].tools[1];
        (step.gap, step.output) = (Some(4..9), long);
        assert_eq!(chat.reveal_message("tide", None), Ok(3));
        assert!(chat.agent.history[0].widen(2));
        assert_eq!(chat.reveal_message("tide", None), Ok(4));
    }

    #[test]
    fn a_reply_match_opens_at_its_own_message_not_a_later_one() {
        use crate::saved::{
            Hit,
            Part::{Question, Reply},
        };
        let hit = |part, start, text: &str| {
            Some(Hit {
                part,
                start,
                end: start + text.len(),
                continues: false,
            })
        };
        let reply = "- `rg tide` · done\n\nLow **tide** is [near](https://example.invalid/tide).";
        let at = |nth| reply.match_indices("tide").nth(nth).unwrap().0;
        let mut chat = Chat {
            data: ChatData {
                transcript: Some(vec![
                    Question("Where is the reef?".into()),
                    Reply(reply.into()),
                    Question("When is low tide?".into()),
                ]),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(chat.reveal_message("reef", hit(0, 13, "reef")), Ok(1));
        // The call before the reply is the first match Find shows.
        assert_eq!(chat.reveal_message("tide", hit(1, at(1), "tide")), Ok(2));
        // Formatting splits the phrase in the reply's source but not on screen.
        assert_eq!(
            chat.reveal_message("LOW tide", hit(2, 8, "low tide")),
            Ok(2)
        );
        // A hidden address can't be selected, so a visible match can't replace it.
        let hidden = chat.reveal_message("tide", hit(1, at(2), "tide"));
        assert!(hidden.unwrap_err().contains("link"));
        let split = hit(1, at(1), "tide").map(|hit| Hit {
            continues: true,
            ..hit
        });
        let split = chat.reveal_message("tides", split);
        assert!(split.unwrap_err().contains("next page"));
        assert!(chat.reveal_message("tide", hit(9, 0, "tide")).is_err());
        // Without a position, nothing on the saved page is guessed at.
        for query in ["squall", "tide"] {
            let missing = chat.reveal_message(query, None);
            assert!(missing.unwrap_err().starts_with("No matching"), "{query}");
        }

        let mut answer = crate::agent::Answer::default();
        answer.prompt = "And the squall?".into();
        answer.text = "Beyond the reef".into();
        chat.agent.history.push(answer);
        assert_eq!(chat.reveal_message("squall", None), Ok(1));
        assert_eq!(chat.reveal_message("beyond the reef", None), Ok(1));

        let mut parts: Vec<_> = (0..410).map(|i| Reply(format!("Wave {i}."))).collect();
        parts[3] = Reply("A calm wave.".into());
        parts[5] = Reply("Another calm wave.".into());
        chat.transcript = Some(parts);
        assert_eq!(chat.saved_start(), 210);
        assert_eq!(chat.reveal_message("calm", hit(5, 8, "calm")), Ok(2));
        assert_eq!(chat.saved_start(), 0);
    }

    #[test]
    fn older_saved_prompts_can_be_revealed_without_turning_replies_into_prompts() {
        use crate::saved::Part::*;
        let mut chat = Chat {
            data: ChatData {
                transcript: Some(
                    (0..205)
                        .flat_map(|i| {
                            [
                                Question(format!("Question {i} ☃")),
                                Reply(format!("Reply {i}")),
                            ]
                        })
                        .collect(),
                ),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(chat.saved_start(), 210);
        assert!(chat.prompt_preview("question 3 ☃").is_some());
        assert!(chat.prompt_preview("reply 3").is_none());
        assert!(!chat.earlier(1));
        assert!(chat.earlier(210));
        assert_eq!(chat.saved_start(), 10);
        assert!(!chat.earlier(210));
        chat.reveal_prompt("question 3 ☃");
        assert_eq!(chat.saved_start(), 0);
        assert!(!chat.earlier(0));
        assert_eq!(chat.prompts().last().copied(), Some("Question 204 ☃"));
    }

    #[test]
    fn queue_actions_cannot_cross_chats_replace_drafts_or_replay_after_reordering() {
        let mut a = Chat::default();
        let mut b = Chat::default();
        for chat in [&mut a, &mut b] {
            for note in ["first", "🪸 second", "first"] {
                chat.note = note.into();
                chat.queue().unwrap();
            }
        }
        let old = a.queued(1);
        assert!(!b.make_next(&old));
        assert!(b.load_queued(&old).is_err());
        a.note = "keep".into();
        assert!(a.load_queued(&old).is_err());
        assert!(a.make_next(&old));
        assert_eq!(a.note, "keep");
        a.note.clear();
        assert!(a.load_queued(&old).is_err());
        let last = a.queued(2);
        a.load_queued(&last).unwrap();
        assert_eq!(a.note, "first");
        a.note.clear();
        assert!(a.load_queued(&last).is_err());
        a.recall_next().unwrap();
        assert_eq!(a.note, "🪸 second");
        assert_eq!(a.cursor, a.note.encode_utf16().count());
        assert_eq!(b.follow_ups.len(), 3);
        assert!(a.agent.history.is_empty());
    }

    #[test]
    fn retry_after_editing_a_returned_message_keeps_the_new_words() {
        let mut chat = Chat::default();
        let mut answer = crate::agent::Answer::default();
        answer.prompt = "check the tide".into();
        answer.status = "Turn failed";
        chat.agent.history.push(answer);
        chat.agent.latest_id = 21;
        chat.agent.undelivered = true;
        assert_eq!(chat.take_back(), Some(true));
        assert!(chat.queue_for_retry(21).is_err());
        chat.note = "new words".into();
        chat.queue_for_retry(21).unwrap();
        assert_eq!(chat.follow_ups.len(), 1);
        assert_eq!(&*chat.follow_ups[0].text, "new words");
        assert_eq!(chat.note, "check the tide");
        assert!(chat.queue_paused() && !chat.agent.running());
    }

    #[test]
    fn retry_preserves_the_draft_and_refuses_stale_turns_or_full_queues() {
        let mut chat = Chat::default();
        let mut answer = crate::agent::Answer::default();
        answer.prompt = "retry 🌊".into();
        answer.status = "Failed";
        chat.agent.latest_id = 21;
        chat.agent.history.push(answer);
        chat.note = "follow up".into();
        assert!(chat.queue_for_retry(20).is_err());
        assert!(chat.queue_for_retry(0).is_err());
        assert!(chat.follow_ups.is_empty());
        assert_eq!(chat.note, "follow up");
        chat.queue_for_retry(21).unwrap();
        assert_eq!(&*chat.follow_ups[0].text, "follow up");
        assert_eq!(chat.note, "retry 🌊");
        assert_eq!(chat.cursor, 8);
        for _ in 1..MAX_FOLLOW_UPS {
            chat.note = "another".into();
            chat.queue().unwrap();
        }
        chat.note = "keep".into();
        assert!(chat.queue_for_retry(21).is_err());
        assert_eq!(chat.note, "keep");
        assert_eq!(chat.follow_ups.len(), MAX_FOLLOW_UPS);
        chat.follow_ups.clear();
        chat.agent.history[0].status = "Complete";
        assert!(chat.queue_for_retry(21).is_err());
        assert_eq!(chat.note, "keep");
    }

    #[test]
    fn follow_ups_are_bounded_manual_and_private_to_the_chat() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        assert!(p.chat_mut().queue().is_err());
        for i in 0..8 {
            p.chat_mut().note = format!("review 🪸 {i}");
            p.chat_mut().queue().unwrap();
        }
        assert!(p.dirty());
        assert!(p.chat().agent.history.is_empty());
        p.archive_chat();
        assert!(!p.chat().archived);
        p.chat_mut().note = "don't replace".into();
        assert!(p.chat_mut().queue().is_err());
        assert!(p.chat_mut().recall_next().is_err());
        assert_eq!(p.chat().note, "don't replace");
        p.chat_mut().note.clear();
        p.new_chat();
        assert!(p.chat_mut().recall_next().is_err());
        p.choose_chat(0);
        for i in 0..8 {
            p.chat_mut().recall_next().unwrap();
            assert_eq!(p.chat().note, format!("review 🪸 {i}"));
            p.chat_mut().note.clear();
        }
        assert!(!p.dirty());
        assert!(!p.work.busy());
        assert!(p.chat().agent.history.is_empty());
    }

    #[test]
    fn pictures_stay_with_their_draft_and_never_wait_in_the_queue() {
        let picture = crate::pictures::sample(8);
        let mut p = Project::default();
        p.new_chat();
        p.chat_mut().pictures.put(vec![picture.clone()]);
        // A picture alone is a draft, but not a message yet.
        assert!(p.chat().has_draft() && p.dirty() && p.loses_pictures() && p.unkept());
        assert!(
            p.chat()
                .message()
                .is_err_and(|why| why.contains("few words"))
        );
        p.chat_mut().note = "What is this?".into();
        let message = p.chat().message().unwrap();
        assert!(message.pictures == [picture.clone()] && p.chat().still_says(&message));

        let refused = p.chat_mut().queue().unwrap_err();
        assert!(refused.contains("queue") && p.chat().follow_ups.is_empty());
        assert!(p.chat().still_says(&message));

        // Another draft never lands on top of it, and it moves as one.
        p.work.chats[0].note = "other".into();
        assert!(!p.move_draft(0));
        p.work.chats[0].note.clear();
        assert!(p.move_draft(0));
        assert!(p.chat().still_says(&message) && !p.work.chats[1].has_draft());
        p.work.chats[0].note.clear();
        p.chat_mut().follow_ups.push_back(FollowUp::new("next", 1));
        assert!(p.chat_mut().recall_next().is_err());

        // One that is still being read holds the message back.
        p.chat_mut().note = "And this?".into();
        let place = p.chat_mut().pictures.reserve(1).unwrap();
        assert!(p.chat().message().is_err_and(|why| why.contains("still")));
        let at = p.chat().pictures.holds(&place[0]).unwrap();
        assert!(!p.chat_mut().pictures.settle(at, Some(picture)));
        assert_eq!(p.chat().message().unwrap().pictures.len(), 1);
        assert!(!p.chat().still_says(&message));
    }
}
