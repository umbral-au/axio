//! Which chats came to need the user since the last look, and what a
//! notification says about them. It reads no clock and calls no system.
use super::{KINDS, Kind};
use crate::project::Chat;
use std::collections::{BTreeSet, VecDeque};
use std::time::{Duration, Instant};

/// How long the first piece of news waits for others to share a notification.
pub const GATHER: Duration = Duration::from_secs(2);
// Of those that are not up any more. A click on an older one opens Activity.
const REMEMBERED: usize = 32;

/// What a chat wants the user for. One question, or one turn's end, is always
/// the same news.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct News {
    pub turn: u64,
    pub kind: Kind,
    /// The number of the question, or 0.
    pub request: u64,
}

/// One chat as it is now. It holds no word of the chat, so none can reach a
/// notification, which can lie on a locked screen.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub turn: u64,
    pub news: Option<News>,
    pub unseen: bool,
    /// In the window in front, with nothing over it.
    pub visible: bool,
    /// Archived, or so before this window followed the turn.
    pub silent: bool,
}

impl Look {
    /// Nothing for a chat without a turn in this window.
    pub fn new(chat: &Chat, visible: bool) -> Option<Self> {
        let agent = &chat.agent;
        let turn = Some(agent.latest_id).filter(|turn| *turn != 0)?;
        let news = |kind, request| News {
            turn,
            kind,
            request,
        };
        let ended = agent.history.last().filter(|_| !agent.running());
        let news = match agent.pending_review() {
            Some((_, review)) => Some(news(Kind::Needs, review.request)),
            None => ended.and_then(|answer| match answer.label() {
                "Failed" | "Errors" | "Blocked" => Some(news(Kind::Failed, 0)),
                "Done" => Some(news(Kind::Done, 0)),
                _ => None,
            }),
        }
        .filter(|_| !agent.stopped());
        let stood = news.is_some_and(|news| {
            let request = (news.kind == Kind::Needs).then_some(news.request);
            agent.stood(request)
        });
        Some(Self {
            turn,
            news,
            unseen: news.is_some_and(|news| news.kind == Kind::Needs || chat.unread),
            visible,
            silent: stood || chat.archived,
        })
    }

    fn waits(&self) -> bool {
        self.unseen && !self.visible && !self.silent
    }
}

fn says(kind: Kind, count: usize) -> String {
    let (one, more) = match kind {
        Kind::Needs => ("needs you", "need you"),
        Kind::Failed => ("failed", "failed"),
        Kind::Done => ("is done", "are done"),
    };
    match count {
        1 => format!("An agent {one}"),
        _ => format!("{count} agents {more}"),
    }
}

fn words(news: &[News]) -> (String, String) {
    let count = |kind| news.iter().filter(|news| news.kind == kind).count();
    let mut said = KINDS
        .into_iter()
        .map(|kind| (kind, count(kind)))
        .filter(|(_, count)| *count > 0)
        .map(|(kind, count)| says(kind, count));
    let title = said.next().unwrap_or_default();
    let rest: String = said.map(|said| format!("{said}. ")).collect();
    let body = match news {
        [one] => match one.kind {
            Kind::Needs => "It waits for your answer.",
            Kind::Failed => "Open the chat to see why.",
            Kind::Done => "Open the chat to see the result.",
        },
        _ if rest.is_empty() => "Open Axio to see them.",
        _ => rest.trim_end(),
    };
    (title, body.to_owned())
}

/// What to do about notifications.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Step {
    Show {
        tag: String,
        title: String,
        body: String,
    },
    TakeAway(String),
}

struct Shown {
    tag: String,
    news: Vec<News>,
    up: bool,
}

pub struct Watch {
    // Sets this window's notifications apart from those of an earlier one.
    name: String,
    count: u64,
    // All that was so at any look, told or not. Nothing before the first one.
    known: Option<BTreeSet<News>>,
    due: Vec<News>,
    since: Option<Instant>,
    shown: VecDeque<Shown>,
}

impl Watch {
    pub fn new(name: String) -> Self {
        Self {
            name,
            count: 0,
            known: None,
            due: Vec::new(),
            since: None,
            shown: VecDeque::new(),
        }
    }

    /// Lets the first look tell what is not from before the start.
    pub fn expect(&mut self) {
        self.known = Some(BTreeSet::new());
    }

    /// Nobody looks for a while. Returns what is up.
    pub fn pause(&mut self) -> Vec<String> {
        self.known = None;
        self.due.clear();
        self.since = None;
        let up = self.shown.iter_mut().filter(|shown| shown.up);
        up.map(|shown| {
            shown.up = false;
            shown.tag.clone()
        })
        .collect()
    }

    pub fn look(
        &mut self,
        now: Instant,
        looks: &[Look],
        tells: impl Fn(Kind) -> bool,
    ) -> Vec<Step> {
        let first = self.known.is_none();
        let known = self.known.get_or_insert_default();
        known.retain(|news| looks.iter().any(|look| look.turn == news.turn));
        for look in looks {
            let Some(news) = look.news else { continue };
            if known.insert(news) && !first && look.waits() && tells(news.kind) {
                self.due.push(news);
                self.since.get_or_insert(now);
            }
        }
        let still = |news: &News| {
            let mut now = looks.iter().filter(|look| look.waits());
            tells(news.kind) && now.any(|look| look.news == Some(*news))
        };
        let mut steps = Vec::new();
        for shown in self.shown.iter_mut().filter(|shown| shown.up) {
            // One for several says too much as soon as one of them is over.
            if !shown.news.iter().all(still) {
                shown.up = false;
                steps.push(Step::TakeAway(shown.tag.clone()));
            }
        }
        self.due.retain(still);
        if self.due.is_empty() {
            self.since = None;
        }
        if self.since.is_some_and(|since| now - since >= GATHER) {
            self.since = None;
            let news = std::mem::take(&mut self.due);
            let (title, body) = words(&news);
            self.count += 1;
            let tag = format!("{}-{}", self.name, self.count);
            self.shown.push_back(Shown {
                tag: tag.clone(),
                news,
                up: true,
            });
            // What is up goes once its news is over, so there is never more
            // of that than there are chats.
            if self.shown.iter().filter(|shown| !shown.up).count() > REMEMBERED {
                let oldest = self.shown.iter().position(|shown| !shown.up);
                oldest.and_then(|oldest| self.shown.remove(oldest));
            }
            steps.push(Step::Show { tag, title, body });
        }
        steps
    }

    /// Whether news waits for its notification.
    pub fn gathers(&self) -> bool {
        self.since.is_some()
    }

    /// The turn whose chat a click opens. Without one it opens Activity.
    pub fn follow(&mut self, tag: &str, looks: &[Look]) -> Option<u64> {
        let shown = self.shown.iter_mut().find(|shown| shown.tag == tag)?;
        // The system removes one that was clicked.
        shown.up = false;
        let [news] = shown.news[..] else {
            return None;
        };
        // Opening an archived chat would bring it back.
        let same = |look: &Look| look.news == Some(news) && !look.silent;
        let same = looks.iter().any(same);
        same.then_some(news.turn)
    }

    /// Takes away all that is up, before Axio closes.
    pub fn clear(&mut self) -> Vec<String> {
        let up = self.shown.drain(..).filter(|shown| shown.up);
        up.map(|shown| shown.tag).collect()
    }
}
