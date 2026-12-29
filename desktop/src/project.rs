mod diagnostic;
pub(crate) use diagnostic::diagnostic_at;
pub mod lines;
mod manage;
mod merge;
mod navigation;
pub mod position;
mod tree;
pub use manage::Target;
pub use merge::combine_at;
pub use navigation::Selection;
pub(crate) use tree::Tree as Files;

use crate::pictures::{Message, Tray};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
#[cfg(all(unix, test))]
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

const LIMIT: u64 = 1024 * 1024;
const CONFLICT: &str =
    "The file changed outside Axio. Your draft is safe. Save a copy to keep both versions.";

// Parse the location separately from resolving the path. Only files already
// admitted by the project browser or link resolver can be opened.
pub fn position_suffix(s: &str) -> Option<(&str, usize, usize)> {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
    let number = |part: &str| part.parse::<usize>().ok().filter(|n| *n > 0);
    let (head, last) = s.rsplit_once(':')?;
    if !digits(last) {
        return None;
    }
    if let Some((path, line)) = head.rsplit_once(':')
        && digits(line)
    {
        return Some((path, number(line)?, number(last)?));
    }
    Some((head, number(last)?, 1))
}

#[derive(Default)]
pub struct Project {
    pub drafts: Option<crate::drafts::Recovery>,
    // Recovery slot to chat index. New chats initially use their own index.
    pub prompt_order: Vec<usize>,
    pub recoverable: bool,
    // What the next launch restores, once the user has chosen to return to
    // their place. A slot can also wait for a folder that has not opened.
    pub keep: Option<crate::drafts::Keep>,
    pub absent: Option<crate::drafts::Row>,
    // The chat that was selected while its saved session loads.
    pub returning: Option<(usize, String)>,
    // The chat on screen that the one being loaded takes the place of. A
    // prompt sent from it would leave the earlier conversation out.
    pub awaiting: Option<usize>,
    pub organization: Option<crate::drafts::Organization>,
    pub organization_unavailable: bool,
    pub organized: Vec<crate::saved::Saved>,
    // Chats the last window had open, until they are opened here.
    pub left: Vec<crate::drafts::Left>,
    pub queues: Option<crate::drafts::Queues>,
    pub queues_found: bool,
    pub positions: BTreeMap<String, usize>,
    pub panes: Option<crate::drafts::Panes>,
    pub work: crate::work::Work,
    pub root: PathBuf,
    /// Git kept its records at the top of this folder when it was opened.
    pub git: bool,
    /// Whose linked worktree this folder is, from Git's own records.
    pub linked: Option<crate::group::Linked>,
    pub files: tree::Tree,
    pub file_scan: Option<gpui::Task<()>>,
    pub editor_scan: Option<gpui::Task<()>>,
    pub active: Option<String>,
    pub buffers: BTreeMap<String, Buffer>,
    pub tabs: Vec<String>,
    pub closed: Vec<navigation::ClosedTab>,
    pub recent: Vec<String>,
    pub navigation: navigation::History,
    pub results: Option<crate::picker::search::Results>,
    pub undo_replace: Option<Arc<crate::picker::search::replace::Batch>>,
    pub last_replace: Option<(String, String)>,
    pub selected: usize,
    pub collapsed: bool,
    pub dock: Option<Dock>,
    pub review: bool,
    pub catalog: Option<crate::saved::Page>,
    pub saved_matches: Option<(crate::saved::Search, crate::saved::Page)>,
    // Set while a search for replies is open. A late answer to one that ended
    // is dropped, even if the same text is typed again.
    pub reply_search: bool,
    pub message_scan: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub loading: bool,
    /// A comparison that replaces the list. Its result is shown in any case.
    pub comparing: bool,
    /// A worker is reading Git for Changes. There is never more than one.
    pub inspecting: bool,
    pub git_writing: bool,
    pub change_scope: crate::changes::Scope,
    pub reference: Option<Arc<crate::changes::Reference>>,
    pub snapshot: Option<Result<crate::changes::Snapshot, &'static str>>,
    pub patch: Option<usize>,
    pub place: Option<crate::changes::Place>,
    pub change_scroll: gpui::ScrollHandle,
    /// The file that a refresh holds in place, and where its row should be.
    pub settling: Option<(usize, gpui::Pixels)>,
    pub stale: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dock {
    Files,
    Editor,
    Changes,
}

#[derive(Default)]
pub struct Chat {
    pub added: Added,
    pub reading: Option<crate::transcript::Reading>,
    #[cfg(feature = "voice-local")]
    pub dialogue: crate::conversation::Dialogue,
    pub agent: crate::agent::Agent,
    pub cursor: usize,
    pub note: String,
    // Kept in this window only, not in the draft's recovery copy.
    pub pictures: Tray,
    pub follow_ups: std::collections::VecDeque<FollowUp>,
    pub queue_version: Arc<()>,
    pub flow: crate::work::queue::Flow,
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
    pub earlier_parts: usize,
    pub earlier: Earlier,
    // How many turns, from the first one here, the saved page has as well.
    pub repeats: usize,
    pub saved_cursor: Option<crate::saved::Cursor>,
    pub saved_recall: Vec<String>,
}

/// When a chat came to this window, counted up. Chats of one folder keep that
/// order by their places, and this orders those of several folders.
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
    // Likely to hold a secret. It stays in this window.
    pub private: bool,
}

