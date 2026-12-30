//! An explicit search of saved questions and replies. Its excerpts stay with
//! the result page that asked for them and never reach disk.

use super::{Part, Saved};
use std::collections::BTreeMap;
use std::ops::Range;

const EXCERPT_CHARS: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Questions,
    Messages,
}

// The scope travels with its query so a result can't be opened with another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    pub query: String,
    pub scope: Scope,
}

impl Search {
    pub fn questions(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            scope: Scope::Questions,
        }
    }

    pub fn messages(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            scope: Scope::Messages,
        }
    }

    pub(super) fn arguments<'a>(&self) -> &'a [&'a str] {
        match self.scope {
            Scope::Questions => &["--search-stdin"],
            Scope::Messages => &["--search-stdin", "--search-in", "messages"],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    question: bool,
    excerpt: String,
}

impl Match {
    pub fn summary(&self) -> String {
        let who = if self.question { "You" } else { "Reply" };
        format!("{who}: {}", self.excerpt)
    }

    fn read(data: &serde_json::Value) -> Option<Self> {
        let excerpt = data["excerpt"].as_str()?;
        if !crate::agent::review_text::visible(excerpt, false)
            || excerpt.chars().count() > EXCERPT_CHARS
        {
            return None;
        }
        Some(Self {
            question: match data["role"].as_str()? {
                "question" => true,
                "reply" => false,
                _ => return None,
            },
            excerpt: excerpt.into(),
        })
    }
}

// The rows come from the same output, so their order already agrees.
pub(super) fn read(out: &str, rows: &[Saved]) -> Result<BTreeMap<String, Match>, &'static str> {
    out.lines()
        .filter(|line| !line.trim().is_empty())
        .zip(rows)
        .map(|(line, row)| {
            serde_json::from_str::<serde_json::Value>(line)
                .ok()
                .and_then(|data| Match::read(&data["match"]))
                .map(|found| (row.id.clone(), found))
                .ok_or("Axio's saved search results were not understood.")
        })
        .collect()
}

impl Part {
    fn text(&self) -> Option<&str> {
        match self {
            Part::Question(text) | Part::Reply(text) | Part::Fragment { text, .. } => Some(text),
            Part::Interrupted => None,
        }
    }

    // Count what Find can select, after a reply's Markdown is rendered.
    pub fn hits(&self, query: &str) -> usize {
        match self {
            Part::Reply(text) => crate::markdown::parse(text)
                .iter()
                .map(|block| crate::find::message_count(&block.text(), query))
                .sum(),
            _ => self
                .text()
                .map_or(0, |text| crate::find::message_count(text, query)),
        }
    }
}

const SPLIT: &str = "The match continues on the next page, so Find can’t select it.";
const UNSELECTABLE: &str = "This page has the match, but Find can’t select it. It may be in a link’s address or in formatting.";

/// Where the exporter found a message search on the page it chose: a part of
/// that page and the byte range in the part's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub part: usize,
    pub start: usize,
    pub end: usize,
    /// The part ends inside the match.
    pub continues: bool,
}

impl Hit {
    /// `None` unless the range is in one of `parts` and holds `query`.
    pub(super) fn read(data: &serde_json::Value, parts: &[Part], query: &str) -> Option<Self> {
        let number = |name: &str| data[name].as_u64().and_then(|n| usize::try_from(n).ok());
        let hit = Self {
            part: number("part")?,
            start: number("start")?,
            end: number("end")?,
            continues: data["continues"].as_bool()?,
        };
        let part = parts.get(hit.part)?;
        let text = part.text()?;
        let found = text.get(hit.start..hit.end).filter(|s| !s.is_empty())?;
        let valid = if hit.continues {
            hit.end == text.len()
                && matches!(
                    part,
                    Part::Fragment {
                        continues: true,
                        ..
                    }
                )
        } else {
            fold(found).contains(&fold(query))
        };
        valid.then_some(hit)
    }

    /// The number Find gives this match when the conversation shows `parts`
    /// from `start` on, or why Find can't select it. Another match never
    /// stands in for it.
    pub fn ordinal(
        &self,
        parts: &[Part],
        start: usize,
        query: &str,
    ) -> Result<usize, &'static str> {
        if self.continues {
            return Err(SPLIT);
        }
        let range = self.start..self.end;
        let number = match parts.get(self.part) {
            Some(Part::Reply(text)) => rendered(text, range, query),
            Some(part) => part.text().and_then(|text| number(text, range, query)),
            None => None,
        }
        .ok_or(UNSELECTABLE)?;
        let before = parts.get(start..self.part).ok_or(UNSELECTABLE)?;
        Ok(before.iter().map(|part| part.hits(query)).sum::<usize>() + number)
    }
}

