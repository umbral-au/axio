//! Quick Open's order for project paths. A lower score is a better match,
//! and equal scores keep the caller's order, so recent tabs stay first.

use super::*;

impl Axio {
    pub(crate) fn file_rows(
        &self,
        inserting: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Rows {
        let action = if inserting {
            |it| Command::Prompt(prompt::Command::PlacePath(it))
        } else {
            |it| Command::Files(files::Command::Open(it))
        };
        let data = if inserting { drafts::data_root() } else { None };
        let eligible = move |root: &Path, path: &str| {
            !inserting
                || (files::path_for_prompt(path)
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
        let mut rows = Rows {
            loading: Some(token),
            ..Default::default()
        };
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

impl Picker {
    pub(crate) fn search_paths(&mut self, active: &Option<String>, query: &str) {
        if !self.files {
            self.files = true;
            self.active_file.clone_from(active);
            self.search("");
        }
        self.search(query);
    }

    pub(super) fn finish_files(&mut self, query: &str) {
        // The walk appends entries. Their indices stay stable even if a
        // better filename match sorts ahead of a manually selected tab.
        let anchor = self
            .matches
            .get(self.selected)
            .copied()
            .filter(|_| self.moved);
        self.query = None;
        let previous = self.file_query.take();
        let had_position = self.position.is_some();
        self.loading = None;
        self.search(query);
        if let Some(index) = anchor
            && self.file_query == previous
            && (had_position == self.position.is_some()
                || previous.as_ref().is_some_and(|path| !path.is_empty()))
        {
            // Keep the chosen tab visible even if it fell past the row limit.
            if self.matches.len() == ROW_LIMIT && !self.matches.contains(&index) {
                self.matches[ROW_LIMIT - 1] = index;
            }
            if let Some(row) = self.matches.iter().position(|i| *i == index) {
                self.selected = row;
                self.moved = true;
                self.scroll.scroll_to_item(row);
            }
        }
    }
}

/// The kind of match, the filename's cost, whether the query is split across
/// the path, then the folder's cost.
pub(super) type Score = (u8, u64, bool, u64);

// Each run of consecutive letters adds to a cost. The place values keep one
// run inside a word dearer than any number of runs that start words.
const RUN: u64 = 1;
const WORD: u64 = 1 << 20;
const INSIDE: u64 = 1 << 40;

/// Scores a path against a lowercase query. `folded` is the lowercase label.
pub(super) fn score(label: &str, folded: &str, query: &str) -> Option<Score> {
    let ends = |path: &str| {
        path.strip_suffix(query)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
    };
    if query.is_empty() || folded == query {
        return Some((0, 0, false, 0));
    }
    // Keep fuzzy matches with literal spaces, such as "rls nts" for
    // "release notes". Otherwise try ordered terms across the path.
    let mut letters = folded.chars();
    if !query.chars().all(|c| letters.any(|l| l == c)) {
        if !query.contains(char::is_whitespace) {
            return None;
        }
        let terms = |mut path: &str| {
            for word in query.split_whitespace() {
                let Some((_, rest)) = path.split_once(word) else {
                    return false;
                };
                path = rest;
            }
            true
        };
        let filename = terms(split(folded).1);
        return (filename || terms(folded)).then_some((7, 0, !filename, 0));
    }
    if ends(folded) {
        return Some((1, 0, false, 0));
    }
    let (folder, file) = split(folded);
    if file
        .rfind('.')
        .is_some_and(|dot| ends(&folded[..folder.len() + dot]))
    {
        return Some((2, 0, false, 0));
    }
    let (folder_label, file_label) = split(label);
    let (folder_query, file_query) = split(query);
    let literal = folded.contains(query);
    let parts = cost(file_label, file, file_query).zip(cost(folder_label, folder, folder_query));
    // Every run starts a word, or there is only one run.
    let clear = |cost| cost <= INSIDE + RUN;
    match parts {
        Some((file, folder)) if clear(file) && clear(folder) => Some((3, file, !literal, folder)),
        _ if literal => Some((4, cost(label, folded, query)?, false, 0)),
        Some((file, folder)) => Some((5, file, true, folder)),
        None => Some((6, cost(label, folded, query)?, true, 0)),
    }
}

/// Splits after the last slash.
fn split(path: &str) -> (&str, &str) {
    path.split_at(path.rfind('/').map_or(0, |slash| slash + 1))
}

/// The least cost of finding the query's letters in order.
fn cost(label: &str, folded: &str, query: &str) -> Option<u64> {
    if query.is_empty() {
        return Some(0);
    }
    if folded.starts_with(query) {
        return Some(RUN);
    }
    // The first keystroke usually matches many names. No table is needed.
    if let Some(needle) = query.chars().next().filter(|c| c.len_utf8() == query.len()) {
        return folded
            .chars()
            .zip(starts(label))
            .filter_map(|(c, cost)| (c == needle).then_some(cost))
            .min();
    }
    const NONE: u64 = u64::MAX;
    let query: Vec<_> = query.chars().collect();
    // For each length of the query's start: the least cost so far, and the
    // least cost when its last letter is the letter just read.
    let mut best = vec![NONE; query.len() + 1];
    let mut run = best.clone();
    best[0] = 0;
    for (letter, start) in folded.chars().zip(starts(label)) {
        for n in (1..=query.len()).rev() {
            run[n] = if query[n - 1] == letter {
                run[n - 1].min(best[n - 1].saturating_add(start))
            } else {
                NONE
            };
            best[n] = best[n].min(run[n]);
        }
    }
    best.pop().filter(|cost| *cost != NONE)
}

/// What a run costs when it starts at each letter of the lowercase label.
fn starts(label: &str) -> impl Iterator<Item = u64> {
    // Every source file shares its extension's first letter with many others,
    // so that letter only starts a word when the dot is typed too.
    let extension = label
        .rfind('.')
        .filter(|dot| !label[*dot..].contains('/'))
        .map(|dot| dot + 1);
    let mut previous = '/';
    label.char_indices().flat_map(move |(i, c)| {
        let next = label[i + c.len_utf8()..].chars().next();
        let capital =
            c.is_uppercase() && (!previous.is_uppercase() || next.is_some_and(char::is_lowercase));
        let place = if previous == '/' {
            0
        } else if !c.is_alphanumeric()
            || Some(i) != extension
                && (!previous.is_alphanumeric()
                    || capital
                    || c.is_numeric() && !previous.is_numeric())
        {
            WORD
        } else {
            INSIDE
        };
        previous = c;
        // A capital can have more than one lowercase letter.
        c.to_lowercase()
            .enumerate()
            .map(move |(n, _)| RUN + if n == 0 { place } else { INSIDE })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ties keep the order given, as Quick Open does for recent tabs.
    fn found<'a>(paths: &[&'a str], query: &str) -> Vec<&'a str> {
        let mut hits: Vec<_> = paths
            .iter()
            .enumerate()
            .filter_map(|(i, path)| Some((score(path, &path.to_lowercase(), query)?, i)))
            .collect();
        hits.sort_unstable();
        hits.into_iter().map(|(_, i)| paths[i]).collect()
    }

    #[test]
    fn abbreviations_find_the_words_of_a_filename() {
        let paths = [
            "scripts/vendor/cache.py",
            "src/service.rs",
            "src/svc.rs",
            "src/visual/clock/trail.rs",
            "src/speech/voice_controller.rs",
        ];
        for query in ["vc", "vctrl", "voco", "vc.rs", "speech/vc", "s/s/vc"] {
            assert_eq!(
                found(&paths, query)[0],
                "src/speech/voice_controller.rs",
                "{query}"
            );
        }
        let paths = [
            "app/invoice.swift",
            "app/OldVoiceController.swift",
            "app/VoiceController.swift",
        ];
        assert_eq!(
            found(&paths, "vc"),
            [
                "app/VoiceController.swift",
                "app/OldVoiceController.swift",
                "app/invoice.swift"
            ]
        );
        assert_eq!(
            found(&["a/thaws.ts", "b/HTTPServer.ts"], "hs")[0],
            "b/HTTPServer.ts"
        );
    }

    #[test]
    fn an_extension_does_not_pass_for_a_word() {
        let paths = ["src/theme.rs", "src/timer.rs", "src/text_renderer.rs"];
        assert_eq!(found(&paths, "tr")[0], "src/text_renderer.rs");
        assert_eq!(found(&paths, "t.rs")[0], "src/theme.rs");
    }

    #[test]
    fn names_rank_from_exact_to_scattered() {
        let ranked = [
            "clock.rs",
            "z/clock.rs",
            "z/clock.rs.snap",
            "y/old_clock.rs",
            "x/clean_lock.rs",
            "w/myclock.rs",
            "clock.rs/notes.md",
            "v/cold/rocks.rs",
        ];
        let mut paths = ranked;
        paths.reverse();
        assert_eq!(found(&paths, "clock.rs"), ranked);
        // A whole name wins over a longer one, whatever its extension.
        assert_eq!(
            found(
                &["a/picker_test.rs", "b/picker.rs", "c/picker.tsx"],
                "picker"
            ),
            ["b/picker.rs", "c/picker.tsx", "a/picker_test.rs"]
        );
        // The start of a word wins over the middle of one.
        assert_eq!(
            found(&["a/latest.rs", "b/clock_test.rs"], "test"),
            ["b/clock_test.rs", "a/latest.rs"]
        );
        // A folder's name wins over scattered letters in a filename.
        assert_eq!(
            found(&["lib/search.rs", "src/main.rs"], "src"),
            ["src/main.rs", "lib/search.rs"]
        );
    }

    #[test]
    fn a_typed_path_wins_over_the_same_name_elsewhere() {
        let paths = [
            "docs/README.md",
            "crates/app/src/main.rs",
            "src/app/main.rs",
            "README.md",
            "src/main.rs",
        ];
        assert_eq!(found(&paths, "readme.md")[0], "README.md");
        assert_eq!(found(&paths, "src/main.rs")[0], "src/main.rs");
        assert_eq!(
            found(&paths, "app/src/main.rs")[0],
            "crates/app/src/main.rs"
        );
        assert_eq!(
            found(&paths, "src/ma"),
            ["crates/app/src/main.rs", "src/main.rs", "src/app/main.rs"]
        );
        assert_eq!(
            found(&paths, "app/"),
            ["crates/app/src/main.rs", "src/app/main.rs"]
        );
        assert!(found(&paths, "main/").is_empty());
    }

    #[test]
    fn unicode_names_match_by_word_and_by_letter() {
        let paths = [
            "книга/ветка.rs",
            "声/制動画.rs",
            "звук/ГолосовойКонтроллер.rs",
            "音声/制御_画面.rs",
            "名前/雪.rs",
            "Ünit/Éclair_Über.rs",
        ];
        assert_eq!(found(&paths, "гк")[0], "звук/ГолосовойКонтроллер.rs");
        assert_eq!(found(&paths, "制画")[0], "音声/制御_画面.rs");
        assert_eq!(found(&paths, "名雪")[0], "名前/雪.rs");
        assert_eq!(found(&paths, "éü")[0], "Ünit/Éclair_Über.rs");
        // One capital can lowercase to two characters.
        assert_eq!(found(&["İstanbul_Clock.rs"], "i\u{307}c").len(), 1);
    }

    #[test]
    fn equal_matches_and_an_empty_query_keep_the_order_given() {
        let paths = ["z/mod.rs", "a/mod.rs", "m/mod.rs"];
        for query in ["", "mod", "mod.rs", "m", "md"] {
            assert_eq!(found(&paths, query), paths, "{query}");
        }
    }

    #[test]
    fn spaced_terms_match_in_order_and_prefer_literal_file_names() {
        let paths = [
            "src/controller_voice.rs",
            "src/voice/controller.rs",
            "voice_controller.rs",
            "VoiceController.swift",
            "voice controller.txt",
            "src/violet_controller.rs",
        ];
        let list = found(&paths, "voice controller");
        assert_eq!(list.len(), 4);
        assert_eq!(list[0], "voice controller.txt");
        assert_eq!(list[3], "src/voice/controller.rs");
        assert_eq!(
            found(&paths, "src  voice cont"),
            ["src/voice/controller.rs"]
        );
        assert!(found(&paths, "voice voice").is_empty());
        assert_eq!(
            found(&["release notes.md"], "rls nts"),
            ["release notes.md"]
        );
    }

    #[test]
    fn every_letter_must_appear_in_order() {
        assert!(found(&["src/clock.rs"], "kcolc").is_empty());
        assert!(found(&["src/clock.rs"], "clock.rss").is_empty());
        assert!(found(&["src/clock.rs"], &"c".repeat(4096)).is_empty());
        assert_eq!(found(&["src/clock.rs"], "scrs").len(), 1);
    }
}