impl FollowUp {
    pub fn new(text: &str, queued: u64) -> Self {
        Self {
            text: text.into(),
            queued,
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
            && self.agent.pending_review().is_none()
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
        crate::work::sendable(&self.note)?;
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

    pub fn retry_target(&self, run: u64) -> Option<&crate::agent::Answer> {
        self.agent.history.last().filter(|a| {
            run != 0 && self.agent.latest_id == run && !self.agent.running() && !a.complete()
        })
    }

    pub fn queue_for_retry(&mut self, run: u64) -> Result<(), &'static str> {
        let answer = self
            .retry_target(run)
            .ok_or("This turn is no longer available to retry.")?;
        let (prompt, pictures) = (answer.prompt.clone(), answer.pictures.clone());
        self.queue()?;
        self.cursor = prompt.encode_utf16().count();
        self.note = prompt;
        self.pictures.put(pictures);
        Ok(())
    }

    pub fn queue(&mut self) -> Result<(), &'static str> {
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
        let note = std::mem::take(&mut self.note);
        let end = self.follow_ups.len();
        // An edited message keeps its turn.
        let at = self.recalled.take();
        if end == 0 && at.is_none() {
            self.flow = Default::default();
        }
        self.follow_ups.insert(
            at.map_or(end, |at| at.min(end)),
            FollowUp::new(&note, crate::drafts::now()),
        );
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

    /// Shows a page of saved messages above the turns of this window. The
    /// page can end with turns that are shown there too, which it leaves out.
    pub fn show_saved(&mut self, mut parts: Vec<crate::saved::Part>, page: crate::saved::Cursor) {
        if page.page == page.pages
            && let Some(at) = self.repeated(&parts)
        {
            parts.truncate(at);
        }
        self.transcript = Some(parts);
        self.saved_cursor = Some(page);
        self.earlier_parts = 0;
    }

    // Leaves nothing out unless the page ends with exactly those questions.
    fn repeated(&self, parts: &[crate::saved::Part]) -> Option<usize> {
        let turns = self.agent.history.get(..self.repeats)?;
        let asked: Vec<_> = parts
            .iter()
            .enumerate()
            .filter_map(|(at, part)| match part {
                crate::saved::Part::Question(text) => Some((at, text.trim())),
                _ => None,
            })
            .collect();
        let last = asked.get(asked.len().checked_sub(turns.len())?..)?;
        let same = turns
            .iter()
            .zip(last)
            .all(|(turn, (_, text))| turn.recorded() && turn.prompt.trim() == *text);
        last.first().filter(|_| same).map(|(at, _)| *at)
    }

    pub fn saved_start(&self) -> usize {
        self.transcript.as_ref().map_or(0, |parts| {
            parts
                .len()
                .saturating_sub(RECENT_PARTS)
                .saturating_sub(self.earlier_parts)
        })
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
            let parts = self.transcript.as_deref().unwrap_or_default();
            return hit.ordinal(parts, self.saved_start(), query);
        }
        let parts = self.transcript.as_deref().unwrap_or_default();
        let shown = &parts[self.saved_start()..];
        let prior: usize = shown.iter().map(|part| part.hits(query)).sum();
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
                    crate::agent::Piece::Unlisted(_) => {}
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
        } else if let Some(parts) = &self.transcript {
            for part in parts {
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

#[derive(Clone, PartialEq)]
pub enum Conflict {
    Changed(String),
    Unavailable,
}

#[derive(Clone, PartialEq)]
pub struct Buffer {
    pub keep_history: bool,
    pub recovered_base: Option<String>,
    pub conflict: Option<Conflict>,
    pub original: String,
    pub text: String,
}
impl Buffer {
    pub fn observe_disk(&mut self, data: io::Result<String>) -> bool {
        // Another editor can save exactly our draft. Adopt the matching
        // bytes without replacing the file or resetting the view's history.
        let was_dirty = self.dirty();
        let next = match data {
            Ok(text) if was_dirty && self.recovered_base.is_none() && text == self.text => {
                self.original = text;
                None
            }
            Ok(text)
                if self
                    .recovered_base
                    .as_ref()
                    .is_some_and(|base| *base == crate::drafts::fingerprint(text.as_bytes())) =>
            {
                self.original = text;
                self.recovered_base = None;
                None
            }
            Ok(text) if self.recovered_base.is_none() && text == self.original => None,
            Ok(text) => Some(Conflict::Changed(text)),
            Err(_) => Some(Conflict::Unavailable),
        };
        if next.is_none() {
            self.keep_history = false;
        }
        if next == self.conflict {
            return was_dirty != self.dirty();
        }
        self.conflict = next;
        true
    }
    pub fn baseline(&self) -> &str {
        match &self.conflict {
            Some(Conflict::Changed(text)) => text,
            _ => &self.original,
        }
    }
    pub fn dirty(&self) -> bool {
        self.recovered_base.is_some() || self.text != self.original
    }
    // Undo can return to the old text with a pending conflict. Replacing
    // that text on focus or tab switch would destroy the redo steps.
    pub(super) fn keep_edits(&self) -> bool {
        self.dirty() || self.keep_history
    }
}

fn check_stamp(text: &str, stamp: Option<&str>) -> io::Result<()> {
    if stamp.is_some_and(|s| s != crate::drafts::fingerprint(text.as_bytes())) {
        return Err(problem("The file changed since the search."));
    }
    Ok(())
}

fn problem(reason: &str) -> io::Error {
    io::Error::other(reason)
}
pub(super) fn visible(p: &Path) -> bool {
    !p.as_os_str().is_empty()
        && p.components().all(|part| {
            let Component::Normal(name) = part else {
                return false;
            };
            let Some(name) = name.to_str() else {
                return false;
            };
            #[cfg(windows)]
            if !crate::disk::windows_name(name) {
                return false;
            }
            !name.starts_with('.') && !name.chars().any(char::is_control)
        })
}
pub(super) fn regular(root: &Path, name: &str) -> io::Result<PathBuf> {
    let file = root.join(name);
    if !visible(Path::new(name))
        || file.canonicalize()? != file
        || !file.symlink_metadata()?.is_file()
        || !crate::disk::plain(&file.symlink_metadata()?)
    {
        return Err(problem("Choose a regular file inside the project."));
    }
    Ok(file)
}
pub(super) fn read_text(path: &Path) -> io::Result<String> {
    let file = crate::disk::read(path)?;
    if !file.metadata()?.is_file() {
        return Err(problem("Choose a regular text file."));
    }
    read_bounded(file)
}

pub fn read_copy(path: &Path) -> io::Result<String> {
    let supported = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("txt"));
    if !supported
        || !path
            .file_name()
            .is_some_and(|name| visible(Path::new(name)))
        || !path.symlink_metadata()?.is_file()
    {
        return Err(problem("Choose a regular .txt or .md draft copy."));
    }
    let text = read_text(path)?;
    if text.is_empty() {
        return Err(problem("That draft copy is empty."));
    }
    Ok(text)
}

fn read_bounded(file: fs::File) -> io::Result<String> {
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err(problem("The editor opens files up to 1 MiB."));
    }
    let text =
        String::from_utf8(data).map_err(|_| problem("Only UTF-8 text files are supported."))?;
    if text.contains('\0') {
        return Err(problem("This looks like a binary file."));
    }
    Ok(text)
}
/// Whether this folder or one above it is in Git, so that its files have an
/// earlier version to go back to.
pub fn in_git(root: &Path) -> bool {
    root.ancestors()
        .any(|folder| folder.join(".git").symlink_metadata().is_ok())
}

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
            title: row.title,
            transcript: Some(parts),
            ..Default::default()
        };
        // Its transcript does not say which model it had.
        chat.agent.choice = self.chat().agent.choice.clone();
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
        turn.agent.choice = self.chat().agent.choice.clone();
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

    pub fn new_chat(&mut self) {
        let mut next = Chat::default();
        let agent = &self.chat().agent;
        next.agent.choice = agent.choice.clone();
        next.agent.access = agent.access;
        next.agent.consent = agent.consent.clone();
        self.work.chats.push(next);
        self.choose_chat(self.work.chats.len() - 1);
    }
    /// A new chat, or one that was never used. An unused one of a group has no
    /// row in the list, so without this there would soon be many of them.
    pub fn start_chat(&mut self, grouped: bool) {
        // The chat of the last window is still being read into this one.
        let loads =
            |n| self.awaiting == Some(n) || self.returning.as_ref().is_some_and(|r| r.0 == n);
        let mut chats = self.work.chats.iter().enumerate();
        let unused = chats.find(|&(n, chat)| grouped && chat.untouched() && !loads(n));
        let Some((n, _)) = unused else {
            return self.new_chat();
        };
        self.choose_chat(n);
        self.chat_mut().added = Added::default();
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
    pub fn saved_page(&self, query: &str) -> Option<&crate::saved::Page> {
        if query.is_empty() {
            self.catalog.as_ref()
        } else {
            self.saved_matches
                .as_ref()
                .filter(|(search, _)| search.query == query)
                .map(|(_, page)| page)
        }
    }

    // Only the page of a search for replies has excerpts.
    pub fn saved_match(&self, id: &str, query: &str) -> Option<&crate::saved::Match> {
        self.saved_page(query)?.matches.get(id)
    }

    pub fn message_match(&self, chat: &Chat, query: &str) -> Option<&crate::saved::Match> {
        self.saved_match(chat.agent.session.as_deref()?, query)
    }

    // Replies stay searchable only as long as the search that asked for them.
    pub fn end_message_search(&mut self) {
        if let Some(cancel) = self.message_scan.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            self.loading = false;
        }
        self.reply_search = false;
        self.saved_matches
            .take_if(|(search, _)| search.scope == crate::saved::Scope::Messages);
    }

    pub fn saved_hit(&self, chat: &Chat, query: &str) -> bool {
        if self.message_match(chat, query).is_some() {
            return true;
        }
        !query.is_empty()
            && chat.saved_cursor.is_some()
            && self.saved_page(query).is_some_and(|page| {
                page.rows
                    .iter()
                    .any(|row| Some(&row.id) == chat.agent.session.as_ref())
            })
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
    pub fn review_draft(&mut self, path: &str) -> bool {
        if !self.buffers.get(path).is_some_and(Buffer::dirty) {
            return false;
        }
        self.active = Some(path.into());
        self.check_disk();
        self.dock = Some(Dock::Editor);
        self.review = true;
        self.work.expanded = false;
        true
    }
    pub fn editing(&self) -> bool {
        self.dock == Some(Dock::Editor) && self.active.is_some()
    }
    // Unsaved edits stay the target of Save when Changes, Files or the chat
    // cover the editor. Without any, Save there offers to keep the prompt.
    pub fn saves_file(&self) -> bool {
        self.editing() || self.current().is_some_and(Buffer::dirty)
    }
    // Opening buffers during layout recovery isn't a visit. Only remember
    // files actually shown in the editor, independently of tab order.
    pub fn record_visit(&mut self) {
        if self.editing() && self.active.as_ref() != self.recent.first() {
            let name = self.active.as_ref().unwrap();
            self.recent.retain(|p| p != name);
            self.recent.insert(0, name.clone());
            self.recent.truncate(32);
        }
    }

    pub fn quick_rank(&self, path: &str) -> usize {
        if self.active.as_deref() == Some(path) {
            return self.recent.len();
        }
        self.recent
            .iter()
            .position(|p| p == path)
            .unwrap_or(usize::MAX)
    }
    pub fn take_draft(&mut self, scratch: &mut Project) -> bool {
        if self.chat().has_draft() {
            return false;
        }
        self.chat_mut().note = std::mem::take(&mut scratch.chat_mut().note);
        true
    }
    pub fn prompt_slot(&self, chat: usize) -> usize {
        self.prompt_order
            .iter()
            .position(|&n| n == chat)
            .unwrap_or(chat)
    }
    pub fn move_draft(&mut self, target: usize) -> bool {
        let from = self.selected;
        if self.loading
            || from == target
            || !self.chat().draft_idle()
            || self.chat().note.trim().is_empty()
            || !self
                .work
                .chats
                .get(target)
                .is_some_and(|c| c.draft_idle() && !c.has_draft())
        {
            return false;
        }
        self.shift_draft(target);
        true
    }

    fn shift_draft(&mut self, target: usize) {
        let from = self.selected;
        // Keep the original expiry and budget priority. No new recovery
        // record, session identifier or intermediate copy goes to disk.
        let a = self.prompt_slot(from);
        let b = self.prompt_slot(target);
        self.prompt_order
            .extend(self.prompt_order.len()..self.work.chats.len());
        self.prompt_order.swap(a, b);
        let (note, cursor, pictures) = self.chat_mut().release_draft();
        self.choose_chat(target);
        let chat = self.chat_mut();
        chat.note = note;
        chat.cursor = cursor;
        chat.pictures = pictures;
    }
    pub fn open(root: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let files = Self::list(&root)?;
        let linked = crate::group::Linked::read(&root);
        Ok(Self::with_files(root, files, linked))
    }
    // Separate from the project so a slow folder can be read on a worker.
    pub fn list(root: &Path) -> io::Result<Files> {
        Files::default().scan(root).read()
    }
    pub fn with_files(root: PathBuf, files: Files, linked: Option<crate::group::Linked>) -> Self {
        let mut project = Self {
            root,
            files,
            linked,
            ..Self::default()
        };
        project.git = project.root.join(".git").symlink_metadata().is_ok();
        #[cfg(all(feature = "voice-local", not(axio_apple_voice)))]
        crate::local::exclude_project(&project.root);
        project
    }
    pub fn create_file(&mut self, name: &str) -> io::Result<()> {
        let path = self.new_path(name)?;
        // Exclusive creation is the only write. Never truncate a file that appeared while typing.
        drop(crate::disk::create(&path)?);
        self.stale = true;
        self.select(name)?;
        self.review = false;
        self.work.expanded = false;
        self.dock = Some(Dock::Editor);
        let _ = self.browse(Path::new(name).parent().unwrap_or(Path::new("")));
        Ok(())
    }
    pub fn select(&mut self, name: &str) -> io::Result<()> {
        self.select_checked(name, None)
    }
    // A result must still name the text we searched. Validate before changing
    // the active file, even if we have an older copy of the file in a tab.
    pub fn select_checked(&mut self, name: &str, stamp: Option<&str>) -> io::Result<()> {
        if let Err(error) = self.select_verified(name, |text| check_stamp(text, stamp)) {
            // An ordinary tab switch can show the last good buffer after
            // deletion. A specific search or history location cannot.
            if stamp.is_some() {
                return Err(error);
            }
            let Some(buffer) = self.buffers.get_mut(name) else {
                return Err(error);
            };
            buffer.conflict = Some(Conflict::Unavailable);
            self.activate_file(name);
        }
        Ok(())
    }
    fn select_verified<T>(
        &mut self,
        name: &str,
        verify: impl FnOnce(&str) -> io::Result<T>,
    ) -> io::Result<T> {
        if self.root.as_os_str().is_empty() {
            return Err(problem("Open a project first."));
        }
        if let Some(buffer) = self.buffers.get(name).filter(|b| b.keep_edits()) {
            let target = verify(&buffer.text)?;
            self.active = Some(name.into());
            self.check_disk();
            return Ok(target);
        }
        let target = self.load(name, verify)?;
        self.activate_file(name);
        Ok(target)
    }
    pub(super) fn activate_file(&mut self, name: &str) {
        self.editor_scan = None;
        if !self.tabs.iter().any(|tab| tab == name) {
            self.tabs.push(name.into());
            if let Some(i) = self.closed.iter().position(|tab| tab.path == name) {
                self.restore_closed_position(i);
            }
        }
        self.active = Some(name.into());
    }
    pub fn adjacent(&self, forward: bool) -> Option<&str> {
        let active = self.active.as_ref()?;
        let i = self.tabs.iter().position(|tab| tab == active)?;
        let len = self.tabs.len();
        Some(&self.tabs[(i + if forward { 1 } else { len - 1 }) % len])
    }
    pub fn close_file(&mut self) -> io::Result<()> {
        self.check_disk();
        if self
            .current()
            .is_some_and(|b| b.conflict == Some(Conflict::Unavailable))
        {
            return Err(problem(
                "Recreate the file, save a copy or confirm discarding it.",
            ));
        }
        if self.current().is_some_and(Buffer::dirty) {
            return Err(problem(
                "Save or reload this file before closing it. Hide the pane to keep your edits.",
            ));
        }
        self.close_active()
    }
    pub fn close_edited(&mut self, name: &str, expected: &Buffer, save: bool) -> io::Result<()> {
        self.check_disk();
        if self.active.as_deref() != Some(name)
            || self.current() != Some(expected)
            || !expected.dirty()
            || expected.conflict == Some(Conflict::Unavailable)
        {
            return Err(problem("The file changed. Review it again before closing."));
        }
        if save {
            self.save()?;
            self.stale = true;
            return self.close_file();
        }
        self.close_active()
    }
    pub fn discard_unavailable(&mut self) -> io::Result<()> {
        self.check_disk();
        if !self
            .current()
            .is_some_and(|b| b.conflict == Some(Conflict::Unavailable))
        {
            return Err(problem("File changed. Review it again before closing."));
        }
        self.close_active()
    }
    pub fn recreate_file(&mut self) -> io::Result<()> {
        let name = self
            .active
            .as_ref()
            .ok_or_else(|| problem("No open file."))?;
        let buf = self
            .buffers
            .get_mut(name)
            .ok_or_else(|| problem("No open file."))?;
        let path = self.root.join(name);
        let parent = path.parent().ok_or_else(|| problem("Missing folder."))?;
        if buf.conflict != Some(Conflict::Unavailable)
            || self.root.as_os_str().is_empty()
            || !visible(Path::new(name))
            || relative_name(Path::new(name)) != *name
            || parent.canonicalize()? != parent
        {
            return Err(problem("Choose a missing file inside the project."));
        }
        // Use create_new even after confirmation. A returning file, directory
        // or link at the destination must never be replaced.
        save_copy(&path, &buf.text)?;
        buf.original.clone_from(&buf.text);
        buf.recovered_base = None;
        buf.keep_history = false;
        buf.conflict = None;
        self.stale = true;
        self.editor_scan = None;
        Ok(())
    }
    fn close_active(&mut self) -> io::Result<()> {
        let active = self
            .active
            .as_ref()
            .ok_or_else(|| problem("No open file."))?;
        let i = self.tabs.iter().position(|tab| tab == active).unwrap();
        self.retire_tab(i);
        self.active = self.tabs.get(i).or_else(|| self.tabs.last()).cloned();
        self.check_disk();
        self.review = false;
        self.dock = Some(if self.active.is_some() {
            Dock::Editor
        } else {
            Dock::Files
        });
        Ok(())
    }
    fn forget_replacement(&mut self, name: &str) {
        if self
            .undo_replace
            .as_ref()
            .is_some_and(|batch| batch.contains(name))
        {
            self.undo_replace = None;
        }
    }
    fn retire_tab(&mut self, i: usize) {
        let name = self.tabs.remove(i);
        self.forget_replacement(&name);
        self.recent.retain(|tab| tab != &name);
        self.remember_closed(name, i);
    }
    pub fn close_other_saved(&mut self) -> Vec<String> {
        let mut closed = Vec::new();
        for i in (0..self.tabs.len()).rev() {
            let name = &self.tabs[i];
            if self.active.as_ref() == Some(name) {
                continue;
            }
            let Some(buf) = self.buffers.get_mut(name) else {
                continue;
            };
            if buf.dirty() {
                continue;
            }
            buf.observe_disk(regular(&self.root, name).and_then(|p| read_text(&p)));
            if buf.conflict.is_none() {
                closed.push(name.clone());
                self.retire_tab(i);
            }
        }
        closed
    }
    fn load<T>(&mut self, name: &str, verify: impl FnOnce(&str) -> io::Result<T>) -> io::Result<T> {
        let text = read_text(&regular(&self.root, name)?)?;
        let target = verify(&text)?;
        if let Some(cursor) = self.positions.get_mut(name)
            && let Some(buffer) = self.buffers.get(name)
            && !buffer.keep_edits()
            && buffer.text != text
        {
            *cursor = position::relocate(&buffer.text, &text, *cursor);
        }
        self.install_text(name, text);
        Ok(target)
    }
    pub(super) fn install_text(&mut self, name: &str, text: String) {
        self.editor_scan = None;
        self.buffers.insert(
            name.into(),
            Buffer {
                keep_history: false,
                recovered_base: None,
                conflict: None,
                original: text.clone(),
                text,
            },
        );
    }
    pub fn reload(&mut self) -> io::Result<()> {
        let name = self
            .active
            .clone()
            .ok_or_else(|| problem("Select a file first."))?;
        self.load(&name, |_| Ok(()))?;
        self.forget_replacement(&name);
        Ok(())
    }
    pub fn current(&self) -> Option<&Buffer> {
        self.buffers.get(self.active.as_ref()?)
    }
    pub fn edit(&mut self, text: String) {
        match &self.active {
            Some(name) => self.buffers.get_mut(name).unwrap().text = text,
            None => self.chat_mut().note = text,
        }
    }
    pub fn dirty(&self) -> bool {
        self.work.chats.iter().any(|c| {
            c.has_draft() || !c.follow_ups.is_empty() || c.agent.pending_prompt().is_some()
        }) || self.buffers.values().any(Buffer::dirty)
    }
    // Unsaved work that closing the window would lose.
    pub fn unkept(&self) -> bool {
        self.dirty()
            && (self.keep.is_none()
                || self.drafts.is_none()
                || self.loses_follow_ups()
                || self.loses_pictures()
                || self.expires_soon())
    }
    pub fn loses_pictures(&self) -> bool {
        self.work.chats.iter().any(|c| !c.pictures.is_empty())
    }
    // Also check background tabs on exit. A clean tab can be the only copy
    // after an external deletion. Avoid reading every file's contents here.
    pub fn unavailable_files(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.buffers.iter().filter_map(|(name, b)| {
            if self.root.as_os_str().is_empty() {
                return None;
            }
            let path = regular(&self.root, name);
            let unavailable = if b.conflict == Some(Conflict::Unavailable) {
                path.and_then(|p| read_text(&p)).is_err()
            } else {
                path.and_then(|p| crate::disk::read(&p)).is_err()
            };
            unavailable.then(|| self.root.join(name))
        })
    }
    #[cfg(test)]
    fn has_unavailable_files(&self) -> bool {
        self.unavailable_files().next().is_some()
    }

    // Saves and explicit reviews must see conflicts even for clean files.
    pub fn check_disk(&mut self) -> bool {
        self.editor_scan = None;
        let Some(name) = self.active.as_ref() else {
            return false;
        };
        let Some(buffer) = self.buffers.get_mut(name) else {
            return false;
        };
        buffer.observe_disk(regular(&self.root, name).and_then(|path| read_text(&path)))
    }
    pub fn save(&mut self) -> io::Result<()> {
        let name = self
            .active
            .clone()
            .ok_or_else(|| problem("Select a file first."))?;
        self.save_named(&name, false)
    }
    pub fn save_all(&mut self) -> io::Result<usize> {
        let files: Vec<_> = self
            .buffers
            .iter()
            .filter(|(_, b)| b.dirty())
            .map(|(n, _)| n.clone())
            .collect();
        // Catch known conflicts before writing anything. Each rename still
        // checks its own destination in case another editor raced us.
        for preflight in [true, false] {
            for (i, name) in files.iter().enumerate() {
                if let Err(e) = self.save_named(name, preflight) {
                    let saved = if preflight { 0 } else { i };
                    return Err(problem(&format!(
                        "Saved {saved} of {} files. {name}: {e}",
                        files.len()
                    )));
                }
            }
        }
        Ok(files.len())
    }
    fn save_named(&mut self, name: &str, preflight: bool) -> io::Result<()> {
        self.editor_scan = None;
        let buf = self.buffers.get_mut(name).unwrap();
        buf.observe_disk(regular(&self.root, name).and_then(|path| read_text(&path)));
        if buf.conflict.is_some() {
            return Err(problem(CONFLICT));
        }
        if !buf.dirty() {
            return Ok(());
        }
        let path = regular(&self.root, name)?;
        if buf.text.len() as u64 > LIMIT || buf.text.contains('\0') {
            return Err(problem("Only UTF-8 text up to 1 MiB can be saved."));
        }
        let meta = path.symlink_metadata()?;
        if !crate::disk::single(&path, &meta) || meta.permissions().readonly() {
            return Err(problem("Read-only or linked file. Use Save copy instead."));
        }
        if preflight {
            return Ok(());
        }
        // Stage next to the destination so a failed write cannot truncate it.
        let temp = path.with_file_name(format!(
            ".axio-{}-{}.tmp",
            std::process::id(),
            crate::drafts::fingerprint(name.as_bytes())
        ));
        let mut out = crate::disk::create(&temp)?;
        let result = (|| {
            out.write_all(buf.text.as_bytes())?;
            out.set_permissions(meta.permissions())?;
            out.sync_all()?;
            if regular(&self.root, name)? != path || read_text(&path)? != buf.original {
                return Err(problem(CONFLICT));
            }
            fs::rename(&temp, &path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result?;
        buf.original.clone_from(&buf.text);
        self.forget_replacement(name);
        Ok(())
    }
}
pub fn save_copy(path: &Path, text: &str) -> io::Result<()> {
    if text.contains('\0') || text.len() as u64 > LIMIT {
        return Err(problem("Only UTF-8 text up to 1 MiB can be saved."));
    }
    let mut out = crate::disk::create(path)?;
    if let Err(e) = out.write_all(text.as_bytes()).and_then(|_| out.sync_all()) {
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

// The view's text is the selectable content. Neither Find nor Copy sees
// a change marker, even when the source itself starts with "+ " or "- ".
pub struct Review {
    pub text: String,
    // One ASCII tag per logical line. Bit 7 denotes a missing line ending.
    pub marks: Vec<u8>,
}

pub const NO_EOL: u8 = 0x80;

#[cfg(test)]
fn combine(base: &str, draft: &str, disk: &str) -> Option<String> {
    merge::combine_at(
        base,
        draft,
        disk,
        Selection {
            anchor: 0,
            caret: 0,
        },
    )
    .map(|(text, _)| text)
}

fn review_lines(s: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, c) in s.match_indices(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        if c == "\r" && s[i + 1..].starts_with('\n') {
            continue;
        }
        let end = i + c.len();
        lines.push(&s[start..end]);
        start = end;
    }
    if start < s.len() {
        lines.push(&s[start..]);
    }
    lines
}

pub fn diff(original: &str, working: &str) -> Review {
    let rows = crate::changes::line_edits(&review_lines(original), &review_lines(working));
    let mut text = String::new();
    let mut marks = Vec::with_capacity(rows.len());
    for (tag, line) in rows {
        if marks.last().is_some_and(|mark| mark & NO_EOL != 0) {
            text.push('\n');
        }
        text.push_str(line);
        let ended = line.ends_with(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']);
        marks.push(if ended { tag } else { tag | NO_EOL });
    }
    Review { text, marks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn turn(session: Option<&str>, prompt: &str) -> Chat {
        let mut chat = Chat::default();
        chat.agent.session = session.map(str::to_owned);
        let mut answer = crate::agent::Answer::default();
        answer.prompt = prompt.into();
        chat.agent.history.push(answer);
        chat
    }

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
    fn saved_messages_leave_out_only_turns_that_are_shown_below_them() {
        use crate::saved::{Cursor, Part};
        let ask = |text: &str| Part::Question(text.into());
        let say = |text: &str| Part::Reply(text.into());
        let page = |page| Cursor {
            page,
            pages: 2,
            snapshot: "s".into(),
        };
        let saved = || {
            vec![
                ask("go on"),
                say("One."),
                ask("go on\n"),
                say("Two."),
                Part::Interrupted,
            ]
        };
        let recorded = |prompts: &[&str]| {
            let mut chat = Chat::default();
            for prompt in prompts {
                chat.agent
                    .history
                    .push(crate::agent::tests::recorded(prompt));
            }
            chat.repeats = prompts.len();
            chat
        };
        let mut chat = recorded(&["go on"]);
        chat.show_saved(saved(), page(2));
        assert_eq!(chat.transcript.as_ref().unwrap()[..], saved()[..2]);
        // A turn of this window came later, so no saved page has it.
        let live = crate::agent::tests::recorded("and then?");
        chat.agent.history.push(live);
        chat.show_saved(saved(), page(2));
        assert_eq!(chat.transcript.as_ref().unwrap()[..], saved()[..2]);
        // Another page has nothing of this turn.
        chat.show_saved(saved(), page(1));
        assert_eq!(chat.transcript.as_ref().unwrap()[..], saved()[..]);
        for mut chat in [
            recorded(&[]),
            recorded(&["go back"]),
            recorded(&["go on", "go back"]),
            recorded(&["go on", "go on", "go on"]),
            turn(Some("bay"), "go on"),
        ] {
            chat.repeats = chat.repeats.max(usize::from(chat.agent.session.is_some()));
            chat.show_saved(saved(), page(2));
            assert_eq!(chat.transcript.unwrap()[..], saved()[..]);
        }
    }

    #[test]
    fn file_tabs_keep_open_order_wrap_and_cannot_discard_edits() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        assert!(p.adjacent(true).is_none());
        p.select("src/clock.rs").unwrap();
        p.edit("new 🐚".into());
        p.select("README.md").unwrap();
        assert!(p.select("missing").is_err());
        p.select("src/clock.rs").unwrap();
        assert_eq!(p.tabs, ["src/clock.rs", "README.md"]);
        assert_eq!(p.adjacent(false), Some("README.md"));
        assert!(p.close_file().is_err());
        assert_eq!(p.current().unwrap().text, "new 🐚");
        p.select("README.md").unwrap();
        assert_eq!(p.adjacent(true), Some("src/clock.rs"));
        p.close_file().unwrap();
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert_eq!(p.current().unwrap().text, "new 🐚");
        assert_eq!(p.closed.last().unwrap().path, "README.md");
        p.select("README.md").unwrap();
        assert!(p.closed.is_empty());
        p.close_file().unwrap();
        p.reload().unwrap();
        p.close_file().unwrap();
        assert!(p.tabs.is_empty() && p.active.is_none() && !p.editing());
        assert_eq!(
            fs::read_to_string(root.join("src/clock.rs")).unwrap(),
            "before"
        );
    }

    #[test]
    fn draft_recovery_only_opens_explicit_regular_text_copies() {
        let root = fixture();
        let path = root.join("saved.md");
        save_copy(&path, "Working draft 🌿\n").unwrap();
        assert_eq!(read_copy(&path).unwrap(), "Working draft 🌿\n");
        for name in [
            ".hidden.md",
            "keys.pem",
            "empty.txt",
            "binary.txt",
            "invalid.txt",
            "too-big.md",
            #[cfg(unix)]
            "alias.md",
            "src",
        ] {
            let file = root.join(name);
            match name {
                "src" => {}
                #[cfg(unix)]
                "alias.md" => std::os::unix::fs::symlink(&path, &file).unwrap(),
                "binary.txt" => fs::write(&file, [1, 0, 2]).unwrap(),
                "invalid.txt" => fs::write(&file, [255]).unwrap(),
                "empty.txt" => fs::write(&file, []).unwrap(),
                "too-big.md" => fs::File::create(&file).unwrap().set_len(LIMIT + 1).unwrap(),
                _ => fs::write(&file, "test").unwrap(),
            }
            assert!(read_copy(&file).is_err(), "{name}");
        }
    }

    #[test]
    fn move_draft_leaves_queues_titles_and_session_choices_in_place() {
        let mut p = Project::default();
        p.chat_mut().title = "Recovered · unsent".into();
        p.chat_mut().custom_title = "Notes".into();
        p.chat_mut().note = "🌊 unsent".into();
        p.chat_mut().cursor = 3;
        p.new_chat();
        p.chat_mut().agent.session = Some("destination".into());
        p.chat_mut().note = "waiting".into();
        p.chat_mut().queue().unwrap();
        p.choose_chat(0);
        for n in [0, 2] {
            assert!(!p.move_draft(n));
        }
        p.work.chats[1].archived = true;
        assert!(!p.move_draft(1));
        p.work.chats[1].archived = false;
        p.work.chats[1].note = " ".into();
        assert!(!p.move_draft(1));
        assert_eq!(p.work.chats[1].note, " ");
        assert_eq!(p.chat().note, "🌊 unsent");
        p.work.chats[1].note.clear();
        assert!(p.move_draft(1));
        assert_eq!(p.selected, 1);
        assert_eq!(p.chat().note, "🌊 unsent");
        assert_eq!(p.chat().cursor, 3);
        assert_eq!(p.chat().agent.session.as_deref(), Some("destination"));
        assert_eq!(p.chat().follow_ups[0].text.as_ref(), "waiting");
        assert!(p.work.chats[0].note.is_empty());
        assert!(p.work.chats[0].title.is_empty());
        assert_eq!(p.work.chats[0].custom_title, "Notes");
        assert!(p.drafts.is_none());
    }

    #[test]
    fn combine_accepts_an_identical_external_save_without_writing() {
        let root = fixture();
        let path = root.join("README.md");
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.edit("same draft".into());
        fs::write(&path, "different").unwrap();
        assert!(p.check_disk());
        fs::write(&path, "same draft").unwrap();
        let file = fs::File::open(&path).unwrap();
        assert!(p.check_disk());
        assert!(p.current().unwrap().conflict.is_none());
        assert!(!p.current().unwrap().dirty());
        assert_eq!(p.save_all().unwrap(), 0);
        p.save().unwrap();
        #[cfg(unix)]
        assert_eq!(
            file.metadata().unwrap().ino(),
            path.metadata().unwrap().ino()
        );
        drop(file);
        p.edit("next draft".into());
        fs::write(&path, "newer").unwrap();
        assert!(p.save().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "newer");
    }

    #[test]
    fn external_edits_are_visible_before_save_and_never_replace_a_draft() {
        let root = fixture();
        let path = root.join("README.md");
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        fs::write(&path, "new disk").unwrap();
        p.check_disk();
        assert!(p.current().unwrap().conflict.is_some());
        assert!(
            p.save().is_err(),
            "a stale clean tab cannot report a successful save"
        );
        p.edit("mine".into());
        p.select("src/clock.rs").unwrap();
        fs::write(&path, "later disk").unwrap();
        p.select("README.md").unwrap();
        assert_eq!(p.current().unwrap().baseline(), "later disk");
        assert_eq!(p.current().unwrap().text, "mine");
        assert!(p.save().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "later disk");
        fs::remove_file(&path).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("src/clock.rs"), &path).unwrap();
        p.check_disk();
        assert!(matches!(
            p.current().unwrap().conflict,
            Some(Conflict::Unavailable)
        ));
        assert_eq!(p.current().unwrap().baseline(), "read me");
        #[cfg(unix)]
        fs::remove_file(&path).unwrap();
        fs::write(&path, "read me").unwrap();
        p.check_disk();
        assert!(p.current().unwrap().conflict.is_none());
        p.save().unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "mine");
    }

    #[test]
    fn disappeared_clean_tab_stays_reachable_for_copy_or_close() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.select("src/clock.rs").unwrap();
        assert!(!p.has_unavailable_files());
        fs::remove_file(root.join("README.md")).unwrap();
        assert!(p.has_unavailable_files());
        p.select("README.md").unwrap();
        assert!(matches!(
            p.current().unwrap().conflict,
            Some(Conflict::Unavailable)
        ));
        assert_eq!(p.current().unwrap().text, "read me");
        assert!(p.close_file().is_err());
        assert_eq!(p.current().unwrap().text, "read me");
        p.discard_unavailable().unwrap();
        assert!(!p.has_unavailable_files());
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert!(p.select("README.md").is_err());
    }

    #[test]
    fn opens_files_and_preserves_edits_across_switches() {
        let root = fixture();
        let mut project = Project::open(&root).unwrap();
        project.select("src/clock.rs").unwrap();
        project.edit("local draft 🌗".into());
        project.select("README.md").unwrap();
        project.select("src/clock.rs").unwrap();
        assert_eq!(project.current().unwrap().text, "local draft 🌗");
        assert!(project.dirty());
        assert_eq!(
            fs::read_to_string(root.join("src/clock.rs")).unwrap(),
            "before"
        );
        project.save().unwrap();
        assert!(!project.dirty());
        assert_eq!(
            fs::read_to_string(root.join("src/clock.rs")).unwrap(),
            "local draft 🌗"
        );
    }

    #[test]
    fn newer_disk_version_blocks_save_and_preserves_both() {
        let root = fixture();
        let mut project = Project::open(&root).unwrap();
        project.select("README.md").unwrap();
        project.edit("draft".into());
        fs::write(root.join("README.md"), "external").unwrap();
        assert!(project.save().is_err());
        assert_eq!(project.current().unwrap().text, "draft");
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "external"
        );
    }

    #[test]
    fn save_reaches_unsaved_edits_behind_another_pane() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        assert!(!p.saves_file());
        p.select("README.md").unwrap();
        p.dock = Some(Dock::Editor);
        assert!(p.saves_file());
        for dock in [Some(Dock::Changes), Some(Dock::Files), None] {
            p.dock = dock;
            assert!(!p.saves_file(), "nothing to save in the file");
            p.edit("draft".into());
            assert!(p.saves_file());
            p.save().unwrap();
            assert_eq!(fs::read_to_string(root.join("README.md")).unwrap(), "draft");
            assert!(!p.saves_file());
            p.edit("later".into());
            p.save().unwrap();
        }
    }

    #[test]
    fn restricts_selection_to_listed_text_files() {
        let root = fixture();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("README.md"), root.join("alias")).unwrap();
        fs::write(root.join("binary"), [0, 255]).unwrap();
        fs::write(root.join(".env"), "fixture").unwrap();
        let mut project = Project::open(&root).unwrap();
        for name in ["../clock", "alias", "binary", ".env"] {
            assert!(project.select(name).is_err());
        }
    }
}

