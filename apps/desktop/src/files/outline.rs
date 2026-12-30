use crate::*;
use picker::{Entry, List, Picker, ROW_LIMIT, Rows, folded, list::Fill};
use project::lines::Target;
use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone)]
pub struct SymbolJump {
    source: Arc<Target>,
    line: usize,
    pub range: Range<usize>,
}

#[cfg(test)]
impl SymbolJump {
    pub fn sample(source: Target) -> Self {
        Self {
            source: Arc::new(source),
            line: 1,
            range: 0..0,
        }
    }
}

struct Outline {
    source: Arc<Target>,
}

impl List for Outline {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Go to symbol in file".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (23, "Search symbols in this file")
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Go")
    }

    fn nothing(&self, rows: &Rows, _: &Axio) -> &'static str {
        if rows.entries.is_empty() {
            "No declarations or headings found in this file."
        } else {
            "Try a shorter search or clear the field."
        }
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            let query = app.field.text();
            if let Some((_, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                Self::search(rows, &query);
            }
        })
    }
}

impl Outline {
    fn new(target: Target, text: &str) -> Option<(Self, Rows)> {
        let (symbols, mut partial) = symbols::index(&target.path, text)?;
        let source = Arc::new(target);
        let mut rows = Rows::default();
        for symbol in symbols {
            let mut label = symbol.name.chars().take(160).collect::<String>();
            if !agent::review_text::visible(&label, false) {
                partial = true;
                continue;
            }
            if label.len() < symbol.name.len() {
                label.push('…');
            }
            let mut entry = Entry::new(
                label,
                &format!("{} · Line {}", symbol.kind, symbol.line),
                Command::Files(files::Command::JumpToSymbol(SymbolJump {
                    source: source.clone(),
                    line: symbol.line,
                    range: symbol.range,
                })),
            );
            entry.searchable = folded(&symbol.name);
            rows.entries.push(entry);
        }
        rows.partial = partial;
        Some((Self { source }, rows))
    }

    fn search(rows: &mut Rows, text: &str) {
        let query = folded(text);
        if rows.query.as_ref() == Some(&query) {
            return;
        }
        let mut search = query.as_str();
        let mut symbol_line = None;
        if let Some((name, suffix)) = search.rsplit_once(':')
            && let Ok(line) = suffix.parse::<usize>()
            && !rows.entries.iter().any(|e| e.searchable == search)
        {
            symbol_line = Some(line);
            search = name.trim_end();
        }
        let mut hits: Vec<_> = rows
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                if let (Some(line), Command::Files(files::Command::JumpToSymbol(jump))) =
                    (symbol_line, &e.command)
                    && line != jump.line
                {
                    return None;
                }
                picker::rank(&e.searchable, search).map(|score| (score, i))
            })
            .collect();
        hits.sort_unstable();
        let total = hits.len();
        let matches = hits.into_iter().take(ROW_LIMIT).map(|(_, i)| i).collect();
        rows.show(query, matches, total);
    }
}

impl Picker {
    fn shows_symbol(&self, jump: &SymbolJump, query: &str) -> bool {
        self.shown::<Outline>().is_some_and(|(outline, _)| Arc::ptr_eq(&outline.source, &jump.source))
            && self.query.as_ref() == Some(&folded(query))
            && self.matches.iter().any(|&index| {
                matches!(&self.entries[index].command, Command::Files(files::Command::JumpToSymbol(hit)) if hit.range == jump.range)
            })
    }
}

impl Axio {
    pub(super) fn open_outline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_for_jump(window, cx) else {
            return;
        };
        let Some(target) = self.line_target() else {
            return;
        };
        let Some((outline, rows)) = Outline::new(target, &self.document.text()) else {
            self.tell("Symbol search supports Rust, Python, JavaScript, TypeScript and Markdown.");
            self.focus_surface(window, cx);
            return;
        };
        self.show_rows(outline, rows, "", back, window, cx);
    }

    pub fn check_symbol(
        &mut self,
        jump: &SymbolJump,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // A delayed click can arrive after the list was filtered or reopened.
        if self.decision_pending(window)
            || !self
                .picker
                .as_ref()
                .is_some_and(|p| p.shows_symbol(jump, &self.field.text()))
        {
            return false;
        }
        if self.line_target().is_some_and(|current| {
            current.project == jump.source.project
                && current.path == jump.source.path
                && current.revision == jump.source.revision
        }) {
            return true;
        }
        self.dismiss_picker(window, cx);
        self.tell("The file changed. Open Go to Symbol again.");
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(text: &str) -> Picker {
        let (outline, mut rows) = Outline::new(
            Target {
                project: 1,
                path: "notes.md".into(),
                revision: 5,
                selection: project::Selection {
                    anchor: 0,
                    caret: 0,
                },
            },
            text,
        )
        .unwrap();
        Outline::search(&mut rows, "");
        Picker::with(outline, rows)
    }

    #[test]
    fn symbol_filter_reaches_duplicates_beyond_visible_rows_by_line() {
        let mut list = outline(&"# Read more\r\n".repeat(120));
        assert_eq!((list.matches.len(), list.total), (ROW_LIMIT, 120));
        Outline::search(&mut list, "rm:119");
        assert_eq!(list.matches, [118]);
        let Some(Command::Files(files::Command::JumpToSymbol(jump))) = list.choice() else {
            panic!()
        };
        assert!(list.shows_symbol(&jump, "rm:119"));
        Outline::search(&mut list, ":87");
        assert_eq!(list.matches, [86]);
        assert!(!list.shows_symbol(&jump, ":87"));
        Outline::search(&mut list, ":0");
        assert_eq!(list.total, 0);
        let mut list = outline("# Read:12");
        Outline::search(&mut list, "Read:12");
        assert_eq!(list.total, 1);
    }

    #[test]
    fn symbol_filter_normalizes_accents_without_moving_the_selection() {
        let text = "# 🌊\n# cafe\u{301}\n# Next";
        let mut list = outline(text);
        Outline::search(&mut list, "CAFÉ");
        let Some(Command::Files(files::Command::JumpToSymbol(jump))) = list.choice() else {
            panic!("missing accented name")
        };
        assert_eq!(&text[jump.range.clone()], "cafe\u{301}");
        assert!(list.shows_symbol(&jump, "CAFÉ"));
        let mut reopened = outline(text);
        Outline::search(&mut reopened, "CAFÉ");
        assert!(!reopened.shows_symbol(&jump, "CAFÉ"));
    }
}
