//! The page of saved messages that a chat shows above the turns of this
//! window, without what stands below it.
//!
//! A turn that came back from its folder is also in the saved chat. The page
//! names the turn of each part by that folder, as the turn's prompt does in
//! the chat's log, so the two are matched by name. Text proves nothing: the
//! same question can come from two windows, and a message may never have left.
use super::Chat;
use crate::saved::{Part, Transcript};
use std::collections::{HashMap, HashSet};

impl Chat {
    /// Puts a page of saved messages above the turns of this window.
    pub fn put_page(&mut self, page: Transcript) {
        self.transcript = Some(page.parts);
        self.saved_turns = page.turns;
        self.saved_cursor = Some(page.cursor);
        self.saved_recall = page.recall;
        self.earlier_parts = 0;
    }

    /// The saved messages to show, each with its place on the page.
    pub fn saved_parts(&self) -> impl Iterator<Item = (usize, &Part)> {
        let below = self.below();
        let parts = self.transcript.iter().flatten().enumerate();
        parts.filter(move |(at, _)| !self.stands_below(*at, &below))
    }

    pub(super) fn stands_below(&self, part: usize, below: &HashSet<&str>) -> bool {
        let turn = self.saved_turns.get(part).and_then(Option::as_deref);
        turn.is_some_and(|turn| below.contains(turn))
    }

    /// The turns that stand whole in this window, which every page leaves
    /// out. In doubt a turn is not among them and stands twice, as a message
    /// that nobody sees is worse. So a name that two of them have is none.
    pub fn below(&self) -> HashSet<&str> {
        let turns = &self.agent.history;
        let mut named: HashMap<&str, usize> = HashMap::new();
        for turn in turns {
            *named.entry(&turn.run).or_default() += 1;
        }
        let whole = turns.iter().filter(|turn| turn.whole());
        let names = whole.map(|turn| turn.run.as_str());
        names.filter(|run| named[run] == 1).collect()
    }
}

#[cfg(test)]
mod tests;
