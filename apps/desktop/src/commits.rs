//! Shows what one of the last commits changed.
use super::*;
use changes::{Reference, history};
use history::Commit;
use picker::{Entry, List, Rows, folded, list::Fill};
use rules::{OnList, Rules};
use std::{borrow::Cow, sync::Arc};

#[derive(Clone)]
pub enum Command {
    Open,
    /// A row of the list.
    Pick(Arc<Commit>),
}

pub const OPEN: areas::Row = (
    "Review a commit…",
    "Recent history",
    crate::Command::Commits(Command::Open),
);

impl areas::Act for Command {
    fn rules(&self, _: &rules::Open) -> Rules {
        match self {
            Command::Open => Rules {
                list: OnList::Stays,
                ..Rules::default()
            },
            Command::Pick(_) => Rules::default(),
        }
    }

    fn icon(&self) -> ui::Icon {
        ui::Icon::Branch
    }

    fn ready(&self, app: &mut Axio, window: &mut Window, cx: &mut Context<Axio>) -> Option<Held> {
        match self {
            Command::Open if app.index == 0 => {
                app.tell("Open a Git project to use branches and worktrees.");
                cx.notify();
                None
            }
            Command::Open if app.decision_pending(window) => None,
            Command::Open => Some(Held::default()),
            Command::Pick(commit) => {
                app.pick_commit(commit, window, cx);
                None
            }
        }
    }
}

/// The list of commits, of the project in this folder.
struct Commits {
    root: PathBuf,
}

impl List for Commits {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Recent commits".into()
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Review")
    }

    fn field(&self) -> (i32, &'static str) {
        (30, "Commit title, date or ID")
    }

    fn count(&self, rows: &Rows, _: &Axio) -> Option<Cow<'static, str>> {
        rows.loading.is_some().then_some("Reading commits…".into())
    }

    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str {
        "No match in the most recent 100 commits. Search by title, date or ID."
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            let typed = app.field.text();
            if let Some((_, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                sift(rows, &typed);
            }
        })
    }

    fn choice(&self, rows: &Rows) -> Option<crate::Command> {
        // Held Return from Commands must not pick a commit.
        (!rows.untouched()).then(|| rows.command())?
    }

    fn leads_on(&self) -> bool {
        false
    }
}

fn entry(commit: Commit) -> Entry {
    let words = folded(&format!("{} {} {}", commit.id, commit.date, commit.subject));
    let hint = format!("{} · {}", &commit.id[..10], commit.date);
    let mut entry = Entry::new(
        commit.subject.clone(),
        &hint,
        crate::Command::Commits(Command::Pick(Arc::new(commit))),
    );
    entry.searchable = words;
    entry
}

/// Keeps the commits that have every word, in their order.
fn sift(rows: &mut Rows, typed: &str) {
    let words = folded(typed);
    if rows.query.as_ref() == Some(&words) {
        return;
    }
    let fits = |entry: &Entry| {
        words
            .split_whitespace()
            .all(|word| entry.searchable.contains(word))
    };
    let matches: Vec<_> = (0..rows.entries.len())
        .filter(|&i| fits(&rows.entries[i]))
        .collect();
    let total = matches.len();
    rows.show(words, matches, total);
}

impl Axio {
    pub fn open_commits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let root = self.project().root.clone();
        let folder = root.clone();
        let read = cx
            .background_executor()
            .spawn(async move { history::list(&folder) });
        self.show_list(Commits { root: root.clone() }, "", back, window, cx);
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        if let Some((_, rows)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Commits>()) {
            rows.loading = Some(token);
        }
        cx.spawn_in(window, async move |this, cx| {
            let result = read.await;
            let _ = this.update_in(cx, |app, window, cx| {
                if owner.upgrade().is_none() || app.project().root != root {
                    return;
                }
                let Some((_, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Commits>())
                else {
                    return;
                };
                match result {
                    Ok(commits) => {
                        rows.loading = None;
                        rows.entries.extend(commits.into_iter().map(entry));
                        rows.query = None;
                        app.update_picker(0, window, cx);
                    }
                    Err(message) => {
                        app.dismiss_picker(window, cx);
                        app.fail(message);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_commit(&mut self, commit: &Arc<Commit>, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        let typed = folded(&self.field.text());
        let Some((list, rows)) = self.picker.as_ref().and_then(|p| p.shown::<Commits>()) else {
            return;
        };
        let listed = |&i: &usize| {
            matches!(&rows.entries[i].command,
                crate::Command::Commits(Command::Pick(c)) if Arc::ptr_eq(c, commit))
        };
        if self.project().root != list.root
            || !rows.answer(&typed)
            || !rows.matches.iter().any(listed)
        {
            return;
        }
        self.compare_with(Reference::Commit((**commit).clone()), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_search_reaches_the_hundredth_commit_by_title_date_or_id() {
        let list = Commits {
            root: "project".into(),
        };
        let mut rows = Rows::default();
        rows.entries.extend((0..100).map(|i| {
            entry(Commit {
                subject: format!("Café on island {i}"),
                date: if i == 99 { "2020-01-15" } else { "2020-01-16" }.into(),
                id: format!("{i:040x}"),
            })
        }));
        sift(&mut rows, "");
        assert_eq!(rows.matches.len(), 100);
        assert!(list.choice(&rows).is_none());
        for query in ["cafe\u{301} 99", "2020-01-15", "0000000000000063"] {
            sift(&mut rows, query);
            assert_eq!(rows.matches, [99]);
            assert!(matches!(
                list.choice(&rows),
                Some(crate::Command::Commits(Command::Pick(_)))
            ));
        }
    }
}
