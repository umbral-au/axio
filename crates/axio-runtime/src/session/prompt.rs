//! Writing the user's prompt.

use axio_core::Picture;

use super::format::Entry;
use super::{Error, Seen, Writer, storage};

impl Writer {
    /// Names the folder under `runs/` of the turn that the next prompt
    /// begins, so that a host which shows the turn from that folder knows
    /// which prompt it is.
    pub fn of_run(&mut self, id: &str) {
        self.run = storage::valid_id(id).then(|| id.to_owned());
    }

    /// Appends the user's prompt and returns its sequence number.
    pub fn prompt(&mut self, text: &str) -> Result<u64, Error> {
        self.prompt_with_reads(text, "", &[])
    }

    /// Record attached files with the prompt, before any subsequent edits.
    pub fn prompt_with_reads(
        &mut self,
        text: &str,
        attachments: &str,
        reads: &[Seen],
    ) -> Result<u64, Error> {
        self.prompt_with_model(text, attachments, reads, None)
    }

    /// Keep the model choice and the exact prompt suffix in the same
    /// record, so an interrupted write cannot leave a change on its own.
    pub fn prompt_with_model(
        &mut self,
        text: &str,
        attachments: &str,
        reads: &[Seen],
        model: Option<&str>,
    ) -> Result<u64, Error> {
        self.prompt_with_pictures(text, attachments, reads, model, &[])
    }

    /// Records a prompt and what is known about its pictures. Their files
    /// have to be in the store before, so the log never names one that was
    /// not kept.
    pub fn prompt_with_pictures(
        &mut self,
        text: &str,
        attachments: &str,
        reads: &[Seen],
        model: Option<&str>,
        pictures: &[Picture],
    ) -> Result<u64, Error> {
        let run = self.run.take();
        let seq = self.append(&Entry::Prompt(
            text,
            attachments,
            reads,
            model,
            pictures,
            run.as_deref(),
        ))?;
        self.items.clear();
        Ok(seq)
    }
}
