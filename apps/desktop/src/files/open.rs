//! Quick open and Insert file path share the walk, tab order and location filter.
use super::{paths::Destination, quick::files, rank::score};
use crate::*;
use picker::{Back, Entry, List, Look, Picker, ROW_LIMIT, Rows, list::Fill};
use std::borrow::Cow;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct FileList {
    pub(super) destination: Option<Destination>,
    pub(super) position: Option<(usize, usize)>,
    file_query: Option<String>,
    active_file: Option<String>,
}

impl List for FileList {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        if self.destination.is_some() {
            "Insert file path"
        } else {
            "Quick open"
        }
        .into()
    }

    fn field(&self) -> (i32, &'static str) {
        (7, "File name or path, optional line and column")
    }

    fn keys(&self) -> &'static str {
        if self.destination.is_some() {
            "Picker DraftPicker"
        } else {
            "Picker"
        }
    }

    fn caret(&self, text: &str) -> Option<usize> {
        Some(text.encode_utf16().count())
    }

    fn returns(&self) -> Option<&'static str> {
        Some(if self.destination.is_some() {
            "↵  Insert name only"
        } else {
            "↵  Open"
        })
    }

    fn waits(&self, rows: &Rows) -> bool {
        // The first rows are open tabs. Explicit tab choices and jumps
        // within the current file don't depend on the directory walk.
        !rows.moved() && self.file_query.as_ref().is_some_and(|q| !q.is_empty())
    }

    fn pending(&self) -> &'static str {
        if self.destination.is_some() {
            "Inserting when ready…"
        } else {
            "Opening when ready…"
        }
    }

    fn lists_files(&self) -> bool {
        true
    }

    fn selected_hint(&self) -> Option<String> {
        match self.position {
            Some((line, 1)) => Some(format!("Line {line}")),
            Some((line, column)) => Some(format!("Line {line}, Col {column}")),
            None => None,
        }
    }

    fn look<'a>(&self, entry: &'a Entry) -> Look<'a> {
        let (folder, title) = entry.label.rsplit_once('/').unwrap_or(("", &entry.label));
        Look {
            folder,
            title,
            hint: entry.hint.as_str().into(),
        }
    }

    fn nothing(&self, rows: &Rows, app: &Axio) -> &'static str {
        if self.position.is_some() && app.field.text().trim().starts_with(':') {
            "Open a file first, or enter a file name before the line number."
        } else if rows.entries.is_empty() {
            "No visible project files found."
        } else {
            "Try a shorter search or clear the field."
        }
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some(picker) = &mut app.picker {
                picker.search_files(&app.field.text());
            }
        })
    }
}

impl Axio {
    pub(super) fn quick_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        self.show_files(None, back, window, cx);
    }

    pub(super) fn show_files(
        &mut self,
        destination: Option<Destination>,
        back: Back,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut list = FileList {
            destination,
            active_file: self.project().active.clone(),
            ..Default::default()
        };
        let mut rows = self.file_rows(list.destination.is_some(), window, cx);
        list.search(&mut rows, "");
        let initial = list
            .destination
            .as_ref()
            .map(|at| at.initial(&self.editor.text()))
            .unwrap_or_default();
        self.show_rows(list, rows, &initial, back, window, cx);
    }
}

impl FileList {
    fn search(&mut self, rows: &mut Rows, text: &str) {
        let query = text.trim().to_lowercase();
        if rows.query.as_ref() == Some(&query) {
            return;
        }
        self.position = None;
        let normalized = query.replace('\\', "/");
        let mut search = normalized.strip_prefix("./").unwrap_or(&normalized);
        if search.contains(':') && !rows.entries.iter().any(|e| e.searchable == search) {
            search = search
                .strip_suffix(':')
                .filter(|s| !s.is_empty())
                .unwrap_or(search);
            if let Some((path, line, column)) = project::position_suffix(search) {
                self.position = Some((line, column));
                search = path;
            }
        }
        // Editing just a line or column leaves the ranked files and
        // the user's explicit selection unchanged. A rescan must rerank.
        if !search.is_empty() && rows.query.is_some() && self.file_query.as_deref() == Some(search)
        {
            rows.query = Some(query);
            return;
        }
        self.file_query = Some(search.into());

        let current_only = self.position.is_some() && search.is_empty();
        let mut hits: Vec<_> = rows
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !current_only || self.active_file.as_ref() == Some(&e.label))
            .filter_map(|(i, e)| score(&e.label, &e.searchable, search).map(|score| (score, i)))
            .collect();
        hits.sort_unstable();
        let total = hits.len();
        let matches = hits.into_iter().take(ROW_LIMIT).map(|(_, i)| i).collect();
        rows.show(query, matches, total);
    }
}

impl Picker {
    pub(super) fn file_position(&self) -> Option<(usize, usize)> {
        self.shown::<FileList>()?.0.position
    }

    fn search_files(&mut self, query: &str) {
        if let Some((list, rows)) = self.shown_mut::<FileList>() {
            list.search(rows, query);
        }
    }