#[cfg(test)]
pub(crate) struct Fixture(std::path::PathBuf);
#[cfg(test)]
impl std::ops::Deref for Fixture {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
#[cfg(test)]
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Fixture {
    static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "axio-window-{}-{}",
        std::process::id(),
        ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir(&path).unwrap();
    let root = Fixture(path);
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("README.md"), "read me").unwrap();
    std::fs::write(root.join("src/clock.rs"), "before").unwrap();
    root
}

#[cfg(test)]
#[test]
fn independent_edits_keep_middle_lines_once() {
    let review = diff(
        "one\n+ literal\ntwo\n雪\nlast\n",
        "new\n+ literal\ntwo\n雪\nend\n",
    );
    assert_eq!(review.text, "one\nnew\n+ literal\ntwo\n雪\nlast\nend\n");
    assert_eq!(review.marks, b"-+   -+");
}

#[cfg(test)]
#[test]
fn diff_keeps_unchanged_suffix_and_reports_added_lines() {
    let review = diff("one\ntwo\nthree\n", "one\n2\n2b\nthree\n");
    assert_eq!(review.text, "one\ntwo\n2\n2b\nthree\n");
    assert_eq!(review.marks, b" -++ ");
}

#[cfg(test)]
#[test]
fn review_keeps_line_endings_and_marks_missing_newlines_outside_the_source() {
    let review = diff("a\r\nb\rc\u{2028}d\u{85}old", "a\r\nb\rc\u{2028}d\u{85}new");
    assert_eq!(review.text, "a\r\nb\rc\u{2028}d\u{85}old\nnew");
    assert_eq!(&review.marks[..4], b"    ");
    assert_eq!(&review.marks[4..], [b'-' | NO_EOL, b'+' | NO_EOL]);
    assert_eq!(diff("", "\n").marks, b"+");
    assert_eq!(diff("x", "").marks, [b'-' | NO_EOL]);
    assert!(diff("", "").marks.is_empty());
    let review = diff("x\n- item", "x\n- item");
    assert_eq!(review.text, "x\n- item");
    assert_eq!(review.marks, [b' ', b' ' | NO_EOL]);
}

