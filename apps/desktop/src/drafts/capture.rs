//! What is taken from an open project before a save. The store never sees the project.
use super::*;

impl Batch {
    pub(super) fn collect(project: &Project) -> Self {
        // Order snapshots at capture time. A scheduled worker can acquire
        // the store lock after a newer, synchronous save in the UI.
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut batch = Self {
            sequence: NEXT.fetch_add(1, Ordering::Relaxed),
            layout: Layout::collect(project),
            ..Self::default()
        };
        let mut budget = MAX_BYTES;
        let mut add = |key: String, text: &str, base: Option<String>, shown: Option<String>| {
            if text.len() > budget || batch.edits.len() >= MAX_COUNT {
                batch.excluded.add(&key, "over the project limit");
                return;
            }
            let draft = Draft {
                text: text.to_owned(),
                base,
                shown,
            };
            if !draft.valid(&key) {
                batch.excluded.add(&key, "too large");
                return;
            }
            budget -= text.len();
            batch.edits.insert(key, draft);
        };
        for (i, chat) in project.work.chats.iter().enumerate() {
            // Prompt slots follow moved text. Pending turns stay with their chat.
            let owner = project.prompt_order.get(i).copied().unwrap_or(i);
            let note = &project.work.chats[owner].note;
            if !note.is_empty() {
                let shown = (project.keep.is_some() && owner == project.selected)
                    .then(|| project.chat_key().unwrap_or_default());
                add(format!("p:{i}"), note, None, shown);
            }
            if let Some(text) = chat.agent.pending_prompt()
                && text != chat.note
            {
                // Keep a stable, separate prompt slot while the engine has
                // no session. A real chat index cannot reach the upper half
                // of usize. Restore still opens each copy as an unsent draft.
                add(format!("p:{}", usize::MAX - i), text, None, None);
            }
        }
        for (name, b) in &project.buffers {
            if b.dirty() {
                add(
                    format!("f:{name}"),
                    &b.text,
                    Some(
                        b.recovered_base
                            .clone()
                            .unwrap_or_else(|| fingerprint(b.original.as_bytes())),
                    ),
                    None,
                );
            }
        }
        batch
    }
}