    fn finish_files(&mut self, query: &str) {
        let Some((list, rows)) = self.shown_mut::<FileList>() else {
            return;
        };
        // The walk appends entries. Their indices stay stable even if a
        // better filename match sorts ahead of a manually selected tab.
        let anchor = rows
            .matches
            .get(rows.selected)
            .copied()
            .filter(|_| rows.moved());
        rows.query = None;
        let previous = list.file_query.take();
        let had_position = list.position.is_some();
        rows.loading = None;
        list.search(rows, query);
        if let Some(index) = anchor
            && list.file_query == previous
            && (had_position == list.position.is_some()
                || previous.as_ref().is_some_and(|path| !path.is_empty()))
        {
            // Keep the chosen tab visible even if it fell past the row limit.
            if rows.matches.len() == ROW_LIMIT && !rows.matches.contains(&index) {
                rows.matches[ROW_LIMIT - 1] = index;
            }
            if let Some(row) = rows.matches.iter().position(|i| *i == index) {
                rows.keep(row);
            }
        }
    }
}

impl Axio {
    fn file_rows(&self, inserting: bool, window: &mut Window, cx: &mut Context<Self>) -> Rows {
        let action = if inserting {
            |it| Command::Prompt(prompt::Command::PlacePath(it))
        } else {
            |it| Command::Files(files::Command::Open(it))
        };
        let data = if inserting { drafts::data_root() } else { None };
        let eligible = move |root: &Path, path: &str| {
            !inserting
                || (super::paths::allowed(path)
                    && !data
                        .as_ref()
                        .is_some_and(|d| root.join(path).starts_with(d)))
        };
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        let root = self.project().root.clone();
        let include = eligible.clone();
        let scan = cx.background_executor().spawn(async move {
            let (mut names, partial) = files(&root, || owner.strong_count() == 0);
            if inserting {
                names.retain(|path| owner.strong_count() != 0 && include(&root, path));
            }
            (names, partial)
        });
        let weak = Arc::downgrade(&token);
        cx.spawn_in(window, async move |this, cx| {
            let (paths, partial) = scan.await;
            let _ = this.update_in(cx, |app, window, cx| {
                if weak.upgrade().is_none() {
                    return;
                }
                let Some(picker) = app.picker.as_mut() else {
                    return;
                };
                let project = &app.projects[app.index];
                picker.entries.extend(
                    paths
                        .into_iter()
                        .filter(|path| !project.buffers.contains_key(path))
                        .map(|path| Entry::new(path.clone(), "", action(path))),
                );
                picker.partial = partial;
                picker.finish_files(&app.field.text());
                app.finish_pending_open(window, cx);
                cx.notify();
            });
        })
        .detach();
        let mut rows = Rows::default();
        rows.loading = Some(token);
        for (path, buffer) in &self.project().buffers {
            if !eligible(&self.project().root, path) {
                continue;
            }
            rows.entries.push(Entry::new(
                path.clone(),
                if buffer.dirty() { "Edited" } else { "Open" },
                action(path.clone()),
            ));
        }
        rows.entries
            .sort_by_key(|e| self.project().quick_rank(&e.label));
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bare_line_uses_only_the_current_tab_even_after_an_empty_query() {
        let mut picker = Picker::with(
            FileList {
                active_file: Some("two.rs".into()),
                ..Default::default()
            },
            Rows::default(),
        );
        for path in ["one.rs", "two.rs"] {
            picker.entries.push(Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            ));
        }
        picker.search_files("");
        picker.search_files(":3");
        assert_eq!(picker.total, 1);
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == "two.rs")
        );
        picker.search_files("");
        assert_eq!(picker.total, 2);
    }

    #[test]
    fn adding_a_line_and_column_keeps_the_file_chosen_by_arrow_keys() {
        let mut picker = Picker::with(FileList::default(), Rows::default());
        for path in ["one/mod.rs", "two/mod.rs", "notes:42", "notes:"] {
            picker.entries.push(Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            ));
        }
        picker.search_files("mod.rs");
        picker.step(true);
        // The scan can complete before the field's edit callback.
        picker.finish_files("mod.rs:4");
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == "two/mod.rs")
        );
        assert_eq!(picker.file_position(), Some((4, 1)));
        for (query, position) in [
            ("mod.rs:", None),
            ("mod.rs:4", Some((4, 1))),
            ("mod.rs:42", Some((42, 1))),
            ("mod.rs:42:", Some((42, 1))),
            ("mod.rs:42:8", Some((42, 8))),
            ("mod.rs:42:8:", Some((42, 8))),
            ("mod.rs:42", Some((42, 1))),
            ("mod.rs", None),
        ] {
            picker.search_files(query);
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == "two/mod.rs"),
                "{query}"
            );
            assert_eq!(picker.file_position(), position);
        }
        picker.search_files("mod");
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == "one/mod.rs")
        );
        for query in ["notes:", "notes:42"] {
            picker.search_files(query);
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == query)
            );
            assert_eq!(picker.file_position(), None);
        }
    }

    #[test]
    fn quick_open_accepts_compiler_locations_and_windows_separators() {
        let mut picker = Picker::with(FileList::default(), Rows::default());
        for path in ["lib/clock.rs", "src/clock.rs"] {
            picker.entries.push(Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            ));
        }
        for query in [
            "src/clock.rs:42:8",
            r"src\clock.rs:42:8",
            "./src/clock.rs:42:8",
        ] {
            picker.search_files(query);
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(path))) if path=="src/clock.rs"),
                "{query}"
            );
            assert_eq!(picker.file_position(), Some((42, 8)));
        }
        for query in [
            ":5",
            "clock:0:2",
            "clock:3:0",
            "clock:2:9999999999999999999999999",
        ] {
            picker.search_files(query);
            assert!(picker.choice().is_none(), "{query}");
        }
        picker.shown_mut::<FileList>().unwrap().0.active_file = Some("src/clock.rs".into());
        picker.search_files(":5:9");
        assert_eq!(picker.total, 1);
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::Open(path))) if path=="src/clock.rs")
        );
        assert_eq!(picker.file_position(), Some((5, 9)));
        picker.entries.push(Entry::new(
            "notes:12".into(),
            "",
            Command::Files(files::Command::Open("notes:12".into())),
        ));
        picker.search_files("notes:12");
        assert_eq!(picker.file_position(), None);
        assert!(
            matches!(picker.choice(), Some(Command::Files(files::Command::Open(path))) if path=="notes:12")
        );
    }

    #[test]
    fn line_numbers_are_optional_and_only_for_files() {
        let mut picker = Picker::with(FileList::default(), Rows::default());
        picker.entries.push(Entry::new(
            "src/clock.rs".into(),
            "",
            Command::Files(files::Command::Open("src/clock.rs".into())),
        ));
        picker.search_files("clock:42");
        assert!(matches!(
            picker.choice(),
            Some(Command::Files(files::Command::Open(_)))
        ));
        assert_eq!(picker.file_position(), Some((42, 1)));
        picker.search_files("clock");
        assert_eq!(picker.file_position(), None);
        picker.search_files("clock:0");
        assert!(picker.choice().is_none());
    }

    #[test]
    fn a_late_scan_preserves_only_a_deliberate_choice_for_the_same_query() {
        let entry = |path: &str| {
            Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            )
        };
        for moved in [true, false] {
            let mut picker = Picker::with(FileList::default(), Rows::default());
            picker.entries = vec![entry("a/sea.txt"), entry("b/sea.txt")];
            picker.search_files("sea");
            if moved {
                picker.step(true);
            }
            for n in 0..100 {
                picker.entries.push(entry(&format!("file-{n}/sea")));
            }
            picker.finish_files("sea");
            assert_eq!(picker.matches.len(), ROW_LIMIT);
            let expected = if moved { "b/sea.txt" } else { "file-0/sea" };
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == expected)
            );
            picker.step(true);
            picker.finish_files("file-41");
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == "file-41/sea")
            );
        }
    }

    #[test]
    fn quick_open_ranks_abbreviations_and_keeps_locations_and_recent_order() {
        let entry = |path: &str| {
            Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            )
        };
        let mut picker = Picker::with(FileList::default(), Rows::default());
        picker.entries = vec![entry("src/svc.rs"), entry("docs/README.md")];
        // An empty query offers the previous tab, listed first.
        picker.search_files("");
        assert_eq!(picker.matches, [0, 1]);
        for path in ["README.md", "src/speech/voice_controller.rs"] {
            picker.entries.push(entry(path));
        }
        picker.finish_files("");
        assert_eq!(picker.matches, [0, 1, 2, 3]);
        for (query, path, position) in [
            ("vc", "src/speech/voice_controller.rs", None),
            (
                "VCtrl:42:8",
                "src/speech/voice_controller.rs",
                Some((42, 8)),
            ),
            (
                r"speech\vc:7",
                "src/speech/voice_controller.rs",
                Some((7, 1)),
            ),
            ("./readme.md", "README.md", None),
            ("svc", "src/svc.rs", None),
        ] {
            picker.search_files(query);
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == path),
                "{query}"
            );
            assert_eq!(picker.file_position(), position, "{query}");
        }
    }

    #[test]
    fn a_better_match_from_the_scan_leaves_a_moved_selection_alone() {
        let entry = |path: &str| {
            Entry::new(
                path.into(),
                "",
                Command::Files(files::Command::Open(path.into())),
            )
        };
        for moved in [true, false] {
            let mut picker = Picker::with(FileList::default(), Rows::default());
            picker.entries = vec![entry("src/svc.rs"), entry("src/mvc.rs")];
            picker.search_files("vc");
            if moved {
                picker.step(true);
            }
            // Enough better matches to push the open tabs past the limit.
            for n in 0..ROW_LIMIT {
                picker
                    .entries
                    .push(entry(&format!("{n}/voice_controller.rs")));
            }
            picker.finish_files("vc");
            assert_eq!(picker.matches.len(), ROW_LIMIT);
            assert_eq!(picker.total, ROW_LIMIT + 2);
            let expected = if moved {
                "src/mvc.rs"
            } else {
                "0/voice_controller.rs"
            };
            assert!(
                matches!(picker.choice(), Some(Command::Files(files::Command::Open(s))) if s == expected)
            );
        }
    }
}