#[cfg(test)]
#[test]
fn saving_drafts_never_clobbers_existing_files_or_writes_binary_text() {
    let root = fixture();
    let path = root.join("Notes.md");
    assert!(save_copy(&path, "hello\0tail").is_err());
    assert!(!path.exists());
    save_copy(&path, "first 🌙").unwrap();
    assert!(save_copy(&path, "second").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "first 🌙");
    #[cfg(unix)]
    assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
}

#[cfg(test)]
#[test]
fn browsing_nested_folders_keeps_siblings_open_without_touching_drafts() {
    let root = fixture();
    fs::create_dir(root.join("docs")).unwrap();
    fs::write(root.join("docs/tide.md"), "low").unwrap();
    fs::create_dir(root.join("src/nested")).unwrap();
    fs::write(root.join("src/nested/day.rs"), "sky").unwrap();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("draft".into());
    p.browse(Path::new("docs")).unwrap();
    p.browse(Path::new("src/nested")).unwrap();
    let names = |p: &Project| {
        p.files
            .entries
            .iter()
            .map(|e| e.0.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&p),
        [
            "docs",
            "docs/tide.md",
            "src",
            "src/nested",
            "src/nested/day.rs",
            "src/clock.rs",
            "README.md"
        ]
    );
    fs::remove_file(root.join("docs/tide.md")).unwrap();
    fs::write(root.join("docs/夜.md"), "night").unwrap();
    p.browse(Path::new("")).unwrap();
    assert_eq!(names(&p)[1], "docs/夜.md");
    assert_eq!(p.current().unwrap().text, "draft");
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
}

