//! The first page belongs to the folder. It can arrive while the person
//! types, opens another chat or moves to another project.
use super::*;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[cfg(test)]
mod tests;

pub(super) struct Reading(Arc<AtomicBool>);

impl Drop for Reading {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Listing {
    root: PathBuf,
    keys: Vec<String>,
    cancel: Arc<AtomicBool>,
}

struct Found {
    job: Listing,
    page: Option<saved::Page>,
    organized: Option<Vec<saved::Saved>>,
}

impl History {
    pub fn listing(&self) -> bool {
        self.listing.is_some()
    }

    pub(super) fn offer_retry(&self) -> bool {
        self.retry && !self.loading && !self.listing()
    }

    pub(super) fn listed(&mut self, page: saved::Page) {
        self.listing = None;
        self.retry = false;
        self.catalog = Some(page);
    }

    pub fn deletion_finished(&mut self) {
        self.loading = false;
        self.retry = false;
    }

    // Deletion moves the boundaries of every page, including one in flight.
    pub fn invalidate_page(&mut self) {
        if self.listing.take().is_some() || self.catalog.as_ref().is_none_or(saved::Page::paged) {
            self.catalog = None;
            self.retry = true;
        }
    }
}

impl Listing {
    fn begin(projects: &mut [Project], i: usize) -> Option<Self> {
        if projects[group::home(projects, i)].collapsed {
            projects[i].history.listing = None;
            return None;
        }
        let p = &mut projects[i];
        if p.root.as_os_str().is_empty()
            || p.history.catalog.is_some()
            || p.history.listing.is_some()
            || p.history.retry
        {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        p.history.listing = Some(Reading(cancel.clone()));
        Some(Self {
            root: p.root.clone(),
            keys: p.wanted_chats(),
            cancel,
        })
    }

    fn read(self, exe: Option<&Path>) -> Found {
        // A failure in one list must not hide the other.
        let (page, organized) = if let Some(exe) = exe {
            let command = || saved::base(exe, &self.root);
            let cancel = Some(self.cancel.as_ref());
            (
                saved::listing_until(&command, None, 0, cancel).ok(),
                saved::selection(&command, &self.keys, cancel).ok(),
            )
        } else {
            (None, None)
        };
        Found {
            job: self,
            page,
            organized,
        }
    }
}

impl Found {
    fn apply(self, p: &mut Project) -> bool {
        if self.job.cancel.load(Ordering::Relaxed) || p.root != self.job.root {
            return false;
        }
        p.history.listing = None;
        p.history.retry = self.page.is_none() || self.organized.is_none();
        if let Some(rows) = self.organized {
            p.found_chats(&self.job.keys, rows);
        }
        if let Some(page) = self.page {
            p.history.catalog = Some(page);
        }
        true
    }
}

impl Axio {
    pub(crate) fn list_chats(&mut self, index: usize, cx: &mut Context<Self>) {
        let home = group::home(&self.projects, index);
        for i in group::members(&self.projects, home) {
            let Some(job) = Listing::begin(&mut self.projects, i) else {
                continue;
            };
            let task = cx
                .background_executor()
                .spawn(async move { job.read(work::executable().ok().as_deref()) });
            cx.spawn(async move |this, cx| {
                let found = task.await;
                let _ = this.update(cx, |app, cx| {
                    if app.projects.get_mut(i).is_some_and(|p| found.apply(p)) {
                        if app.layout.sidebar {
                            app.chat_browser.keep_place();
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}