// Lower case can depend on the letters around a sigma, which a slice loses.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'ς' { 'σ' } else { c })
        .collect()
}

/// Find's number in `text` for the match at `range`, or `None` when Find
/// steps over that exact range.
fn number(text: &str, range: Range<usize>, query: &str) -> Option<usize> {
    let count = |text: &str| crate::find::message_count(text, query);
    let found = text.get(range.clone())?;
    let last = range.start + found.char_indices().next_back()?.0;
    let number = count(&text[..range.end]);
    (count(found) == 1 && count(&text[..last]) + 1 == number).then_some(number)
}

/// Find's number in a rendered reply for the match at `range` of its source.
/// One letter of the match is swapped for a private character to see where
/// the renderer puts it. `None` when it is not shown, the match is not shown
/// as written, or the swap changes anything else.
fn rendered(source: &str, range: Range<usize>, query: &str) -> Option<usize> {
    let found = source.get(range.clone())?;
    let letter = |keep: fn(char) -> bool| found.char_indices().find(|&(_, c)| keep(c));
    let (offset, letter) = letter(char::is_alphabetic)
        .or_else(|| letter(char::is_numeric))
        .or_else(|| letter(|c| !c.is_whitespace()))?;
    let mark = ('\u{e000}'..='\u{f8ff}').find(|&c| !source.contains(c))?;
    let at = range.start + offset;
    let mut marked = source[..at].to_owned();
    marked.push(mark);
    marked.push_str(&source[at + letter.len_utf8()..]);

    let texts = |source: &str, marker| -> Vec<String> {
        let blocks = crate::markdown::parse_reply(source, false, marker);
        blocks.iter().map(|block| block.text()).collect()
    };
    let (shown, marked) = (texts(source, None), texts(&marked, Some((mark, letter))));
    let restored = marked
        .iter()
        .map(|text| text.replace(mark, &letter.to_string()));
    if !restored.eq(shown.iter().cloned()) {
        return None;
    }
    let mut places = marked
        .iter()
        .enumerate()
        .flat_map(|(block, text)| text.match_indices(mark).map(move |(at, _)| (block, at)));
    let (block, at) = places.next()?;
    if places.next().is_some() {
        return None;
    }
    let start = at.checked_sub(offset)?;
    let range = start..start + found.len();
    if shown[block].get(range.clone()) != Some(found) {
        return None;
    }
    let count = |text: &String| crate::find::message_count(text, query);
    let before: usize = shown[..block].iter().map(count).sum();
    Some(before + number(&shown[block], range, query)?)
}

#[cfg(test)]
mod tests {
    use super::super::page;
    use super::*;
    use serde_json::json;

    fn row(id: &str, found: serde_json::Value) -> String {
        json!({"id":id,"first":"Reef notes","turns":2,"state":"ready","match":found}).to_string()
    }

    #[test]
    fn excerpts_belong_only_to_a_search_that_asked_for_replies() {
        let out = [
            row("one", json!({"role":"reply","excerpt":"…low tide at noon"})),
            row(
                "two",
                json!({"role":"question","excerpt":"When is low tide?"}),
            ),
        ]
        .join("\n");
        let found = page(&out, 0, Some(&Search::messages("tide"))).unwrap();
        assert_eq!(found.rows.len(), 2);
        assert_eq!(found.matches["one"].summary(), "Reply: …low tide at noon");
        assert_eq!(found.matches["two"].summary(), "You: When is low tide?");
        for ordinary in [None, Some(&Search::questions("tide"))] {
            assert!(page(&out, 0, ordinary).unwrap().matches.is_empty());
        }
    }

    #[test]
    fn a_reply_search_refuses_missing_or_unsafe_excerpts() {
        let search = Search::messages("tide");
        let long = "é".repeat(EXCERPT_CHARS);
        let good = row("one", json!({"role":"reply","excerpt":long}));
        assert!(page(&good, 0, Some(&search)).is_ok());
        for bad in [
            json!(null),
            json!("tide"),
            json!({"role":"tool","excerpt":"tide"}),
            json!({"role":"reply"}),
            json!({"role":"reply","excerpt":""}),
            json!({"role":"reply","excerpt":" \u{a0}"}),
            json!({"role":"reply","excerpt":"two\nlines"}),
            json!({"role":"reply","excerpt":"two\u{2028}lines"}),
            json!({"role":"reply","excerpt":"hidden\u{202e}tide"}),
            json!({"role":"reply","excerpt":"\u{1b}[31mtide"}),
            json!({"role":"reply","excerpt":format!("{long}é")}),
        ] {
            let out = [good.clone(), row("two", bad.clone())].join("\n");
            assert!(page(&out, 0, Some(&search)).is_err(), "{bad}");
        }
        let plain = r#"{"id":"one","first":"tide","turns":1,"state":"ready"}"#;
        assert!(page(plain, 0, Some(&search)).is_err());
        assert!(page(plain, 0, None).is_ok());
    }

