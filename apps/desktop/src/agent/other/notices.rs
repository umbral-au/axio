//! What stays beside the reply when an agent keeps sending diagnostics.

use super::{FEW_LINES, Other};

impl Other {
    pub(super) fn reported(&mut self, notice: String) {
        // Earlier records did not yet mark the summary as Axio's own.
        if self.notices.len() < FEW_LINES || notice == axio_protocol::event::MORE_WARNINGS {
            self.told(notice);
        }
    }

    // Repeated diagnostics must leave room for what Axio declined or
    // stopped. Keep the record bounded even if the same problem recurs.
    pub(super) fn told(&mut self, notice: String) {
        if notice.is_empty() || self.notices.last() == Some(&notice) {
            return;
        }
        if self.notices.len() >= FEW_LINES && self.notices.contains(&notice) {
            return;
        }
        if self.notices.len() >= 2 * FEW_LINES {
            self.notices.remove(0);
        }
        self.notices.push(notice);
    }
}