#[cfg(test)]
#[test]
fn detects_external_deletion_and_retains_unsaved_file_for_recovery() {
    let root = fixture();
    let mut project = Project::open(&root).unwrap();
    project.select("README.md").unwrap();
    project.edit("pending".into());
    fs::remove_file(root.join("README.md")).unwrap();
    project.browse(Path::new("")).unwrap();
    assert!(project.save().is_err());
    assert!(!root.join("README.md").exists());
    project.active = None;
    project.select("README.md").unwrap();
    assert_eq!(project.current().unwrap().text, "pending");
}

#[cfg(test)]
#[test]
fn missing_file_resolution_never_overwrites_a_returning_file_or_discards_other_tabs() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("also pending".into());
    p.select("src/clock.rs").unwrap();
    p.edit("editing".into());
    let path = root.join("src/clock.rs");
    fs::remove_file(&path).unwrap();
    assert!(p.save_all().is_err());
    p.check_disk();
    assert!(p.close_file().is_err());
    fs::write(&path, "returned").unwrap();
    assert!(p.recreate_file().is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "returned");
    assert_eq!(p.current().unwrap().text, "editing");
    fs::remove_file(&path).unwrap();
    p.check_disk();
    p.recreate_file().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "editing");
    assert!(!p.current().unwrap().dirty());
    p.edit("another edit".into());
    fs::remove_file(&path).unwrap();
    p.check_disk();
    p.discard_unavailable().unwrap();
    assert_eq!(p.current().unwrap().text, "also pending");
    assert!(p.discard_unavailable().is_err());
    assert_eq!(p.save_all().unwrap(), 1);
    assert!(!path.exists());
}