    #[test]
    fn the_hidden_boundary_row_keeps_no_excerpt() {
        let out = (0..51)
            .map(|i| row(&format!("row{i}"), json!({"role":"reply","excerpt":"tide"})))
            .collect::<Vec<_>>()
            .join("\n");
        let found = page(&out, 0, Some(&Search::messages("tide"))).unwrap();
        assert_eq!((found.rows.len(), found.matches.len()), (50, 50));
        assert!(!found.matches.contains_key("row50"));
    }

    fn fragment(text: &str, continues: bool) -> Part {
        Part::Fragment {
            question: false,
            text: text.into(),
            continued: !continues,
            continues,
        }
    }

    // The match at the nth place `text` appears in a part's source.
    fn hit(parts: &[Part], part: usize, text: &str, nth: usize) -> Hit {
        let (start, _) = parts[part]
            .text()
            .unwrap()
            .match_indices(text)
            .nth(nth)
            .unwrap();
        Hit {
            part,
            start,
            end: start + text.len(),
            continues: false,
        }
    }

    #[test]
    fn the_exact_match_gets_the_number_find_shows() {
        let parts = [
            fragment("**calm** reef", false),
            Part::Interrupted,
            Part::Question("Where is the reef?".into()),
            Part::Reply(
                "- `rg tide` · done\n\nLow **tide** by the [reef](https://example.invalid/tide)."
                    .into(),
            ),
            Part::Question("When is low Tide?".into()),
        ];
        let ordinal =
            |part, text, nth, query| hit(&parts, part, text, nth).ordinal(&parts, 0, query);
        // The call before the reply holds the phrase too, and Find counts it.
        assert_eq!(ordinal(3, "tide", 1, "tide"), Ok(2));
        assert_eq!(ordinal(4, "Tide", 0, "tide"), Ok(3));
        assert_eq!(ordinal(0, "reef", 0, "reef"), Ok(1));
        assert_eq!(ordinal(3, "reef", 0, "REEF"), Ok(3));
        // A fragment shows its source, and a whole reply does not.
        assert_eq!(ordinal(0, "**calm", 0, "**calm"), Ok(1));
        assert_eq!(ordinal(3, "**tide", 0, "**tide"), Err(UNSELECTABLE));
        // The address is never shown, so no visible match stands in for it.
        assert_eq!(ordinal(3, "tide", 2, "tide"), Err(UNSELECTABLE));
        // Parts above the first one shown don't count.
        let shown = hit(&parts, 3, "tide", 1);
        assert_eq!(shown.ordinal(&parts, 3, "tide"), Ok(2));
        assert_eq!(shown.ordinal(&parts, 4, "tide"), Err(UNSELECTABLE));
        assert_eq!(parts[1].hits("reef"), 0);
    }

    #[test]
    fn a_match_is_followed_through_markdown_or_not_selected() {
        for (source, text, nth, expected) in [
            ("# Low tide\n\n1. tide\n2. *tide*", "tide", 2, Some(3)),
            ("```sh\nrg tide\n```\n\ntide", "tide", 1, Some(2)),
            ("| a | b |\n|---|---|\n| tide | tide |", "tide", 1, Some(2)),
            ("| a | b |\n|---|---|\n| 山 | 1 |", "山", 0, Some(1)),
            ("| a | b |\n|---|---|\n| 🌊 | 1 |", "🌊", 0, Some(1)),
            ("| a | b |\n|---|---|\n| 👩‍💻 | 1 |", "👩‍💻", 0, Some(1)),
            ("[tide](https://example.invalid/tide)", "tide", 0, Some(1)),
            ("[tide](https://example.invalid/tide)", "tide", 1, None),
            ("![x](tide.png \"tide\") tide", "tide", 0, None),
            ("![x](tide.png \"tide\") tide", "tide", 2, Some(1)),
            ("```tide\nreef\n```\n\ntide", "tide", 0, None),
            ("山 <b>tide</b> 🌊 tide", "tide", 1, Some(2)),
            ("a &amp; b & c", "&", 0, None),
            ("a &amp; b & c", "&", 1, Some(2)),
            ("in 12 of 12", "12", 1, Some(2)),
            // Find pairs the letters differently once the marks are gone.
            ("a**aaa**", "aa", 0, None),
        ] {
            let parts = [Part::Reply(source.into())];
            assert_eq!(
                hit(&parts, 0, text, nth).ordinal(&parts, 0, text).ok(),
                expected,
                "{source:?} {nth}"
            );
        }
    }

