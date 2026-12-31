//! Only an explicit choice may open another folder. A Git listing can
//! contain paths outside the current project, even in an untrusted checkout.
use super::setup;
use crate::*;
use changes::worktrees::{self, Worktree};
use picker::{Entry, List, Look, Picker, ROW_LIMIT, Rows, folded, list::Fill, rank};
use std::{borrow::Cow, sync::Arc};

/// A worktree of which only Git’s record is left.
const GONE: &str = "Folder is gone";
const UNFINISHED: &str = "Its set-up did not finish. Copied files or what its command makes can be missing. Axio doesn’t run the command again by itself.";

pub struct Destination {
    pub(super) root: PathBuf,
    pub row: Worktree,
    pub title: String,
    /// Its set-up was begun and has not ended.
    unfinished: bool,
}

#[cfg(test)]
impl Destination {
    pub fn sample() -> Self {
        Self {
            root: "tide".into(),
            row: Worktree {
                path: "reef".into(),
                branch: "reef".into(),
                head: String::new(),
                locked: false,
                incomplete: false,
                gone: false,
            },
            title: "reef".into(),
            unfinished: false,
        }
    }
}

impl Destination {
    fn new(root: &Path, row: Worktree, unfinished: bool) -> Self {
        Self {
            unfinished,
            root: root.into(),
            title: match row.gone {
                true => format!("{} · {GONE}", title(&row)),
                false => title(&row),
            },
            row,
        }
    }

    /// What the user reads before it opens.
    fn review(&self) -> String {
        let mut text = format!("{}\n{}\n\n", self.title, self.row.path.display());
        if self.unfinished {
            text.push_str(UNFINISHED);
            text.push_str("\n\n");
        }
        text.push_str("Check this folder before opening it. Your current tabs and drafts stay here. No command or agent starts.");
        text
    }
}

pub(super) fn title(row: &Worktree) -> String {
    if row.branch.is_empty() {
        format!(
            "Detached · {}",
            row.head.chars().take(10).collect::<String>()
        )
    } else {
        row.branch.clone()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Worktrees {
    Switch,
    Remove,
}

impl List for Worktrees {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        match self {
            Self::Switch => "Switch Git worktree",
            Self::Remove => "Remove Git worktree",
        }
        .into()
    }

    fn returns(&self) -> Option<&'static str> {
        Some(match self {
            Self::Switch => "↵  Open",
            Self::Remove => "↵  Review",
        })
    }

    fn field(&self) -> (i32, &'static str) {
        (24, "Branch, folder or commit")
    }

    fn count(&self, rows: &Rows, _: &Axio) -> Option<Cow<'static, str>> {
        rows.loading
            .is_some()
            .then_some("Checking worktrees…".into())
    }

    fn nothing(&self, rows: &Rows, _: &Axio) -> &'static str {
        if rows.entries.is_empty() {
            match self {
                Self::Switch => "No available worktrees for this repository.",
                Self::Remove => "No worktree to remove. Axio never removes the main folder.",
            }
        } else {
            "Try a shorter search or clear the field."
        }
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some((_, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                rows.search_worktrees(&app.field.text());
            }
        })
    }

    fn look<'a>(&self, entry: &'a Entry) -> Look<'a> {
        let (folder, title) = match &entry.command {
            Command::Worktrees(
                crate::worktrees::Command::Visit(at) | crate::worktrees::Command::ReviewRemoval(at),
            ) => (at.row.path.to_str().unwrap_or(""), at.title.as_str()),
            _ => ("", entry.label.as_str()),
        };
        Look {
            folder,
            title,
            hint: entry.hint.as_str().into(),
        }
    }
}

impl Rows {
    fn search_worktrees(&mut self, typed: &str) {
        let query = folded(typed);
        if self.query.as_ref() == Some(&query) {
            return;
        }
        let search = query.replace('\\', "/");
        let search = search.as_str();
        let mut hits: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let score = match &e.command {
                    Command::Worktrees(
                        crate::worktrees::Command::Visit(at)
                        | crate::worktrees::Command::ReviewRemoval(at),
                    ) => {
                        let exact = !search.is_empty() && folded(&at.row.branch) == search;
                        search
                            .split_whitespace()
                            .all(|word| {
                                e.searchable.contains(word)
                                    || (word.len() >= 4 && at.row.head.starts_with(word))
                            })
                            .then_some(u8::from(!exact))
                    }
                    _ => rank(&e.searchable, search).map(|score| score + 1),
                };
                score.map(|score| (score, i))
            })
            .collect();
        hits.sort_unstable();
        let total = hits.len();
        let matches = hits.into_iter().take(ROW_LIMIT).map(|(_, i)| i).collect();
        self.show(query, matches, total);
    }
}

