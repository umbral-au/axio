//! A project's own recovery copies: turned on, saved, brought up to date and deleted.
use super::*;

impl Project {
    pub fn check_recovery(&mut self) {
        let Ok(data) = data_dir() else { return };
        self.organization_unavailable = self.open_organization(&data, now()).is_err();
        self.check_queues(&data, now());
        if !Store::available(&data, &self.root) {
            return;
        }
        // Opening the folder is a chance to prune expired copies, never to
        // load their text into any editor or opt this window in.
        self.recoverable =
            Store::open(&data, &self.root, now()).is_err() || Store::available(&data, &self.root);
    }

    pub(super) fn enable_recovery(
        &mut self,
        data: &Path,
        restore: bool,
        layout: Option<Panes>,
    ) -> io::Result<usize> {
        if self.drafts.is_some() {
            return Err(reject());
        }
        let mut store = Store::open(data, &self.root, now())?;
        if !restore && (!store.entries.is_empty() || store.layout.is_some()) {
            self.recoverable = true;
            return Err(reject());
        }
        let count = store.restore(self)?;
        store.layout_enabled = layout.is_some();
        if layout.is_some() {
            self.panes = layout;
            if let Some((state, _)) = &store.layout {
                // These cursors belong to the text that a draft just replaced.
                for name in store.entries.keys().filter_map(|k| k.strip_prefix("f:")) {
                    self.positions.remove(name);
                }
                state.restore(self);
            }
        }
        self.recoverable = false;
        self.keep_only(if layout.is_some() {
            Keep::Layout
        } else {
            Keep::Drafts
        });
        self.drafts = Some(Recovery {
            store: Arc::new(Mutex::new(store)),
            label: "Saving drafts…",
            excluded: Excluded::default(),
            shared: false,
        });
        Ok(count)
    }

    /// Saves for the last time and leaves the copies where they are, unless
    /// the project has a choice of its own.
    pub(super) fn stop_shared_copies(&mut self, data: &Path) -> io::Result<()> {
        if !self.drafts.as_ref().is_some_and(|d| d.shared) {
            return Ok(());
        }
        let saved = self.flush_recovery(true);
        self.drafts = None;
        self.panes = None;
        self.recoverable = Store::available(data, &self.root);
        saved.map(|_| ())
    }

    pub(super) fn set_layout(&mut self, panes: Option<Panes>) -> io::Result<usize> {
        let active = self.drafts.as_ref().ok_or_else(reject)?;
        let mut store = active.store.lock().map_err(|_| reject())?;
        if store.closed {
            return Err(reject());
        }
        let previous = self.panes;
        self.panes = panes;
        match store.update(Batch::collect(self), now()) {
            Ok(n) => {
                store.layout_enabled = panes.is_some();
                drop(store);
                self.drafts.as_mut().unwrap().shared = false;
                self.keep_only(if panes.is_some() {
                    Keep::Layout
                } else {
                    Keep::Drafts
                });
                Ok(n)
            }
            Err(e) => {
                self.panes = previous;
                Err(e)
            }
        }
    }

    pub fn load_follow_up(&mut self, item: Option<&project::Queued>) -> Result<(), &'static str> {
        let loaded = match item {
            Some(item) => self.chat_mut().load_queued(item),
            None => self.chat_mut().recall_next(),
        }?;
        // A saved item must reach the draft store before its queue copy
        // disappears. A successful batch can still skip this particular chat.
        if let (Some(queues), Some(drafts)) = (&self.queues, &self.drafts)
            && queues.contains(&loaded)
            && !self.flush_recovery(false).is_ok_and(|skipped| {
                skipped == 0
                    || drafts.store.lock().is_ok_and(|store| {
                        let slot = self.prompt_slot(self.selected);
                        store.entries.contains_key(&format!("p:{slot}"))
                    })
            })
        {
            let chat = self.chat_mut();
            chat.clear_draft();
            chat.follow_ups.insert(item.map_or(0, |i| i.index), loaded);
            return Err("Follow-up kept in the queue. Check draft recovery and try again.");
        }
        Ok(())
    }

    pub fn finish_recovery(&mut self) {
        let _ = self.close_queues(now());
        let _ = self.flush_recovery(true);
        // A late quit callback must never save an already cleared workspace,
        // even if the last write failed.
        self.drafts = None;
    }

    pub fn flush_recovery(&self, closing: bool) -> io::Result<usize> {
        let Some(active) = &self.drafts else {
            return Ok(0);
        };
        let mut store = active.store.lock().map_err(|_| reject())?;
        let skipped = self.write_recovery(&mut store, closing)?;
        store.closed = closing;
        Ok(skipped)
    }

    pub(super) fn write_recovery(&self, store: &mut Store, closing: bool) -> io::Result<usize> {
        if store.closed {
            return Err(reject());
        }
        let skipped = store.update(Batch::collect(self), now())?;
        if closing && !store.layout_enabled && store.entries.is_empty() && store.layout.is_none() {
            // Keep the user's choice through a clean close, without any
            // project path, layout, prompt or edit in the record.
            store.version = store.replace(
                &serde_json::json!({"project":store.id(),"version":1,"edits":{},"drafts_only":now()}),
                MAX_DISK,
            )?;
        }
        Ok(skipped)
    }

    pub(super) fn forget(&mut self, data: &Path) -> io::Result<()> {
        if let Some(active) = &self.drafts {
            active.store.lock().map_err(|_| reject())?.erase()?;
        } else if Store::available(data, &self.root) {
            Store::lock(data, &self.root)?.erase()?;
        }
        self.drafts = None;
        self.panes = None;
        self.recoverable = false;
        self.keep_only(Keep::Nothing);
        Ok(())
    }
}