    #[test]
    fn a_match_position_must_be_in_the_page_and_hold_the_phrase() {
        let parts = [
            Part::Question("山 Tide".into()),
            Part::Interrupted,
            fragment("low ti", true),
        ];
        let read = |part: i64, start: i64, end: i64, continues: bool| {
            let data = json!({"part":part,"start":start,"end":end,"continues":continues});
            Hit::read(&data, &parts, "tide")
        };
        assert_eq!(read(0, 4, 8, false), Some(hit(&parts, 0, "Tide", 0)));
        let split = read(2, 4, 6, true).unwrap();
        assert_eq!(split.ordinal(&parts, 0, "tide"), Err(SPLIT));
        for (part, start, end, continues) in [
            (0, 4, 7, false),
            (0, 4, 9, false),
            (0, 1, 8, false),
            (0, 8, 4, false),
            (0, 4, 4, false),
            (0, -1, 8, false),
            (0, 4, 8, true),
            (1, 0, 0, false),
            (2, 4, 6, false),
            (2, 4, 5, true),
            (2, 6, 6, true),
            (3, 0, 4, false),
        ] {
            assert_eq!(read(part, start, end, continues), None, "{part} {start}");
        }
        for bad in [
            json!(null),
            json!([0, 4, 8]),
            json!({"part":0,"start":4,"end":8}),
            json!({"part":0,"start":4,"end":"8","continues":false}),
        ] {
            assert_eq!(Hit::read(&bad, &parts, "tide"), None, "{bad}");
        }
        // The final sigma folds with the letters around it.
        let parts = [Part::Question("ΟΔΟΣ".into())];
        let data = json!({"part":0,"start":4,"end":8,"continues":false});
        assert!(Hit::read(&data, &parts, "ος").is_some());
    }

    #[cfg(unix)]
    mod cli {
        use super::*;
        use crate::project::fixture;
        use crate::saved::Cursor;
        use std::os::unix::fs::PermissionsExt;
        use std::path::{Path, PathBuf};

        // Logs its arguments and the piped phrase, then prints a fixed answer.
        fn fake(dir: &Path, list: &str, export: &str) -> PathBuf {
            let exe = dir.join("fake-axio");
            std::fs::write(dir.join("list.out"), list).unwrap();
            std::fs::write(dir.join("export.out"), export).unwrap();
            let script = format!(
                "#!/bin/sh\necho \"$*|$(cat)\" >> '{d}/args.log'\n\
                 if [ \"$2\" = export ]; then cat '{d}/export.out'; else cat '{d}/list.out'; fi\n",
                d = dir.display()
            );
            std::fs::write(&exe, script).unwrap();
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
            exe
        }