impl Picker {
    pub(super) fn shows(&self, at: &Arc<Destination>, query: &str) -> bool {
        self.shown::<Worktrees>().is_some()
            && self.query.as_ref() == Some(&folded(query))
            && self.matches.iter().any(|&i| {
                matches!(&self.entries[i].command,
                Command::Worktrees(crate::worktrees::Command::Visit(row)) | Command::Worktrees(crate::worktrees::Command::ReviewRemoval(row))
                    if Arc::ptr_eq(row, at))
            })
    }

    fn fill_worktrees(
        &mut self,
        root: &Path,
        list: worktrees::Listing,
        begun: &[PathBuf],
        projects: &[Project],
        query: &str,
    ) {
        let Some((mode, rows)) = self.shown_mut::<Worktrees>() else {
            return;
        };
        let removal = *mode == Worktrees::Remove;
        rows.loading = None;
        rows.partial = list.skipped > 0;
        let main = list.main;
        let added = |row: &Worktree| !main.as_ref().is_some_and(|m| worktrees::same(m, &row.path));
        let removable = list.rows.iter().any(added);
        rows.entries = list
            .rows
            .into_iter()
            .filter(|row| !removal || added(row))
            .map(|row| {
                let current = worktrees::same(&row.path, root);
                let open = projects
                    .iter()
                    .find(|p| worktrees::same(&p.root, &row.path));
                let mut hint = if current {
                    "Current"
                } else if open.is_some() {
                    "In window"
                } else if removal {
                    "Check…"
                } else {
                    "Open project…"
                }
                .to_owned();
                let gone = row.gone;
                if gone {
                    hint = "Remove the record…".into();
                } else if row.incomplete {
                    hint = "Incomplete checkout".into();
                }
                if row.locked && !row.incomplete {
                    hint.push_str(" · Locked");
                }
                let begun = begun.contains(&row.path);
                if begun {
                    hint.push_str(" · Set-up not finished");
                }
                if open.is_some_and(Project::dirty) {
                    hint.push_str(" · Edited");
                }
                let target = Arc::new(Destination::new(root, row, begun));
                let label = format!("{} · {}", target.title, target.row.path.display());
                let command = if removal || gone {
                    Command::Worktrees(crate::worktrees::Command::ReviewRemoval(target.clone()))
                } else {
                    Command::Worktrees(crate::worktrees::Command::Visit(target.clone()))
                };
                let mut entry = Entry::new(label, &hint, command);
                let (branch, detached) = match target.row.branch.as_str() {
                    "" => ("", "detached"),
                    branch => (branch, ""),
                };
                entry.searchable = folded(&format!(
                    "{branch} {detached} {} {}",
                    if gone { GONE } else { "" },
                    target.row.path.display()
                ))
                .replace('\\', "/");
                entry
            })
            .collect();
        if removable && !removal {
            rows.entries.push(Entry::new(
                "Remove worktree…".into(),
                "",
                Command::Worktrees(crate::worktrees::Command::Remove),
            ));
        }
        rows.query = None;
        rows.search_worktrees(query);
    }
}

/// The worktrees whose set-up has not ended.
fn begun(list: &worktrees::Listing, root: &Path) -> Option<Vec<PathBuf>> {
    let data = drafts::data_dir().ok()?;
    let main = worktrees::setup::main_of(list, root).ok()?;
    let all: Vec<_> = list.rows.iter().map(|row| row.path.as_path()).collect();
    Some(drafts::unfinished::among(&data, &main, &all))
}