#[cfg(test)]
#[test]
fn reloading_after_conflict_is_explicit_and_local_to_one_file() {
    let root = fixture();
    let mut project = Project::open(&root).unwrap();
    project.select("src/clock.rs").unwrap();
    project.edit("keep".to_owned());
    project.select("README.md").unwrap();
    project.edit("old draft".to_owned());
    fs::write(root.join("README.md"), "replacement").unwrap();
    assert!(project.save().is_err());
    project.select("README.md").unwrap();
    assert_eq!(project.current().unwrap().text, "old draft");
    project.reload().unwrap();
    assert_eq!(project.current().unwrap().text, "replacement");
    assert!(!project.current().unwrap().dirty());
    project.edit("retain on read failure".to_owned());
    fs::remove_file(root.join("README.md")).unwrap();
    assert!(project.reload().is_err());
    assert_eq!(project.current().unwrap().text, "retain on read failure");
    project.select("src/clock.rs").unwrap();
    assert_eq!(project.current().unwrap().text, "keep");
}

#[cfg(test)]
#[test]
fn moving_the_scratch_draft_into_a_project_never_overwrites_another_draft() {
    let mut scratch = Project::default();
    scratch.chat_mut().note = "question".into();
    let mut target = Project::default();
    target.chat_mut().note = "other".into();
    assert!(!target.take_draft(&mut scratch));
    assert_eq!(target.chat().note, "other");
    assert_eq!(scratch.chat().note, "question");
    target.chat_mut().note.clear();
    assert!(target.take_draft(&mut scratch));
    assert_eq!(target.chat().note, "question");
    assert!(scratch.chat().note.is_empty());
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
fn review_from_changes_is_scoped_to_a_dirty_buffer_and_preserves_disk() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("local".into());
    p.select("src/clock.rs").unwrap();
    assert!(!p.review_draft("src/clock.rs"));
    assert!(p.review_draft("README.md"));
    assert!(p.editing() && p.review);
    assert_eq!(p.current().unwrap().text, "local");
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
    assert!(!p.review_draft("../outside"));
}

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
        transcript: Some(vec![
            crate::saved::Part::Question("An early note".into()),
            crate::saved::Part::Reply("Only in a reply".into()),
            crate::saved::Part::Question(
                "A long introduction 🌊 into the details\nFind TOPAZ island".into(),
            ),
        ]),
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
fn replies_match_only_in_results_of_a_search_that_asked_for_them() {
    use crate::saved::{Page, Search, page};
    let results = |search: &Search| -> Page {
        let rows = r#"{"id":"open","first":"Reef","turns":1,"state":"ready","match":{"role":"reply","excerpt":"low tide"}}
{"id":"other","first":"Boat","turns":1,"state":"ready","match":{"role":"question","excerpt":"Is it low tide?"}}"#;
        page(rows, 0, Some(search)).unwrap()
    };
    let mut p = Project::default();
    p.chat_mut().title = "Reef".into();
    p.chat_mut().agent.session = Some("open".into());
    let mut answer = crate::agent::Answer::default();
    answer.prompt = "Where?".into();
    answer.text = "At low tide".into();
    p.chat_mut().agent.history.push(answer);

    // A question search leaves this window's replies out.
    let search = Search::questions("low tide");
    p.saved_matches = Some((search.clone(), results(&search)));
    assert!(p.matching("low tide", false).is_empty());
    assert!(p.saved_match("other", "low tide").is_none());

    let search = Search::messages("low tide");
    p.saved_matches = Some((search.clone(), results(&search)));
    assert_eq!(p.matching("Low tide", false), [0]);
    assert_eq!(
        p.message_match(p.chat(), "low tide").unwrap().summary(),
        "Reply: low tide"
    );
    let rows = p.visible_saved("low tide", false);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        p.saved_match(&rows[0].id, "low tide").unwrap().summary(),
        "You: Is it low tide?"
    );
    // Another phrase, an empty field and a plain listing show no excerpts.
    p.catalog = Some(
        page(
            r#"{"id":"other","first":"Boat","turns":1,"state":"ready"}"#,
            0,
            None,
        )
        .unwrap(),
    );
    for query in ["", "tide", "low tide "] {
        assert!(p.saved_match("other", query).is_none(), "{query:?}");
        assert!(p.message_match(p.chat(), query).is_none(), "{query:?}");
    }
    assert!(p.matching("tide", false).is_empty());

    p.reply_search = true;
    p.end_message_search();
    assert!(p.saved_matches.is_none() && !p.reply_search);
    assert!(p.matching("low tide", false).is_empty());
    let search = Search::questions("low tide");
    p.saved_matches = Some((search.clone(), results(&search)));
    p.end_message_search();
    assert!(p.saved_matches.is_some());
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
        transcript: Some(vec![
            Question("Where is the reef?".into()),
            Reply(reply.into()),
            Question("When is low tide?".into()),
        ]),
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
fn editor_refuses_an_outside_hard_link_on_open_and_reload() {
    let root = fixture();
    let outside = fixture();
    let mut project = Project::open(&root).unwrap();
    project.select("README.md").unwrap();
    fs::remove_file(root.join("README.md")).unwrap();
    fs::hard_link(outside.join("src/clock.rs"), root.join("README.md")).unwrap();
    assert!(project.reload().is_err());
    assert_eq!(project.current().unwrap().text, "read me");
    let mut fresh = Project::open(&root).unwrap();
    assert!(fresh.select("README.md").is_err());
    assert!(fresh.buffers.is_empty());
}
#[test]
fn project_io_rejects_ambiguous_windows_names_and_multiple_links() {
    for name in ["key:secret", "aux.txt", "COM1", "CoM3.sh", "abc.", "foo "] {
        assert!(!crate::disk::windows_name(name));
        #[cfg(windows)]
        assert!(!visible(&Path::new("src").join(name)));
    }
    assert!(crate::disk::windows_name("花.txt"));
    let dir = fixture();
    let file = dir.join("README.md");
    assert!(crate::disk::single(&file, &file.metadata().unwrap()));
    fs::hard_link(&file, dir.join("other")).unwrap();
    assert!(!crate::disk::single(&file, &file.metadata().unwrap()));
}
pub(super) fn relative_name(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[test]
fn new_file_opens_in_the_editor_without_writing_existing_drafts() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("unsaved".into());
    p.create_file("src/の Notes.rs").unwrap();
    assert_eq!(p.tabs, ["README.md", "src/の Notes.rs"]);
    assert!(p.editing() && p.current().unwrap().text.is_empty() && !p.current().unwrap().dirty());
    assert_eq!(p.buffers["README.md"].text, "unsaved");
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
    assert!(
        p.files
            .entries
            .iter()
            .any(|(name, _)| name == "src/の Notes.rs")
    );
    p.edit("first".into());
    p.save().unwrap();
    assert_eq!(
        fs::read_to_string(root.join("src/の Notes.rs")).unwrap(),
        "first"
    );
    fs::remove_file(root.join("src/の Notes.rs")).unwrap();
    assert!(p.create_file("src/の Notes.rs").is_err());
    assert!(!root.join("src/の Notes.rs").exists());
}

