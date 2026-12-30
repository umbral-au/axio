//! The details of finished calls, which Ctrl+O opens.

use axio_term::{KeyCode, Notice, Outcome};

use super::pickers::Picker;
use super::{Session, palette};

/// The finished activity rows whose details Ctrl+O can open, newest last.
const DETAILED_ROWS: usize = 32;

/// The most of one row's details kept, cut at a character boundary.
const DETAILS_BYTES: usize = 64 * 1024;

pub(super) struct Detail {
    pub(super) title: String,
    pub(super) text: String,
    pub(super) patch_path: Option<String>,
}

impl Session {
    /// Keeps a finished row's details for Ctrl+O, within the bounds.
    pub(super) fn keep_details(
        &mut self,
        title: &str,
        mut details: String,
        patch_path: Option<String>,
    ) {
        if details.is_empty() {
            return;
        }
        if details.len() > DETAILS_BYTES {
            let mut end = DETAILS_BYTES;
            while !details.is_char_boundary(end) {
                end -= 1;
            }
            details.truncate(end);
            details.push_str("\n… cut at 64 KiB");
        }
        if self.details.len() == DETAILED_ROWS {
            self.details.pop_front();
        }
        self.details.push_back(Detail {
            title: title.to_owned(),
            text: details,
            patch_path,
        });
    }

    /// Opens the list of finished activity rows, newest first.
    pub(super) fn open_details(&mut self) {
        if self.pending_change.is_some() || self.picker.is_some() || self.approval.is_some() {
            return;
        }
        if self.details.is_empty() {
            self.transcript
                .notice(Notice::Info, "No activity has finished yet.");
            return;
        }
        self.picker = Some(Picker::Details(0));
        self.control.open_picker();
    }

    /// Moves through the list of rows, or shows the picked row's details
    /// in the transcript.
    pub(super) fn pick_details(&mut self, row: usize, code: KeyCode) {
        let count = self.details.len();
        if let Some(next) = palette::navigate(row, count, code) {
            self.picker = Some(Picker::Details(next));
        } else if code == KeyCode::Enter {
            self.picker = None;
            self.control.close();
            if let Some(Detail {
                title,
                text: details,
                ..
            }) = self.details.get(count - 1 - row)
            {
                let id = self.transcript.output(&format!("Details: {title}"));
                self.transcript.append(id, details);
                self.transcript.finish(id, Outcome::Done);
            }
        }
    }
}