impl Axio {
    pub(super) fn open_worktrees(
        &mut self,
        mode: Worktrees,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        let root = self.project().root.clone();
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        let folder = root.clone();
        let read = cx.background_executor().spawn(async move {
            let list = worktrees::list(&folder)?;
            let begun = begun(&list, &folder).unwrap_or_default();
            Ok::<_, &'static str>((list, begun))
        });
        cx.spawn_in(window, async move |this, cx| {
            let listing = read.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if owner.upgrade().is_none() || app.project().root != root {
                    return;
                }
                let Some(picker) = app.picker.as_mut() else {
                    return;
                };
                match listing {
                    Ok((list, begun)) => {
                        picker.fill_worktrees(&root, list, &begun, &app.projects, &app.field.text())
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
        let mut rows = Rows::default();
        rows.loading = Some(token);
        self.show_rows(mode, rows, "", back, window, cx);
    }

    pub fn visit_worktree(
        &mut self,
        at: Arc<Destination>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window)
            || self.project().root != at.root
            || !self
                .picker
                .as_ref()
                .is_some_and(|p| p.loading.is_none() && p.shows(&at, &self.field.text()))
        {
            return;
        }
        if at.row.incomplete {
            self.dismiss_picker(window, cx);
            self.fail(
                "This worktree has not finished checking out. Check it in Git before opening it.",
            );
            cx.notify();
            return;
        }
        if worktrees::same(&at.row.path, &at.root) {
            self.dismiss_picker(window, cx);
            self.go_on(&at, cx);
            return;
        }
        let open = self
            .projects
            .iter()
            .position(|p| worktrees::same(&p.root, &at.row.path));
        if open.is_some() {
            self.check_worktree(at, open, window, cx);
            return;
        }
        let answer = decision::ask(
            "Open this worktree?",
            &at.review(),
            vec![("Open project", ())],
            window,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let allowed = answer.await.is_some();
            let _ = this.update_in(cx, |app, w, cx| {
                app.confirming = false;
                if allowed
                    && app.project().root == at.root
                    && app
                        .picker
                        .as_ref()
                        .is_some_and(|p| p.shows(&at, &app.field.text()))
                {
                    app.check_worktree(at, None, w, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Tells whoever chose a worktree that its set-up did not finish. From then
    /// on the lists don't, unless this window still asks what to do about it.
    fn go_on(&mut self, at: &Destination, cx: &mut Context<Self>) {
        if at.unfinished && !self.sets_up(&at.row.path) {
            self.tell(format!("{} is open. {UNFINISHED}", at.title));
            setup::settle(at.row.path.clone(), cx);
            cx.notify();
        }
    }

    fn check_worktree(
        &mut self,
        at: Arc<Destination>,
        open: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        picker.loading = Some(token);
        let selection = picker.selected;
        let revision = self.field.revision();
        let selected = at.clone();
        let read = cx
            .background_executor()
            .spawn(async move { worktrees::verify(&selected.root, &selected.row) });
        cx.spawn_in(window, async move |this, cx| {
            let result = read.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if owner.upgrade().is_none() {
                    return;
                }
                let Some(picker) = app.picker.as_mut() else {
                    return;
                };
                picker.loading = None;
                cx.notify();
                if picker.selected != selection
                    || app.field.revision() != revision
                    || !picker.shows(&at, &app.field.text())
                    || app.project().root != at.root
                    || app.decision_pending(w)
                {
                    return;
                }
                app.dismiss_picker(w, cx);
                match result {
                    Err(message) => app.fail(message),
                    Ok(path) => {
                        if let Some(i) = open {
                            if app.projects.get(i).is_some_and(|p| p.root == path) {
                                app.act(Command::Chats(chats::Command::Project(i)), w, cx);
                                app.go_on(&at, cx);
                            } else {
                                app.tell("The open projects changed. Choose the worktree again.");
                            }
                        } else {
                            app.prepare(&Command::Chats(chats::Command::Pick));
                            app.end_composition();
                            let opened = app.open(&path, w, cx);
                            app.display(w, cx);
                            if opened {
                                app.go_on(&at, cx);
                            }
                        }
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_unfinished_set_up_is_named_in_both_lists_and_before_opening() {
        let there = Path::new("repositories").join("group").join("other");
        for removal in [false, true] {
            let p = choices(removal);
            let entries = p.entries.iter();
            let named: Vec<_> = entries
                .filter(|e| e.hint.ends_with("Set-up not finished"))
                .collect();
            assert_eq!(named.len(), 1);
            let (Command::Worktrees(crate::worktrees::Command::Visit(at))
            | Command::Worktrees(crate::worktrees::Command::ReviewRemoval(at))) = &named[0].command
            else {
                panic!("{}", named[0].label)
            };
            assert_eq!(at.row.path, there);
            assert!(at.review().contains(UNFINISHED));
        }
        let shown = choices(false);
        let Command::Worktrees(crate::worktrees::Command::Visit(at)) = &shown.entries[0].command
        else {
            panic!("{}", shown.entries[0].label)
        };
        assert!(!at.review().contains("set-up"));
    }

    fn choices(removal: bool) -> Picker {
        let mode = if removal {
            Worktrees::Remove
        } else {
            Worktrees::Switch
        };
        let mut p = Picker::with(mode, Rows::default());
        let rows = [
            ("api-docs", "docs"),
            ("api", "source"),
            ("", "other"),
            ("", "private"),
            ("tide", "gone"),
        ]
        .map(|(name, suffix)| Worktree {
            branch: name.into(),
            path: Path::new("repositories").join("group").join(suffix),
            head: "abcde12345".repeat(4),
            locked: false,
            incomplete: false,
            gone: suffix == "gone",
        });
        p.fill_worktrees(
            Path::new("root"),
            worktrees::Listing {
                rows: rows.into(),
                main: Some(Path::new("repositories").join("group").join("docs")),
                skipped: 0,
            },
            &[Path::new("repositories").join("group").join("other")],
            &[],
            "",
        );
        p
    }
    #[test]
    fn a_folder_that_is_gone_is_named_in_both_lists() {
        for removal in [false, true] {
            let mut p = choices(removal);
            p.search_worktrees("is gone");
            assert_eq!(p.total, 1);
            let entry = &p.entries[p.matches[0]];
            assert_eq!(entry.hint, "Remove the record…");
            // There is nothing to open.
            let Command::Worktrees(crate::worktrees::Command::ReviewRemoval(at)) = &entry.command
            else {
                panic!("{}", entry.label)
            };
            assert_eq!(at.title, "tide · Folder is gone");
            assert!(p.shows(at, "is gone"));
        }
    }

    #[test]
    fn switching_offers_a_worktree_before_removal() {
        let mut p = choices(false);
        assert!(matches!(
            p.choice(),
            Some(Command::Worktrees(crate::worktrees::Command::Visit(_)))
        ));
        assert_eq!(p.matches, [0, 1, 2, 3, 4, 5]);
        assert_eq!(
            p.entries[*p.matches.last().unwrap()].label,
            "Remove worktree…"
        );
        p.search_worktrees("remove");
        assert!(matches!(
            p.choice(),
            Some(Command::Worktrees(crate::worktrees::Command::Remove))
        ));
    }

    #[test]
    fn a_removal_never_offers_the_main_folder() {
        let shown = choices(false);
        assert_eq!(shown.entries.len(), 6);
        assert!(matches!(
            shown.entries[5].command,
            Command::Worktrees(crate::worktrees::Command::Remove)
        ));
        let mut p = choices(true);
        assert_eq!(p.entries.len(), 4);
        assert!(p.entries.iter().all(|e| {
            matches!(&e.command, Command::Worktrees(crate::worktrees::Command::ReviewRemoval(at)) if !at.row.path.ends_with("docs"))
        }));
        p.search_worktrees("api");
        assert_eq!(p.matches, [0]);
    }
    #[test]
    fn detached_worktree_labels_include_the_folder() {
        let p = choices(false);
        assert!(p.entries[2].label.contains("other"));
        assert!(p.entries[3].label.contains("private"));
        assert_ne!(p.entries[2].label, p.entries[3].label);
    }
    #[test]
    fn exact_branch_precedes_partial_matches_and_short_words_skip_hashes() {
        let mut p = choices(false);
        p.search_worktrees("API");
        assert_eq!(p.matches, [1, 0]);
        p.search_worktrees("abc");
        assert!(p.matches.is_empty());
        p.search_worktrees("abcde1");
        assert_eq!(p.matches.len(), 5);
        p.search_worktrees("group/source");
        assert_eq!(p.matches, [1]);
    }
}