#[test]
fn new_file_rejects_existing_hidden_linked_missing_or_ambiguous_destinations() {
    let root = fixture();
    let outside = fixture();
    let mut p = Project::open(&root).unwrap();
    for name in [
        "",
        "   ",
        "README.md",
        "src//double",
        "nested/missing",
        "src/.hidden",
        "src/../escape",
        ".git/config",
        "/abs",
        "src/bad\nname",
        "C:/outside",
        "src/stream:target",
    ] {
        assert!(p.create_file(name).is_err(), "{name:?}");
        assert!(p.tabs.is_empty());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&*outside, root.join("alias")).unwrap();
        assert!(p.create_file("alias/escaped").is_err());
    }
    assert!(!outside.join("escaped").exists());
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
    assert!(!root.join("nested").exists());
    assert!(Project::default().create_file("without-a-project").is_err());
}

#[test]
fn older_saved_prompts_can_be_revealed_without_turning_replies_into_prompts() {
    use crate::saved::Part::*;
    let mut chat = Chat {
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

#[cfg(test)]
#[test]
fn a_returning_background_file_stops_blocking_close_only_when_readable() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    let path = root.join("README.md");
    fs::remove_file(&path).unwrap();
    p.check_disk();
    p.select("src/clock.rs").unwrap();
    assert!(p.has_unavailable_files());
    fs::write(&path, b"\xff").unwrap();
    assert!(p.has_unavailable_files());
    fs::write(&path, "read me").unwrap();
    assert!(!p.has_unavailable_files());
    assert_eq!(p.close_other_saved(), ["README.md"]);
}

#[cfg(test)]
#[test]
fn bulk_actions_check_every_draft_and_keep_the_active_tab() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("one".into());
    p.select("src/clock.rs").unwrap();
    p.edit("two".into());
    fs::write(root.join("src/clock.rs"), "external").unwrap();
    assert!(p.save_all().is_err());
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
    assert_eq!(p.current().unwrap().text, "two");
    assert!(p.current().unwrap().conflict.is_some());
    assert!(p.close_other_saved().is_empty());
    fs::write(root.join("src/clock.rs"), "before").unwrap();
    assert_eq!(p.save_all().unwrap(), 2);
    assert!(!p.dirty());
    assert_eq!(fs::read_to_string(root.join("README.md")).unwrap(), "one");
    assert_eq!(
        fs::read_to_string(root.join("src/clock.rs")).unwrap(),
        "two"
    );
    assert_eq!(p.close_other_saved(), ["README.md"]);
    assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
    assert_eq!(p.tabs, ["src/clock.rs"]);
    assert!(!p.buffers.contains_key("README.md"));
    assert_eq!(p.closed.last().unwrap().path, "README.md");
}

