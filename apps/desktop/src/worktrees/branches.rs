//! Choose a local branch to compare or to start a worktree from.
use crate::*;
use changes::branches::{self, Branch};
use picker::{Entry, List, ROW_LIMIT, Rows, folded, list::Fill};
use std::{borrow::Cow, sync::Arc};

pub(crate) const CHECKOUT: &str = "Only committed files are checked out. Submodule folders stay empty. System and global Git settings are ignored, so line endings may differ.\n\nOnly proceed if you trust this repository. If Git stops, the branch and folder may remain.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    NewTask,
    Compare,
}

impl List for Purpose {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        match self {
            Self::NewTask => "Start worktree from",
            Self::Compare => "Compare with local branch",
        }
        .into()
    }

    fn returns(&self) -> Option<&'static str> {
        Some(match self {
            Self::NewTask => "↵  Choose",
            Self::Compare => "↵  Compare",
        })
    }

    fn field(&self) -> (i32, &'static str) {
        (26, "Local branch")
    }

    fn count(&self, rows: &Rows, _: &Axio) -> Option<Cow<'static, str>> {
        rows.loading.is_some().then_some("Reading branches…".into())
    }

    fn nothing(&self, rows: &Rows, _: &Axio) -> &'static str {
        if rows.entries.is_empty() {
            "No local branches yet. Make a commit first."
        } else {
            "Try a shorter search or clear the field."
        }
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some((_, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                sift(rows, &app.field.text());
            }
        })
    }

    fn choice(&self, rows: &Rows) -> Option<Command> {
        // Held Return from Commands must not pick a comparison.
        if *self == Self::Compare && rows.untouched() {
            return None;
        }
        rows.command()
    }

    fn leads_on(&self) -> bool {
        false
    }
}

pub(crate) fn sift(rows: &mut Rows, typed: &str) {
    let query = folded(typed);
    if rows.query.as_ref() == Some(&query) {
        return;
    }
    let mut matches: Vec<_> = (0..rows.entries.len())
        .filter(|&i| rows.entries[i].searchable.contains(&query))
        .collect();
    if !query.is_empty() {
        matches.sort_by_key(|&i| rows.entries[i].searchable != query);
    }
    let total = matches.len();
    matches.truncate(ROW_LIMIT);
    rows.show(query, matches, total);
}

pub struct Choice {
    pub(crate) root: PathBuf,
    /// Without one it is the current commit.
    pub(crate) branch: Option<Branch>,
}

#[cfg(test)]
impl Choice {
    pub fn sample() -> Self {
        Self {
            root: "tide".into(),
            branch: None,
        }
    }
}

impl Choice {
    pub(crate) fn current(root: &Path) -> Arc<Self> {
        Arc::new(Self {
            root: root.to_owned(),
            branch: None,
        })
    }
    pub fn label(&self) -> &str {
        match &self.branch {
            None => "Current commit",
            Some(b) => &b.name,
        }
    }
    fn entry(root: &Path, branch: Option<Branch>) -> Entry {
        let at = Arc::new(Self {
            root: root.to_owned(),
            branch,
        });
        let hint = at.branch.as_ref().map_or("HEAD", |b| &b.head[..10]);
        let mut entry = Entry::new(
            at.label().to_owned(),
            hint,
            Command::Worktrees(crate::worktrees::Command::PickBase(at.clone())),
        );
        entry.searchable = folded(at.label());
        entry
    }
}

impl Axio {
    pub(super) fn open_branches(
        &mut self,
        purpose: Purpose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let root = self.project().root.clone();
        let folder = root.clone();
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        let read = cx
            .background_executor()
            .spawn(async move { branches::list(&folder) });
        self.show_list(purpose, "", back, window, cx);
        if let Some((_, rows)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Purpose>()) {
            rows.loading = Some(token);
        }
        cx.spawn_in(window, async move |this, cx| {
            let result = read.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if owner.upgrade().is_none() || app.project().root != root {
                    return;
                }
                let Some((_, picker)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Purpose>())
                else {
                    return;
                };
                match result {
                    Ok(rows) => {
                        picker.loading = None;
                        if purpose == Purpose::NewTask {
                            picker.entries.push(Choice::entry(&root, None));
                        }
                        picker
                            .entries
                            .extend(rows.into_iter().map(|b| Choice::entry(&root, Some(b))));
                        picker.query = None;
                        sift(picker, &app.field.text());
                    }
                    Err(message) => {
                        app.dismiss_picker(w, cx);
                        app.fail(message);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;
    use crate::worktrees::branches;
    use picker::Picker;

    #[test]
    fn held_return_cannot_choose_an_arbitrary_comparison() {
        let mut rows = Rows::default();
        let main = Command::Changes(changes::Command::Compare);
        rows.entries.push(Entry::new("main".into(), "", main));
        let mut p = Picker::with(branches::Purpose::Compare, rows);
        branches::sift(&mut p.rows, "");
        assert!(p.choice().is_none());
        p.step(true);
        assert!(p.choice().is_some());
        branches::sift(&mut p.rows, "main");
        assert!(p.choice().is_some());
    }
}
