//! GPUI text surfaces shared by Linux and Windows. The owner keeps a handle
//! to the document so a command can snapshot a selection before changing focus.
mod model;
pub(crate) use model::filtered_matches;
mod pane;

use crate::markdown::{BOLD, Block, CODE, Kind};
use crate::pictures::Source;
use crate::transcript::{Events, Reading};
use gpui::{App, Entity, Focusable, Pixels, Window, px};
use model::Document;
use pane::Pane;
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
    task::{Poll, Waker},
};

/// Where the text of a draft starts, from the left edge of its view.
pub const TEXT_LEFT: f32 = 6.;

#[derive(Default)]
pub struct Signal<T>(RefCell<(Option<T>, Option<Waker>)>);
impl<T> Signal<T> {
    fn send(&self, value: T) {
        let mut state = self.0.borrow_mut();
        state.0 = Some(value);
        let w = state.1.take();
        drop(state);
        if let Some(w) = w {
            w.wake()
        }
    }
    pub async fn next(&self) -> T {
        std::future::poll_fn(|cx| {
            let mut state = self.0.borrow_mut();
            if let Some(value) = state.0.take() {
                Poll::Ready(value)
            } else {
                state.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await
    }
}

struct Span {
    prompt: bool,
    range: Range<usize>,
    style: u8,
    link: Option<String>,
}
#[derive(Default)]
struct State {
    focused: Cell<bool>,
    height: Cell<usize>,
    line: Cell<usize>,
    at_end: Cell<bool>,
    pressed: Cell<bool>,
    resume: Cell<bool>,
    // The turn whose question was just sent, or 0. The first is asked for and
    // the second is held at the top until its reply needs the room.
    sent: Cell<u64>,
    question: Cell<u64>,
    hold: Cell<bool>,
    searching: Cell<bool>,
    spans: RefCell<Vec<Span>>,
    copied: Cell<Option<(usize, usize)>>,
    clock: Cell<Option<usize>>,
    pause: Cell<Option<usize>>,
    thinking: Cell<bool>,
    elapsed: RefCell<Option<String>>,
    messages: RefCell<Vec<(Range<usize>, bool)>>,
    // Each turn of this window, and where its question starts.
    turns: RefCell<Vec<(u64, usize)>>,
    events: Rc<Events>,
    changes: Rc<Signal<bool>>,
    pictures: RefCell<Vec<Source>>,
}
impl State {
    fn mark_copy(&self, href: Option<&str>) {
        let mark = href.and_then(|link| {
            let spans = self.spans.borrow();
            let span = spans.iter().find(|s| s.link.as_deref() == Some(link))?;
            Some((span.range.start, span.range.end))
        });
        self.copied.set(mark);
    }

    fn selecting(&self, d: &Document) -> bool {
        self.pressed.get() || d.anchor != d.caret
    }

    fn chosen_since(&self, d: &Document, stamp: u64) -> bool {
        self.pressed.get() || (d.anchor != d.caret && d.selected_at != stamp)
    }

    fn follows(&self, d: &Document) -> bool {
        (self.at_end.get() || self.resume.get()) && !self.searching.get() && !self.selecting(d)
    }

    fn painted(&self, d: &Document, at_end: bool) {
        // Selection can outlive several paints of the growing reply. Remember
        // where it started, unless a scroll or a Find jump took precedence.
        let paused = self.resume.get() || (self.at_end.get() && self.selecting(d));
        self.resume.set(!at_end && !self.searching.get() && paused);
        self.at_end.set(at_end);
        if !self.pressed.get() {
            self.events.position(!at_end);
        }
    }

    fn released(&self) {
        if self.pressed.replace(false) {
            self.events.position(!self.at_end.get());
        }
    }

    fn scroll_away(&self) {
        self.sent.set(0);
        self.at_end.set(false);
        self.resume.set(false);
    }

    /// Holds the question of this turn, if the text has it.
    fn ask(&self, turn: u64) {
        self.question.set(turn);
        if self.question_at().is_none() {
            self.question.set(0);
        }
    }

    /// Where the question just sent starts in the text.
    fn question_at(&self) -> Option<usize> {
        let turns = self.turns.borrow();
        let sent = turns
            .iter()
            .find(|(turn, _)| *turn == self.question.get())?;
        Some(sent.1)
    }

    /// Lays the blocks out as one text and notes where each part of it is.
    fn read(&self, blocks: &[Block]) -> String {
        let mut text = String::new();
        let mut spans = vec![];
        let mut messages = vec![];
        let mut turns = vec![];
        self.clock.set(None);
        self.pause.set(None);
        for block in blocks {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            if block.kind == Kind::Code && block.href.is_none() && !block.label.is_empty() {
                text.push_str(&block.label);
                text.push('\n');
            }
            if let Some(href) = &block.href {
                text.push_str(&block.label);
                text.push(' ');
                let start = text.len();
                text.push_str("Copy code");
                spans.push(Span {
                    prompt: block.kind == Kind::Prompt,
                    range: start..text.len(),
                    style: 0,
                    link: Some(href.clone()),
                });
                text.push('\n');
            }
            let extra = match block.kind {
                Kind::Heading | Kind::Head | Kind::Label => BOLD,
                Kind::Code | Kind::Table => CODE,
                _ => 0,
            };
            let body = text.len();
            if block.turn != 0 {
                turns.push((block.turn, body));
            }
            for run in &block.runs {
                let start = text.len();
                if run.style == crate::markdown::LIVE {
                    if block.kind == Kind::Label {
                        self.pause.set(Some(start));
                    } else {
                        self.clock.set(Some(start));
                    }
                }
                text.push_str(run.display());
                spans.push(Span {
                    prompt: block.kind == Kind::Prompt,
                    range: start..text.len(),
                    style: run.style | extra,
                    link: run.href.clone(),
                });
            }
            if !matches!(block.kind, Kind::Head | Kind::Label | Kind::Rule) && body < text.len() {
                messages.push((body..text.len(), block.kind == Kind::Prompt));
            }
        }
        *self.messages.borrow_mut() = messages;
        *self.spans.borrow_mut() = spans;
        *self.turns.borrow_mut() = turns;
        // Messages can come above it and old turns go, itself included.
        self.ask(self.question.get());
        text
    }

    fn changed(&self, edited: bool) {
        if edited || self.changes.0.borrow().0.is_none() {
            self.changes.send(edited)
        }
    }
}

pub struct Editor {
    pub view: Entity<Pane>,
    pub raw: Rc<RefCell<Document>>,
    pub changes: Rc<Signal<bool>>,
    state: Rc<State>,
}
impl Editor {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let raw = Rc::new(RefCell::new(Document::default()));
        raw.borrow_mut().name = "Draft";
        let state = Rc::new(State::default());
        let view = Pane::new(raw.clone(), state.clone(), window, cx);
        Self {
            view,
            raw,
            changes: state.changes.clone(),
            state,
        }
    }
    /// The pictures that the user pasted since the last call.
    pub fn take_pictures(&self, _: &App) -> Vec<Source> {
        self.state.pictures.take()
    }
    pub fn text(&self) -> String {
        self.raw.borrow().text.clone()
    }
    pub fn focused(&self, w: &Window, cx: &App) -> bool {
        self.view.focus_handle(cx).is_focused(w)
    }
    pub fn focus_text(&self) {
        // Our caller has just moved GPUI focus. Focus events are delivered
        // later, but a prompt reuse in the same action needs its stamp now.
        self.state.focused.set(true);
        let mut d = self.raw.borrow_mut();
        if d.mode != 1 {
            d.reveal = true;
        }
    }
    pub fn set_prompts(&self, prompts: &[&str]) {
        self.raw.borrow_mut().prompts = prompts[prompts.len().saturating_sub(64)..]
            .iter()
            .map(|s| s.to_string())
            .collect();
    }
    pub fn prompt_height(&self) -> (Pixels, Pixels) {
        let line = match self.state.line.get() {
            0 => 20,
            n => n,
        };
        (
            px(self.state.height.get().max(line) as f32),
            px(line as f32),
        )
    }
    pub fn revision(&self) -> u64 {
        self.raw.borrow().revision
    }
    pub fn edit_lines(&self, revision: u64, edit: crate::project::lines::Edit) -> bool {
        let applied = self.raw.borrow_mut().edit_lines(revision, edit);
        if applied {
            self.state.changed(self.revision() != revision);
        }
        applied
    }
    pub fn combine(
        &self,
        text: &str,
        original: &str,
        disk: &str,
        at: crate::project::Selection,
    ) -> bool {
        let changed = self.raw.borrow_mut().combine(text, original, disk, at);
        if changed {
            self.state.changed(true);
        }
        changed
    }
    pub fn take_base(&self) -> Option<String> {
        self.raw.borrow_mut().pending_base.take()
    }
    pub fn mark_saved(&self) {
        self.raw.borrow_mut().mark_saved();
    }
    pub fn recover(&self, revision: u64, text: &str) -> bool {
        let mut d = self.raw.borrow_mut();
        if revision == 0
            || revision != d.revision
            || !d.editable()
            || d.field()
            || d.marked.is_some()
            || (d.mode != 1 && !d.text.is_empty())
            || text.is_empty()
            || text.contains('\0')
        {
            return false;
        }
        let end = d.text.len();
        d.select(0, end);
        d.insert(text);
        self.state.changed(true);
        true
    }
    pub fn selection(&self) -> Option<Range<usize>> {
        let d = self.raw.borrow();
        (d.marked.is_none() && !d.range().is_empty()).then(|| d.range())
    }
    pub fn prompt_range(&self) -> Option<Range<usize>> {
        let d = self.raw.borrow();
        // The scratchpad takes words as well as a prompt does.
        (matches!(d.mode, 0 | 3) && d.marked.is_none()).then(|| d.range())
    }
    /// Whether an input method still holds letters that can change.
    pub fn composing(&self) -> bool {
        self.raw.borrow().marked.is_some()
    }
    /// Whether the key that comes next may be the one that ended a word.
    pub fn ended_word(&self) -> bool {
        self.raw.borrow_mut().ends_word()
    }
    pub fn complete_path(&self, revision: u64, before: &str, value: &str) -> bool {
        let changed = self.raw.borrow_mut().complete_path(revision, before, value);
        if changed {
            self.state.changed(true);
        }
        changed
    }
    pub fn append_context(&self, text: &str) -> bool {
        let mut d = self.raw.borrow_mut();
        if d.mode != 3 || d.marked.is_some() || text.is_empty() {
            return false;
        }
        let end = d.text.len();
        d.select(end, end);
        d.insert(text);
        self.state.changed(true);
        true
    }
    pub fn draft_stamp(&self) -> u64 {
        let d = self.raw.borrow();
        if matches!(d.mode, 0 | 3) && d.marked.is_none() && self.state.focused.get() {
            d.stamp
        } else {
            0
        }
    }
    pub fn insert(&self, stamp: u64, words: &str) -> bool {
        if stamp == 0 || stamp != self.draft_stamp() || words.is_empty() || words.contains('\0') {
            return false;
        }
        self.raw.borrow_mut().insert(words);
        self.state.changed(true);
        true
    }
    pub fn line(&self) -> usize {
        self.raw.borrow().position().0
    }
    pub fn column(&self) -> usize {
        self.raw.borrow().position().1
    }
    pub fn jump(&self, line: usize) -> bool {
        self.raw.borrow_mut().jump(line)
    }
    pub fn jump_to(&self, line: usize, column: usize) -> bool {
        self.raw.borrow_mut().jump_to(line, column)
    }
    pub fn cursor(&self) -> usize {
        self.raw.borrow().cursor()
    }
    pub fn viewport(&self) -> Option<crate::project::position::Viewport> {
        let d = self.raw.borrow();
        if d.reveal {
            return None;
        }
        let (at, clipped) = d.top_row?;
        Some(crate::project::position::Viewport {
            at: d.text.get(..at)?.encode_utf16().count(),
            clipped: clipped as f64,
            left: d.left.into(),
        })
    }
    pub fn restore_viewport(&self, view: crate::project::position::Viewport) {
        let mut d = self.raw.borrow_mut();
        d.top_row = Some((model::utf8(&d.text, view.at), view.clipped as usize));
        d.left = view.left as f32;
        d.reveal = false;
    }
    pub fn location(&self) -> Option<crate::project::Selection> {
        let d = self.raw.borrow();
        (d.mode == 1 && d.marked.is_none()).then_some(crate::project::Selection {
            anchor: d.anchor,
            caret: d.caret,
        })
    }
    pub fn restore_location(&self, at: crate::project::Selection) -> bool {
        let mut d = self.raw.borrow_mut();
        if d.mode != 1
            || d.marked.is_some()
            || !d.text.is_char_boundary(at.anchor)
            || !d.text.is_char_boundary(at.caret)
        {
            return false;
        }
        d.select(at.anchor, at.caret);
        true
    }
    pub fn wrap(&self, wrap: bool) {
        let mut d = self.raw.borrow_mut();
        if d.unwrapped == wrap {
            d.unwrapped = !wrap;
            d.left = 0.;
            d.reveal = true;
        }
    }
    pub fn review(&self, review: crate::project::Review, cx: &mut App) {
        self.set(&review.text, (2, "Review edits"), 0, "", cx);
        self.raw.borrow_mut().review_marks = review.marks;
    }
    pub fn set(
        &self,
        text: &str,
        field: (i32, &'static str),
        cursor: usize,
        key: &str,
        _: &mut App,
    ) {
        self.raw.borrow_mut().load(key, field, text, cursor);
    }
    pub fn forget(&self, key: &str) {
        self.raw.borrow_mut().forget(key)
    }
    pub fn rename(&self, key: &str, next: &str) {
        self.raw.borrow_mut().rename(key, next)
    }
    pub fn select_all(&self) {
        let len = self.raw.borrow().text.len();
        self.raw.borrow_mut().select(0, len);
    }
}

pub struct Transcript {
    pub view: Entity<Pane>,
    pub raw: Rc<RefCell<Document>>,
    pub events: Rc<Events>,
    state: Rc<State>,
}
impl Transcript {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let Editor {
            view, raw, state, ..
        } = Editor::new(window, cx);
        {
            let mut d = raw.borrow_mut();
            (d.mode, d.name) = (13, "Conversation");
        }
        Self {
            view,
            raw,
            events: state.events.clone(),
            state,
        }
    }
    pub fn focused(&self, w: &Window, cx: &App) -> bool {
        self.view.focus_handle(cx).is_focused(w)
    }
    pub fn set(&self, key: &str, blocks: &[Block]) {
        let text = self.state.read(blocks);
        let mut d = self.raw.borrow_mut();
        let switched = d.key != key;
        let hold = self.state.hold.take() && !switched;
        if hold {
            // The next paint finds out whether the end is still on screen.
            self.state.scroll_away();
        }
        if switched {
            self.state.sent.set(0);
            self.state.question.set(0);
            d.key = key.to_owned();
            d.select(0, 0);
            d.scroll = usize::MAX;
            self.state.pressed.set(false);
            self.state.resume.set(false);
            self.state.at_end.set(true);
        }
        if switched || d.text != text {
            d.top_row = None;
            d.text = text;
            d.revision += 1;
            let clamp = |i: usize| d.text.floor_char_boundary(i.min(d.text.len()));
            let (a, b) = (clamp(d.anchor), clamp(d.caret));
            d.anchor = a;
            d.caret = b;
            if self.state.follows(&d) {
                d.reveal = false;
            }
        }
    }
    pub fn reading(&self) -> Option<Reading> {
        let d = self.raw.borrow();
        // A collapsed drag anchor is not a saved selection. Restoring an
        // empty selection here would restart the drag at byte zero.
        if self.state.follows(&d) || (self.state.pressed.get() && d.anchor == d.caret) {
            return None;
        }
        let (at, dy) = d.top_row?;
        Some(Reading::new(&d.text, at, dy as f64, d.anchor, d.caret))
    }
    pub fn restore(&self, place: &Reading) {
        let mut d = self.raw.borrow_mut();
        let (anchor, caret) = place.selection(&d.text).unwrap_or_default();
        d.anchor = anchor;
        d.caret = caret;
        d.top_row = place.row(&d.text).map(|(at, dy)| (at, dy as usize));
        if d.top_row.is_some() {
            // A switch restores a saved position. Within a live reply the
            // same restore also keeps a selection across a changed heading.
            if self.state.selecting(&d) && self.state.at_end.get() && d.scroll != usize::MAX {
                self.state.resume.set(true);
            }
            self.state.at_end.set(false);
            if d.scroll == usize::MAX {
                d.scroll = 0;
            }
            // An explicit Find jump may still be waiting for its first paint.
            d.reveal &= anchor != caret;
        }
    }
    pub fn searching(&self, yes: bool) {
        self.state.searching.set(yes)
    }
    pub fn find_message(&self, query: &str, ordinal: usize) -> (usize, usize) {
        let mut d = self.raw.borrow_mut();
        let mut count = 0;
        let mut current = 0;
        let selection = d.range();
        let mut choice = None;
        for (range, prompt) in self.state.messages.borrow().iter() {
            for hit in model::matches(&d.text[range.clone()], query) {
                count += 1;
                let hit = (range.start + hit.start)..(range.start + hit.end);
                if ordinal == 0 && hit == selection {
                    current = count;
                } else if ordinal == count || (ordinal == usize::MAX && *prompt && choice.is_none())
                {
                    current = count;
                    choice = Some(hit);
                }
            }
        }
        if let Some(hit) = choice {
            d.select(hit.start, hit.end);
        }
        (count, current)
    }
    pub fn find_prompt(&self, query: &str) -> (usize, usize) {
        let mut d = self.raw.borrow_mut();
        let hits = model::matches(&d.text, query);
        let spans = self.state.spans.borrow();
        let mut prompts = spans.iter().filter(|s| s.prompt).peekable();
        for (n, hit) in hits.iter().enumerate() {
            while prompts.peek().is_some_and(|s| s.range.end <= hit.start) {
                prompts.next();
            }
            if prompts
                .peek()
                .is_some_and(|s| s.range.start <= hit.start && hit.end <= s.range.end)
            {
                d.select(hit.start, hit.end);
                return (hits.len(), n + 1);
            }
        }
        (hits.len(), 0)
    }
    /// Keeps the rows on screen where they are at the next change, which opens
    /// or closes something in view.
    pub fn hold(&self) {
        self.state.hold.set(true)
    }
    /// Whether the reader only waits for what comes next.
    pub fn following(&self) -> bool {
        let d = self.raw.borrow();
        self.state.follows(&d)
    }
    pub fn follow(&self, sent: u64) {
        self.state.sent.set(sent);
        self.state.resume.set(false);
        self.state.at_end.set(true);
        let mut d = self.raw.borrow_mut();
        d.top_row = None;
        d.select(0, 0);
    }
    pub fn selection_stamp(&self) -> u64 {
        self.raw.borrow().selected_at
    }
    pub fn chosen_since(&self, stamp: u64) -> bool {
        self.state.chosen_since(&self.raw.borrow(), stamp)
    }
    pub fn start(&self) {
        self.state.scroll_away();
        self.state.question.set(0);
        let mut d = self.raw.borrow_mut();
        d.select(0, 0);
        d.top_row = None;
        d.scroll = 0;
        d.reveal = false;
    }
    pub fn time(&self, time: Option<String>, thinking: bool) {
        *self.state.elapsed.borrow_mut() = time;
        self.state.thinking.set(thinking);
    }
    pub fn copied(&self, href: Option<&str>) {
        self.state.mark_copy(href);
    }
    pub fn latest(&self) {
        self.follow(0);
        self.state.question.set(0);
        let mut d = self.raw.borrow_mut();
        d.scroll = usize::MAX;
        d.reveal = false;
    }
    pub fn step(&self, forward: bool) -> bool {
        let mut d = self.raw.borrow_mut();
        let r = d.range();
        let spans = self.state.spans.borrow();
        let mut links = spans.iter().filter(|s| s.link.is_some());
        let next = if forward {
            links.find(|s| s.range.start >= r.end)
        } else {
            links.rfind(|s| s.range.end <= r.start)
        };
        if let Some(s) = next {
            d.select(s.range.start, s.range.end);
            true
        } else {
            false
        }
    }
    pub fn enter(&self, forward: bool) {
        let i = if forward {
            0
        } else {
            self.raw.borrow().text.len()
        };
        self.raw.borrow_mut().select(i, i);
        self.step(forward);
    }
    /// Unselects a link, which Return would follow. Tab finds it again.
    pub fn leave_link(&self) {
        let mut d = self.raw.borrow_mut();
        let selected = d.range();
        let spans = self.state.spans.borrow();
        if spans
            .iter()
            .any(|s| s.link.is_some() && s.range == selected)
        {
            let reveal = d.reveal;
            d.select(selected.start, selected.start);
            d.reveal = reveal;
        }
    }
    pub fn activate(&self) -> bool {
        let range = self.raw.borrow().range();
        if let Some(url) = self
            .state
            .spans
            .borrow()
            .iter()
            .find(|s| s.range == range)
            .and_then(|s| s.link.clone())
        {
            self.events.link(url);
            true
        } else {
            false
        }
    }
}

pub fn message_count(text: &str, query: &str) -> usize {
    model::matches(text, query).len()
}

pub fn matching_lines(
    text: &str,
    query: &str,
    out: &mut [usize],
    options: crate::find::Options,
) -> usize {
    let mut offset = 0;
    let mut cursor = 0;
    let mut count = 0;
    for range in model::lines(text) {
        if count == out.len() {
            break;
        }
        if let Some(hit) = model::filtered_matches(&text[range.clone()], query, options).first() {
            let start = range.start + hit.start;
            offset += text[cursor..start].encode_utf16().count();
            cursor = start;
            out[count] = offset;
            count += 1;
        }
    }
    count
}

#[test]
fn pressing_or_selecting_pauses_following_until_release_unless_scrolled() {
    let state = State::default();
    let mut d = Document::default();
    state.at_end.set(true);
    state.pressed.set(true);
    assert!(!state.follows(&d));
    state.painted(&d, false);
    assert_eq!(state.events.latest(), None);
    state.released();
    assert_eq!(state.events.latest(), Some(false));
    d.select(3, 1);
    assert!(!state.follows(&d));
    state.painted(&d, false);
    d.select(1, 1);
    state.painted(&d, false);
    assert!(state.follows(&d));
    state.pressed.set(true);
    state.scroll_away();
    state.painted(&d, false);
    state.pressed.set(false);
    assert!(!state.follows(&d));
    state.painted(&d, true);
    state.searching.set(true);
    assert!(!state.follows(&d));
}

#[test]
fn only_the_pressed_copy_link_changes_and_its_text_range_stays_put() {
    let state = State::default();
    let link = |range, href: &str| Span {
        prompt: false,
        range,
        style: 0,
        link: Some(href.to_owned()),
    };
    state.spans.replace(vec![
        link(0..4, "axio:copy/0"),
        link(7..16, "axio:code/0/0"),
        link(19..28, "axio:code/0/1"),
    ]);
    state.mark_copy(Some("axio:code/0/1"));
    assert_eq!(state.copied.get(), Some((19, 28)));
    state.mark_copy(Some("axio:copy/0"));
    assert_eq!(state.copied.get(), Some((0, 4)));
    state.mark_copy(None);
    assert_eq!(state.copied.get(), None);
    assert_eq!(state.spans.borrow()[2].range, 19..28);
}

#[test]
fn a_selection_after_a_click_takes_priority_over_its_result() {
    let state = State::default();
    let mut d = Document::default();
    d.select(2, 5);
    let click = d.selected_at;
    assert!(!state.chosen_since(&d, click));
    // Moving focus to the message box invalidates the draft stamp.
    d.stamp += 1;
    assert!(!state.chosen_since(&d, click));
    d.select(4, 1);
    assert!(state.chosen_since(&d, click));
    d.select(1, 1);
    assert!(!state.chosen_since(&d, click));
    state.pressed.set(true);
    assert!(state.chosen_since(&d, click));
}

#[test]
fn a_sent_question_is_found_again_by_its_turn() {
    use crate::markdown::Run;
    let state = State::default();
    let asked = |turn, text: &str| Block {
        turn,
        ..Block::new(Kind::Prompt, vec![Run::new(text, 0)])
    };
    let said = |text: &str| Block::new(Kind::Paragraph, vec![Run::new(text, 0)]);
    let held = |blocks: &[Block]| {
        let text = state.read(blocks);
        let at = state.question_at()?;
        text[at..].lines().next().map(str::to_owned)
    };
    let first = [asked(7, "How high?"), said("Two metres.")];
    let sent = [asked(8, "How deep?"), said("Four")];
    assert_eq!(held(&[&first[..], &sent].concat()), None);
    state.ask(9);
    assert_eq!(state.question_at(), None, "its turn is not in the text");
    state.ask(8);
    let deep = Some("How deep?".to_owned());
    // A longer reply above moves it, and a queued message comes below.
    let more = [asked(7, "How high?"), said("Two metres and a half.")];
    let queued = [asked(9, "And at noon?")];
    assert_eq!(held(&[&more[..], &sent, &queued].concat()), deep);
    // Messages from before this window belong to no turn of it.
    let saved = [asked(0, "How deep?"), said("Three."), asked(0, "Where?")];
    assert_eq!(held(&[&saved[..], &more, &sent].concat()), deep);
    // The oldest turn makes room for a new one.
    assert_eq!(held(&[&sent[..], &queued].concat()), deep);
    // Once it is gone it is not held again.
    assert_eq!(held(&queued), None);
    assert_eq!(held(&sent), None);
}