#[cfg(test)]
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

#[cfg(test)]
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

#[cfg(test)]
#[test]
fn combine_preserves_line_endings_and_rejects_overlapping_or_ambiguous_changes() {
    let base = "a\r\n🪸\r\nz";
    assert_eq!(
        combine(base, "A\r\n🪸\r\nz", "a\r\n🪸\r\nZ"),
        Some("A\r\n🪸\r\nZ".into())
    );
    assert_eq!(
        combine(base, "a\r\n🪸\r\nz\nmore", "🪸\r\nz"),
        Some("🪸\r\nz\nmore".into())
    );
    assert_eq!(combine(base, "A\r\n🪸\r\nz", "B\r\n🪸\r\nz"), None);
    assert_eq!(combine("a\nb", "a\nL\nb", "a\nD\nb"), None);
    assert_eq!(combine("a\nb\nc", "A\nb\nC", "a\nB\nc"), None);
    assert_eq!(combine("a\nb", "a\nb", "b"), None);
}

#[cfg(test)]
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

#[test]
fn every_new_chat_of_a_project_starts_with_the_model_chosen_there() {
    let chosen = crate::choice::Choice {
        model: Some("openai:gpt-tide".into()),
        reasoning: Some("low"),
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
    };
    p.restore(row("saved"), Vec::new());
    p.place_turn(Chat::default());
    assert_eq!(p.work.chats.len(), 4);
    for chat in &p.work.chats {
        assert_eq!(chat.agent.choice, chosen);
    }
}