        #[test]
        fn only_a_reply_search_adds_its_flag_and_the_phrase_stays_on_the_pipe() {
            let dir = fixture();
            let cursor = Cursor {
                page: 1,
                pages: 3,
                snapshot: format!("7-{}", "a".repeat(64)),
            };
            let export = json!({"version":1,"id":"one","damaged":false,"page":2,"pages":3,
                "snapshot":cursor.snapshot,"parts":[{"kind":"reply","text":"low tide"}],"recall":[],
                "match":{"part":0,"start":0,"end":8,"continues":false}});
            let list = row("one", json!({"role":"reply","excerpt":"low tide"}));
            let exe = fake(&dir, &list, &export.to_string());
            for search in [Search::questions("low tide"), Search::messages("low tide")] {
                super::super::super::list(&exe, &dir, Some(&search), 0).unwrap();
                let view =
                    super::super::super::transcript(&exe, &dir, "one", Some(&search), 0).unwrap();
                assert_eq!(view.cursor.page, 2);
                let turned =
                    super::super::super::turn_page(&exe, &dir, "one", &cursor, Some(&search), None)
                        .unwrap();
                let hit =
                    (search.scope == Scope::Messages).then(|| hit(&view.parts, 0, "low tide", 0));
                assert_eq!((view.hit, turned.hit), (hit, hit));
            }
            super::super::super::list(&exe, &dir, None, 0).unwrap();
            let log = std::fs::read_to_string(dir.join("args.log")).unwrap();
            let lines: Vec<_> = log.lines().collect();
            let listing = "sessions --json --limit 51 --offset 0";
            let latest = "sessions export one --json --page latest --with-recall";
            let mut expected = Vec::new();
            for flags in ["--search-stdin", "--search-stdin --search-in messages"] {
                expected.push(format!("{listing} {flags}|low tide"));
                // Opening a reply result checks its own row and nothing else.
                expected.push(if flags.ends_with("messages") {
                    let key = crate::drafts::fingerprint(b"one");
                    format!("sessions --json --select-stdin --limit 128|{key}")
                } else {
                    format!("{listing} {flags}|low tide")
                });
                expected.push(format!("{latest} {flags}|low tide"));
                expected.push(format!(
                    "{latest} --snapshot {} {flags}|low tide",
                    cursor.snapshot
                ));
            }
            expected.push(format!("{listing}|"));
            assert_eq!(lines, expected);
        }

        #[test]
        fn a_page_with_a_wrong_match_position_is_refused() {
            let dir = fixture();
            let export = json!({"version":1,"id":"one","damaged":false,"page":1,"pages":1,
                "snapshot":format!("7-{}", "a".repeat(64)),"recall":[],
                "parts":[{"kind":"reply","text":"high tide"}],
                "match":{"part":0,"start":0,"end":8,"continues":false}});
            let exe = fake(&dir, &row("one", json!(null)), &export.to_string());
            let open =
                |search| super::super::super::transcript(&exe, &dir, "one", Some(&search), 0);
            assert!(open(Search::messages("low tide")).is_err());
            assert_eq!(open(Search::questions("low tide")).unwrap().hit, None);
        }

        #[test]
        fn a_reply_result_that_changed_is_not_opened() {
            let dir = fixture();
            let search = Search::messages("low tide");
            let busy = r#"{"id":"one","first":"tide","turns":1,"state":"in_use"}"#;
            for (list, message) in [
                ("", "That saved chat is not in this project."),
                (busy, "That saved chat is unavailable. Refresh the list."),
            ] {
                let exe = fake(&dir, list, "{}");
                assert_eq!(
                    super::super::super::transcript(&exe, &dir, "one", Some(&search), 0),
                    Err(message)
                );
            }
            let log = std::fs::read_to_string(dir.join("args.log")).unwrap();
            assert!(!log.contains("export"), "{log}");
        }
    }

    #[test]
    #[ignore = "requires locally built engine"]
    fn bundled_engine_searches_replies_only_when_asked() {
        use super::super::{base, listing, transcript_by};
        use crate::project::fixture;
        let (dir, data) = (fixture(), fixture());
        let exe = std::path::PathBuf::from(std::env::var_os("AXIO_TEST_ENGINE").expect("engine"));
        let script = data.join("script.json");
        std::fs::write(&script, r#"{"replies":[[{"text":"The reef is calm."}]]}"#).unwrap();
        let isolated = || {
            let mut cmd = base(&exe, &dir);
            cmd.env_clear()
                .env("HOME", &*data)
                .env("AXIO_DIR", &*data)
                .env("AXIO_DEV_SCRIPT", &script)
                .env("PATH", "/usr/bin:/bin");
            cmd
        };
        let asked = isolated()
            .args(["ask", "--new-session", "lagoon", "Where is the boat?"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(asked.success());
        let search = |search: Search| listing(&isolated, Some(&search), 0).unwrap();
        assert!(search(Search::questions("reef is")).rows.is_empty());
        let reply = search(Search::messages("REEF is"));
        assert_eq!(reply.rows.len(), 1);
        let shown = reply.matches["lagoon"].summary();
        assert!(
            shown.starts_with("Reply: ") && shown.contains("reef is"),
            "{shown}"
        );
        let question = search(Search::messages("the boat"));
        assert!(question.matches["lagoon"].summary().starts_with("You: "));
        let view =
            transcript_by(&isolated, "lagoon", Some(&Search::messages("reef is")), 0).unwrap();
        let hit = view.hit.unwrap();
        assert!(matches!(view.parts[hit.part], Part::Reply(_)));
        assert_eq!(hit.ordinal(&view.parts, 0, "reef is"), Ok(1));
    }
}
