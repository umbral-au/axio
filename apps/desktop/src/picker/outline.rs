use super::*;
use project::lines::Target;
use std::ops::Range;

#[derive(Clone)]
pub struct SymbolJump {
    source: Arc<Target>,
    pub(super) line: usize,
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

pub fn folded(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    icu_normalizer::ComposingNormalizer::new_nfc()
        .normalize(&lower)
        .into_owned()
}

impl Picker {
    pub(super) fn outline(target: Target, text: &str) -> Option<Self> {
        let (symbols, partial) = symbols::index(&target.path, text)?;
        let source = Arc::new(target);
        let mut picker = Self {
            symbols: Some(source.clone()),
            rows: Rows {
                partial,
                ..Default::default()
            },
            ..Default::default()
        };
        for symbol in symbols {
            let mut label = symbol.name.chars().take(160).collect::<String>();
            if !agent::review_text::visible(&label, false) {
                picker.partial = true;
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
            picker.entries.push(entry);
        }
        picker.search("");
        Some(picker)
    }

    fn shows_symbol(&self, jump: &SymbolJump, query: &str) -> bool {
        self.symbols.as_ref().is_some_and(|source| Arc::ptr_eq(source, &jump.source))
            && self.query.as_ref() == Some(&folded(query))
            && self.matches.iter().any(|&index| {
                matches!(&self.entries[index].command, Command::Files(files::Command::JumpToSymbol(hit)) if hit.range == jump.range)
            })
    }
}

impl Axio {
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
        Picker::outline(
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
        .unwrap()
    }

    #[test]
    fn symbol_filter_reaches_duplicates_beyond_visible_rows_by_line() {
        let mut list = outline(&"# Read more\r\n".repeat(120));
        assert_eq!((list.matches.len(), list.total), (ROW_LIMIT, 120));
        list.search("rm:119");
        assert_eq!(list.matches, [118]);
        let Some(Command::Files(files::Command::JumpToSymbol(jump))) = list.choice() else {
            panic!()
        };
        assert!(list.shows_symbol(&jump, "rm:119"));
        list.search(":87");
        assert_eq!(list.matches, [86]);
        assert!(!list.shows_symbol(&jump, ":87"));
        list.search(":0");
        assert_eq!(list.total, 0);
        let mut list = outline("# Read:12");
        list.search("Read:12");
        assert_eq!(list.total, 1);
    }

    #[test]
    fn symbol_filter_normalizes_accents_without_moving_the_selection() {
        let text = "# 🌊\n# cafe\u{301}\n# Next";
        let mut list = outline(text);
        list.search("CAFÉ");
        let Some(Command::Files(files::Command::JumpToSymbol(jump))) = list.choice() else {
            panic!("missing accented name")
        };
        assert_eq!(&text[jump.range.clone()], "cafe\u{301}");
        assert!(list.shows_symbol(&jump, "CAFÉ"));
        let mut reopened = outline(text);
        reopened.search("CAFÉ");
        assert!(!reopened.shows_symbol(&jump, "CAFÉ"));
    }
}
