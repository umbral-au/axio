//! The conversation reports links and changes at the bottom edge to its window.
use std::{
    cell::{Cell, RefCell},
    task::{Poll, Waker},
};

// The strip masks the lower edge. Never leave fewer than two lines to read.
pub fn latest_strip(height: f32, scale: f32) -> usize {
    if height >= 32. + 40. * scale { 32 } else { 0 }
}

#[derive(Default)]
pub struct Events {
    pending: RefCell<(Option<Vec<String>>, Option<Waker>)>,
    question: Cell<Option<(u64, u64)>>,
    above: Cell<bool>,
    new: Cell<bool>,
    reply: Cell<(u64, usize)>,
}

impl Events {
    fn wake(&self, link: Option<String>) {
        let mut state = self.pending.borrow_mut();
        let links = state.0.get_or_insert_default();
        if let Some(link) = link {
            links.push(link);
        }
        let wake = state.1.take();
        drop(state);
        if let Some(wake) = wake {
            wake.wake();
        }
    }
    pub fn link(&self, href: String) {
        self.wake(Some(href));
    }
    pub async fn next(&self) -> Vec<String> {
        std::future::poll_fn(|cx| {
            let mut state = self.pending.borrow_mut();
            if let Some(links) = state.0.take() {
                Poll::Ready(links)
            } else {
                state.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await
    }

    // Commands covers the card and stops its reading time. Keep its
    // visibility for navigation separate from any permission to answer.
    pub fn question(&self, request: Option<(u64, u64)>, shown: bool) {
        self.question.set(request.filter(|_| shown));
    }

    pub fn covers_question(&self, request: Option<(u64, u64)>) -> bool {
        request.is_some() && request == self.question.get()
    }

    pub fn new_turn(&self, turn: u64) -> bool {
        turn != 0 && self.reply.get().0 != turn
    }

    pub fn reply(&self, same_page: bool, turn: u64, text: &str) {
        let bytes = text.trim_end().len();
        let before = self.reply.replace((turn, bytes));
        if !same_page {
            self.above.set(false);
            self.new.set(false);
        } else if bytes > 0 && (turn != before.0 || bytes > before.1) {
            self.new.set(true);
        }
    }

    pub fn position(&self, above: bool) {
        if !above {
            self.new.set(false);
        }
        if self.above.replace(above) != above {
            self.wake(None);
        }
    }

    pub fn latest(&self) -> Option<bool> {
        self.above.get().then(|| self.new.get())
    }
}

#[test]
fn latest_tracks_words_below_and_never_carries_over_to_another_chat() {
    let events = Events::default();
    events.reply(false, 2, "The tide");
    events.position(false);
    assert_eq!(events.latest(), None);
    events.position(true);
    events.reply(true, 2, "The tide");
    assert_eq!(events.latest(), Some(false));
    events.reply(true, 2, "The tide rises");
    assert_eq!(events.latest(), Some(true));
    events.position(false);
    events.position(true);
    assert_eq!(events.latest(), Some(false));
    events.reply(true, 3, "A");
    assert_eq!(events.latest(), Some(true));
    events.reply(false, 8, "Another chat");
    assert_eq!(events.latest(), None);
    events.position(true);
    assert_eq!(events.latest(), Some(false));
}

#[test]
fn only_a_fresh_turn_can_start_a_screen() {
    let events = Events::default();
    events.reply(false, 40, "A previous turn");
    assert!(!events.new_turn(0));
    assert!(!events.new_turn(40));
    assert!(events.new_turn(41));
    events.reply(true, 41, "");
    assert!(!events.new_turn(41));
}

#[test]
fn blank_lines_do_not_announce_new_words() {
    let events = Events::default();
    events.reply(false, 1, "The tide");
    events.position(true);
    events.reply(true, 1, "The tide\n  \n");
    assert_eq!(events.latest(), Some(false));
    events.reply(true, 2, "\t ");
    assert_eq!(events.latest(), Some(false));
}

#[test]
fn latest_leaves_two_lines_even_with_large_text() {
    assert_eq!(latest_strip(44., 1.), 0);
    assert_eq!(latest_strip(71., 1.), 0);
    assert_eq!(latest_strip(72., 1.), 32);
    assert_eq!(latest_strip(91., 1.5), 0);
    assert_eq!(latest_strip(92., 1.5), 32);
}

#[test]
fn latest_respects_the_request_behind_commands() {
    let events = Events::default();
    events.question(Some((18, 2)), true);
    assert!(events.covers_question(Some((18, 2))));
    assert!(!events.covers_question(Some((18, 3))));
    assert!(!events.covers_question(None));
    events.question(Some((18, 2)), false);
    assert!(!events.covers_question(Some((18, 2))));
}
