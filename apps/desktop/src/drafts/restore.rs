//! How saved drafts come back into an open project.
use super::*;

impl Store {
    pub(super) fn restore(&mut self, p: &mut Project) -> io::Result<usize> {
        let mut blocked = fingerprint(p.root.as_os_str().as_encoded_bytes()) != self.id();
        for name in self.entries.keys().filter_map(|k| k.strip_prefix("f:")) {
            if let Some(b) = p.open.buffers.get_mut(name) {
                // An unmodified buffer can hold the last copy of a missing file.
                b.observe_disk(
                    project::regular(&p.open.root, name).and_then(|path| project::read_text(&path)),
                );
                blocked |= b.dirty() || b.conflict == Some(Conflict::Unavailable);
            }
        }
        if blocked {
            return Err(io::Error::other(
                "Save conflicting edits before recovering this project.",
            ));
        }
        let mut chats = Vec::new();
        for (key, (edit, _)) in &self.entries {
            if let Some(name) = key.strip_prefix("f:") {
                if !p.tabs.iter().any(|n| n == name) {
                    p.tabs.push(name.into());
                }
                p.closed.retain(|tab| tab.path != name);
                p.buffers.insert(
                    name.into(),
                    Buffer {
                        keep_history: false,
                        original: String::new(),
                        recovered_base: edit.base.clone(),
                        text: edit.text.clone(),
                        conflict: None,
                    },
                );
                p.active = Some(name.into());
                p.check_disk();
                // The app can stop after a save but before the next check. The
                // stale base would then refuse every later save of this file.
                if let Some(b) = p.buffers.get_mut(name)
                    && matches!(&b.conflict, Some(Conflict::Changed(disk)) if *disk == b.text)
                {
                    b.original.clone_from(&b.text);
                    b.recovered_base = None;
                    b.conflict = None;
                }
                p.dock = Some(project::Dock::Editor);
                p.review = false;
            } else {
                chats.push(key.clone());
            }
        }
        chats.sort_by_key(|k| k[2..].parse::<usize>().unwrap());
        let records: Vec<_> = chats
            .iter()
            .map(|k| self.entries.remove(k).unwrap())
            .collect();
        let mut shown = None;
        for (edit, time) in records {
            p.new_chat();
            if let Some(key) = &edit.shown {
                shown = Some(p.selected);
                p.returning = shown.zip(Some(key.clone()));
            }
            let chat = p.chat_mut();
            chat.note = edit.text.clone();
            chat.cursor = chat.note.encode_utf16().count();
            chat.title = format!("Recovered · {}", chat.label());
            self.entries
                .insert(format!("p:{}", p.selected), (edit, time));
        }
        if let Some(shown) = shown {
            p.choose_chat(shown);
        }
        Ok(self.entries.len())
    }
}
