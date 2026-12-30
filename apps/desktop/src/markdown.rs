//! Turns a reply's Markdown into styled blocks for the conversation view.
//!
//! A reply is untrusted text. Nothing in it runs, loads or is interpreted
//! as markup beyond the styles below, and a link only ever becomes a
//! destination that [`target`] has classified.

use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::path::{Path, PathBuf};

pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const CODE: u8 = 4;
pub const STRIKE: u8 = 8;
pub const MUTED: u8 = 16;
pub const SUCCESS: u8 = 32;
pub const WARNING: u8 = 64;
pub const LIVE: u8 = 128;

// Deeper nesting is drawn at this depth, so hostile input cannot push
// text off the page.
const DEPTH: u8 = 6;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Kind {
    Paragraph,
    Heading,
    Item,
    Code,
    Table,
    Rule,
    Prompt,
    Head,
    Label,
}

#[derive(Debug, PartialEq, Clone, Default)]
pub struct Run {
    pub text: String,
    pub style: u8,
    pub href: Option<String>,
}
impl Run {
    // The clock and the pause below a reply are painted separately. A
    // tick or a pause cannot move the links or rewrite a selection.
    pub fn display(&self) -> &str {
        if self.style == LIVE {
            "\u{2007}\u{2007}\u{2007}\u{2007}\u{2007}\u{2007}"
        } else {
            &self.text
        }
    }

    pub fn new(text: impl Into<String>, style: u8) -> Self {
        Self {
            text: text.into(),
            style,
            href: None,
        }
    }
    pub fn link(text: impl Into<String>, href: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: 0,
            href: Some(href.into()),
        }
    }
}

#[derive(Debug, PartialEq, Clone)]
pub struct Block {
    pub kind: Kind,
    // A heading's level, or how far a list item or quote is indented.
    pub level: u8,
    pub quoted: bool,
    pub runs: Vec<Run>,
    // A code block's language, shown beside its copy action.
    pub label: String,
    // The action that copies a code block.
    pub href: Option<String>,
    // The turn that a message started, or 0. The view finds it again by this.
    pub turn: u64,
}
impl Block {
    pub fn new(kind: Kind, runs: Vec<Run>) -> Self {
        Self {
            kind,
            level: 0,
            quoted: false,
            runs,
            label: String::new(),
            href: None,
            turn: 0,
        }
    }
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
    // One line of JSON, which the native view reads a block at a time.
    #[cfg(any(test, axio_appkit))]
    pub fn line(&self) -> String {
        let kind = match self.kind {
            Kind::Paragraph => "p",
            Kind::Heading => "h",
            Kind::Item => "item",
            Kind::Code => "code",
            Kind::Table => "table",
            Kind::Rule => "rule",
            Kind::Prompt => "prompt",
            Kind::Head => "head",
            Kind::Label => "label",
        };
        let runs: Vec<_> = self
            .runs
            .iter()
            .map(|r| serde_json::json!([r.display(), r.style, r.href]))
            .collect();
        serde_json::json!({
            "k": kind,
            "n": self.level,
            "q": self.quoted,
            "r": runs,
            "l": self.label,
            "a": self.href,
            "t": self.turn,
        })
        .to_string()
    }
}

// Control characters can hide or reorder what a reply appears to say.
pub(crate) fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !(c.is_control() && !matches!(c, '\n' | '\t'))
                && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}')
        })
        .collect()
}

/// Text without what a program sent to a terminal, such as a colour. What is
/// left of a sequence could split a word that says what follows it.
pub(crate) fn without_sequences(text: &str) -> String {
    let starts = [
        '\u{1b}', '\u{90}', '\u{98}', '\u{9b}', '\u{9d}', '\u{9e}', '\u{9f}',
    ];
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(starts) {
        plain.push_str(&rest[..at]);
        rest = after_sequence(&rest[at..]);
    }
    plain.push_str(rest);
    plain
}

// The text behind the terminal sequence that `text` starts with, as ECMA-48
// describes them. A string that does not end hides at most its line.
fn after_sequence(text: &str) -> &str {
    let body = &text[text.chars().next().map_or(0, char::len_utf8)..];
    let (kind, body) = if text.starts_with('\u{1b}') {
        match body.chars().next() {
            Some(c @ ' '..='/') => (c, body),
            Some(c @ '0'..='~') => (c, &body[1..]),
            _ => return body,
        }
    } else if text.starts_with('\u{9b}') {
        ('[', body)
    } else {
        (']', body)
    };
    match kind {
        // Parameters, then one last character.
        '[' | ' '..='/' => {
            let held = if kind == '[' { '?' } else { '/' };
            let body = body.trim_start_matches(|c| (' '..=held).contains(&c));
            &body[usize::from(body.starts_with(|c: char| c.is_ascii_graphic()))..]
        }
        ']' | 'P' | 'X' | '^' | '_' => {
            let ends = ['\u{7}', '\u{18}', '\u{1a}', '\u{1b}', '\u{9c}', '\n'];
            let body = &body[body.find(ends).unwrap_or(body.len())..];
            match body.chars().next() {
                Some('\u{1b}') => body.strip_prefix("\u{1b}\\").unwrap_or(body),
                None | Some('\n') => body,
                Some(c) => &body[c.len_utf8()..],
            }
        }
        _ => body,
    }
}

fn append(runs: &mut Vec<Run>, run: Run) {
    match runs.last_mut() {
        Some(last) if last.style == run.style && last.href == run.href => {
            last.text.push_str(&run.text)
        }
        _ => runs.push(run),
    }
}

pub(crate) const TABLE_SEPARATOR: &str = " │ ";

#[derive(Default)]
struct Table {
    columns: Vec<(Alignment, usize)>,
    cells: Vec<(usize, Vec<Run>)>,
}

impl Table {
    // The parser fills missing cells and discards extra ones, so every
    // row, including the header, has exactly one cell per column.
    fn cell(&mut self, mut runs: Vec<Run>, marker: Option<(char, char)>) {
        for run in &mut runs {
            if run.text.contains(['\t', '\n']) {
                run.text = run.text.replace(['\t', '\n'], " ");
            }
        }
        let column = self.cells.len() % self.columns.len();
        if column + 1 == self.columns.len() {
            while let Some(run) = runs.last_mut() {
                run.text.truncate(run.text.trim_end_matches(' ').len());
                if !run.text.is_empty() {
                    break;
                }
                runs.pop();
            }
        }
        // A single grapheme can span a link or style boundary.
        let mut text: String = runs.iter().map(|r| r.text.as_str()).collect();
        // Saved search marks one character to find it after rendering.
        // Measure the original grapheme so the mark cannot move a column.
        if let Some((mark, letter)) = marker
            && text.contains(mark)
        {
            text = text.replace(mark, &letter.to_string());
        }
        self.cells.push((axio_term::width(&text), runs));
    }

    fn layout(&mut self, out: &mut Vec<Run>, writing_row: bool) {
        const WIDTH: usize = 80;
        let count = self.columns.len();
        // An unfinished link can show its whole address until the
        // closing parenthesis. Only finished rows set the widths.
        let mut finished = self.cells.chunks(count);
        if writing_row && finished.len() > 1 {
            finished.next_back();
        }
        for row in finished.clone() {
            for ((_, widest), (width, _)) in self.columns.iter_mut().zip(row) {
                *widest = (*widest).max(*width);
            }
        }
        let separator = |column: usize, empty: bool| match column {
            0 => "",
            _ if column + 1 == count && empty => TABLE_SEPARATOR.trim_end(),
            _ => TABLE_SEPARATOR,
        };
        let padding = |column: usize, width: usize, empty: bool| {
            if column + 1 == count && empty {
                return (0, 0);
            }
            let (align, widest) = self.columns[column];
            let space = widest.saturating_sub(width);
            let before = match align {
                Alignment::Right => space,
                Alignment::Center => space / 2,
                Alignment::Left | Alignment::None => 0,
            };
            let after = if column + 1 < count {
                space - before
            } else {
                0
            };
            (before, after)
        };
        // Don't push a short row past the usual chat width. Even when
        // it already wraps, allow at most one more line of padding.
        let fits = finished.all(|row| {
            let mut plain = 0;
            let mut added = 0;
            for (column, (width, runs)) in row.iter().enumerate() {
                plain += separator(column, runs.is_empty()).chars().count() + width;
                let (before, after) = padding(column, *width, runs.is_empty());
                added += before + after;
            }
            plain + added <= WIDTH || (plain > WIDTH && added <= WIDTH)
        });
        let mut rule = ['─'; WIDTH];
        let mut header = 0;
        for (index, (width, runs)) in self.cells.drain(..).enumerate() {
            let column = index % count;
            let gap = separator(column, runs.is_empty());
            let (before, after) = if fits {
                padding(column, width, runs.is_empty())
            } else {
                (0, 0)
            };
            if index < count {
                if column > 0 {
                    if let Some(joint) = rule.get_mut(header + 1) {
                        *joint = '┼';
                    }
                    header += gap.chars().count();
                }
                header += before + width + after;
            }
            if index > 0 {
                append(out, Run::new(if column == 0 { "\n" } else { gap }, 0));
            }
            if before > 0 {
                append(out, Run::new(" ".repeat(before), 0));
            }
            for run in runs {
                append(out, run);
            }
            if after > 0 {
                append(out, Run::new(" ".repeat(after), 0));
            }
            if index + 1 == count {
                let mut line = String::from("\n");
                line.extend(&rule[..header.min(WIDTH)]);
                append(out, Run::new(line, 0));
            }
        }
    }
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    open: Option<Block>,
    style: [u16; 3],
    links: Vec<String>,
    quotes: u8,
    // The next number of each open list, or none for bullets.
    lists: Vec<Option<u64>>,
    marker: Option<String>,
    code: bool,
}
impl Builder {
    fn style(&self) -> u8 {
        (if self.style[0] > 0 { BOLD } else { 0 })
            | (if self.style[1] > 0 { ITALIC } else { 0 })
            | (if self.style[2] > 0 { STRIKE } else { 0 })
    }
    fn depth(&self) -> u8 {
        (self.lists.len() as u8).saturating_sub(1).min(DEPTH)
    }
    fn block(&mut self) -> &mut Block {
        let (quoted, depth) = (self.quotes > 0, self.depth());
        let item = !self.lists.is_empty();
        let marker = self.marker.take();
        self.open.get_or_insert_with(|| {
            let mut block = Block::new(if item { Kind::Item } else { Kind::Paragraph }, Vec::new());
            block.level = if item { depth } else { 0 };
            block.quoted = quoted;
            block.label = marker.unwrap_or_default();
            block
        })
    }
    fn start(&mut self, kind: Kind, level: u8) {
        self.close();
        let mut block = Block::new(kind, Vec::new());
        block.level = level;
        block.quoted = self.quotes > 0;
        self.open = Some(block);
    }
    fn push(&mut self, text: &str, style: u8) {
        let text = clean(text);
        if text.is_empty() {
            return;
        }
        let href = self.links.last().filter(|h| !h.is_empty()).cloned();
        append(&mut self.block().runs, Run { text, style, href });
    }
    fn close(&mut self) {
        if let Some(mut block) = self.open.take() {
            if block.kind == Kind::Code {
                let text = block.text();
                block.runs = vec![Run::new(text.trim_end_matches('\n'), 0)];
            }
            if !block.runs.is_empty() || block.kind == Kind::Code {
                self.blocks.push(block);
            }
        }
    }
}

pub fn parse(source: &str) -> Vec<Block> {
    parse_reply(source, false, None)
}

pub(crate) fn parse_reply(source: &str, writing: bool, marker: Option<(char, char)>) -> Vec<Block> {
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let mut b = Builder::default();
    let mut table = Table::default();
    for (event, span) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {}
                Tag::Heading { level, .. } => b.start(Kind::Heading, level as u8),
                Tag::BlockQuote(_) => {
                    b.close();
                    b.quotes = b.quotes.saturating_add(1);
                }
                Tag::CodeBlock(kind) => {
                    b.start(Kind::Code, 0);
                    b.code = true;
                    if let CodeBlockKind::Fenced(info) = kind {
                        let language = info.split_whitespace().next().unwrap_or_default();
                        b.block().label = clean(language).chars().take(24).collect();
                    }
                }
                Tag::List(first) => {
                    b.close();
                    b.lists.push(first);
                }
                Tag::Item => {
                    b.close();
                    b.marker = Some(match b.lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            format!("{}.", *n - 1)
                        }
                        _ => "•".into(),
                    });
                }
                Tag::Emphasis => b.style[1] += 1,
                Tag::Strong => b.style[0] += 1,
                Tag::Strikethrough => b.style[2] += 1,
                Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                    let dest = clean(&dest_url);
                    // Only the app itself may offer its own actions.
                    let action = dest
                        .trim_start()
                        .get(..5)
                        .is_some_and(|s| s.eq_ignore_ascii_case("axio:"));
                    b.links.push(if action { String::new() } else { dest })
                }
                Tag::Table(alignments) => {
                    b.start(Kind::Table, 0);
                    table.columns = alignments.into_iter().map(|a| (a, 1)).collect();
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item => b.close(),
                TagEnd::CodeBlock => {
                    b.close();
                    b.code = false;
                }
                TagEnd::BlockQuote(_) => {
                    b.close();
                    b.quotes = b.quotes.saturating_sub(1);
                }
                TagEnd::List(_) => {
                    b.close();
                    b.lists.pop();
                }
                TagEnd::Emphasis => b.style[1] = b.style[1].saturating_sub(1),
                TagEnd::Strong => b.style[0] = b.style[0].saturating_sub(1),
                TagEnd::Strikethrough => b.style[2] = b.style[2].saturating_sub(1),
                TagEnd::Link | TagEnd::Image => {
                    b.links.pop();
                }
                TagEnd::TableCell => table.cell(std::mem::take(&mut b.block().runs), marker),
                TagEnd::Table => {
                    let writing_row =
                        writing && span.end == source.len() && !source.ends_with(['\n', '\r']);
                    table.layout(&mut b.block().runs, writing_row);
                    b.close();
                }
                _ => {}
            },
            Event::Text(text) if b.code => b.push(&text, 0),
            Event::Text(text) => b.push(&text, b.style()),
            Event::Code(text) => b.push(&text, b.style() | CODE),
            // Markup in a reply is shown as the text it is.
            Event::Html(text) | Event::InlineHtml(text) => b.push(&text, b.style()),
            Event::SoftBreak => b.push(" ", b.style()),
            Event::HardBreak => b.push("\n", b.style()),
            Event::Rule => {
                b.close();
                b.blocks.push(Block::new(Kind::Rule, Vec::new()));
            }
            Event::TaskListMarker(done) => b.push(if done { "☑ " } else { "☐ " }, 0),
            Event::FootnoteReference(name) => b.push(&format!("[{name}]"), b.style()),
            _ => {}
        }
    }
    b.close();
    b.blocks
}

/// Where a link in a reply may lead.
#[derive(Debug, PartialEq)]
pub enum Target {
    /// A file inside the project, as a path relative to its root.
    File(String),
    /// A web page, opened only after the user confirms the address.
    Web(String),
    Refused,
}

/// Resolve locations only after target() has identified the local file.
/// A real file name ending in :digits wins over a line suffix.
pub fn link_position(href: &str, file: &str) -> Option<(usize, usize)> {
    let href = href.trim();
    let number = |s: &str| s.parse::<usize>().ok().filter(|n| *n != 0);
    if let Some((_, lines)) = href.split_once("#L") {
        return Some((number(lines.split('-').next()?)?, 1));
    }
    let path = href.split(['#', '?']).next()?;
    if Path::new(path).ends_with(file) {
        return None;
    }
    let (_, line, column) = crate::project::position_suffix(path)?;
    Some((line, column))
}

pub fn target(root: &Path, href: &str) -> Target {
    let href = href.trim();
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        let host = &href[href.find("//").unwrap() + 2..];
        return if host.is_empty() || href.chars().any(char::is_whitespace) {
            Target::Refused
        } else {
            Target::Web(href.into())
        };
    }
    let path = href.split(['#', '?']).next().unwrap_or_default();
    // A line suffix such as `tide.rs:12` or `tide.rs:12:3` names the file
    // before it.
    let mut bare = path;
    for _ in 0..2 {
        if let Some((head, line)) = bare.rsplit_once(':')
            && !line.is_empty()
            && line.bytes().all(|b| b.is_ascii_digit())
        {
            bare = head;
        }
    }
    // Anything else with a scheme could start another program.
    let scheme = bare.split('/').next().unwrap_or_default();
    if bare.is_empty() || scheme.contains(':') && !scheme.starts_with('.') {
        return Target::Refused;
    }
    let Ok(root) = root.canonicalize() else {
        return Target::Refused;
    };
    for candidate in [path, bare] {
        let joined: PathBuf = root.join(candidate);
        if let Ok(file) = joined.canonicalize()
            && file.is_file()
            && let Ok(relative) = file.strip_prefix(&root)
        {
            return Target::File(crate::project::relative_name(relative));
        }
    }
    Target::Refused
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(source: &str) -> Vec<(Kind, u8, String)> {
        parse(source)
            .iter()
            .map(|b| (b.kind, b.level, b.text()))
            .collect()
    }

    #[test]
    fn compiler_links_keep_the_column_but_never_split_a_literal_filename() {
        assert_eq!(
            link_position("./src/tide.rs:12:4", "src/tide.rs"),
            Some((12, 4))
        );
        assert_eq!(
            link_position("src/tide.rs#L12-L16", "src/tide.rs"),
            Some((12, 1))
        );
        assert_eq!(link_position("src/note:2:4", "src/note:2:4"), None);
        assert_eq!(link_position("src/tide.rs:0:4", "src/tide.rs"), None);
    }

    #[test]
    fn line_references_respect_real_colons_and_fragments() {
        for (href, path, line) in [
            ("src/tide.rs#L7", "src/tide.rs", Some(7)),
            ("./src/tide.rs:12:2", "src/tide.rs", Some(12)),
            ("src/雪.rs:5", "src/雪.rs", Some(5)),
            ("notes:4", "notes:4", None),
            ("notes:0", "notes", None),
            ("notes#other", "notes", None),
            ("notes#L3-L5", "notes", Some(3)),
        ] {
            assert_eq!(link_position(href, path).map(|(line, _)| line), line);
        }
    }

    #[test]
    fn common_markdown_becomes_styled_blocks() {
        let blocks = parse(
            "# Title\n\nSome **bold**, *soft* and `code` with a [link](https://example.com).\n\n- one\n- two\n  1. inner\n\n> quoted\n\n---\n",
        );
        let kinds: Vec<_> = blocks.iter().map(|b| (b.kind, b.level)).collect();
        assert_eq!(
            kinds,
            [
                (Kind::Heading, 1),
                (Kind::Paragraph, 0),
                (Kind::Item, 0),
                (Kind::Item, 0),
                (Kind::Item, 1),
                (Kind::Paragraph, 0),
                (Kind::Rule, 0),
            ]
        );
        let styled: Vec<_> = blocks[1]
            .runs
            .iter()
            .filter(|r| r.style != 0 || r.href.is_some())
            .map(|r| (r.text.as_str(), r.style, r.href.as_deref()))
            .collect();
        assert_eq!(
            styled,
            [
                ("bold", BOLD, None),
                ("soft", ITALIC, None),
                ("code", CODE, None),
                ("link", 0, Some("https://example.com")),
            ]
        );
        assert_eq!(blocks[2].label, "•");
        assert_eq!(blocks[4].label, "1.");
        assert!(blocks[5].quoted && !blocks[4].quoted);
    }

    #[test]
    fn code_keeps_its_text_exactly_and_names_its_language() {
        let blocks = parse("```rust\nfn main() {\n    let *x* = 1;\n}\n```\n");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].kind, Kind::Code);
        assert_eq!(blocks[0].label, "rust");
        assert_eq!(blocks[0].text(), "fn main() {\n    let *x* = 1;\n}");
        assert_eq!(blocks[0].runs.len(), 1);
    }

    #[test]
    fn tables_align_the_text_that_gets_copied() {
        for (source, expected) in [
            (
                "| Port | Pier | Seats |\n| :-- | :--: | --: |\n| Bay | A | 2 |\n| Point | AB | 125 |",
                "Port  │ Pier │ Seats\n──────┼──────┼──────\nBay   │  A   │     2\nPoint │  AB  │   125",
            ),
            (
                "| A | B |\n| - | - |\n| 雪 | x |\n| 👩‍💻 | y |\n| e\u{301} | z |",
                "A  │ B\n───┼──\n雪 │ x\n👩‍💻 │ y\ne\u{301}  │ z",
            ),
            (
                "| A | B |\n| - | - |\n| [👩](a.rs)\u{200d}💻 | y |\n| x | z |",
                "A  │ B\n───┼──\n👩‍💻 │ y\nx  │ z",
            ),
            (
                "A | B\n- | -\na&#9;b | c\nd&#10;e | f",
                "A   │ B\n────┼──\na b │ c\nd e │ f",
            ),
            (
                "| A | | C |\n| - | - | - |\n| x |\n| | | z | extra |",
                "A │   │ C\n──┼───┼──\nx │   │\n  │   │ z",
            ),
        ] {
            assert_eq!(
                shape(source),
                [(Kind::Table, 0, expected.into())],
                "{source}"
            );
        }
    }

    #[test]
    fn table_padding_never_belongs_to_a_style_or_link() {
        let table = &parse(
            "| File | Status |\n| --: | --- |\n| [**a**](a.rs) | `ok` |\n| [b](axio:copy/0) | **done** |",
        )[0];
        assert_eq!(
            table
                .runs
                .iter()
                .filter(|r| r.style != 0 || r.href.is_some())
                .map(|r| (r.text.as_str(), r.style, r.href.as_deref()))
                .collect::<Vec<_>>(),
            [
                ("a", BOLD, Some("a.rs")),
                ("ok", CODE, None),
                ("done", BOLD, None)
            ]
        );
        assert!(table.text().ends_with("   a │ ok\n   b │ done"));
    }

    #[test]
    fn a_wider_row_only_grows_the_table_by_one_line() {
        let start = "Before\n\nName | No\n--- | ---\na | 1";
        let first = parse(start);
        let next = parse(&format!("{start}\nlonger | 2"));
        assert_eq!(&first[..1], &next[..1]);
        assert_eq!(first[1].text().lines().count(), 3);
        assert_eq!(next[1].text().lines().count(), 4);
        assert!(next[1].text().ends_with("a      │ 1\nlonger │ 2"));
    }

    #[test]
    fn a_long_cell_never_multiplies_its_size_by_the_number_of_rows() {
        let long = "x".repeat(100_000);
        let source = format!("a | b\n- | -\n{long} | 1\n{}", "y | 2\n".repeat(1000));
        let text = parse(&source)[0].text();
        assert!(text.contains(&long));
        assert_eq!(text.lines().count(), 1003);
        assert!(text.len() < 220_000);
    }

    #[test]
    fn a_row_still_being_written_does_not_switch_alignment_off_and_on() {
        let mut source =
            String::from("| Option | Description |\n|---|---|\n| --verbose-output | short |\n");
        let start = source.len();
        for (option, size) in [("-q", 80), ("-j", 82), ("-x", 85)] {
            source.push_str(&format!("| {option} | {} |\n", "d".repeat(size)));
        }
        let header = |text: &str| {
            parse_reply(text, true, None)[0]
                .text()
                .lines()
                .next()
                .unwrap()
                .to_owned()
        };
        let aligned = header(&source[..start]);
        assert_ne!(aligned, "Option │ Description");
        let mut changes = 0;
        let mut previous = true;
        for end in start..=source.len() {
            let now = header(&source[..end]) == aligned;
            changes += usize::from(previous != now);
            previous = now;
        }
        assert!(changes <= 1, "alignment changed {changes} times");
        let short = format!("{}| -q | {} |", &source[..start], "d".repeat(75));
        assert_eq!(header(&short), aligned);
        assert_eq!(header(&format!("{short}\n")), "Option │ Description");
        assert_eq!(
            parse(&short)[0].text().lines().next(),
            Some("Option │ Description")
        );
    }

    #[test]
    fn an_unfinished_link_cannot_move_the_rows_above_it() {
        let start = "| Filename | Note |\n|---|---|\n| logs | short |\n";
        let row = format!("| [docs](https://example.org/{}) | long |", "a".repeat(90));
        let finished = parse(start)[0].text();
        for end in 0..=row.len() {
            let source = format!("{start}{}", &row[..end]);
            let text = parse_reply(&source, true, None)[0].text();
            assert!(text.starts_with(&finished), "{source}\n{text}");
        }
        let source = format!("{start}{row}");
        let complete = parse(&source)[0].text();
        assert_eq!(complete, format!("{finished}\ndocs     │ long"));
        assert_eq!(
            parse_reply(&format!("{source}\n"), true, None)[0].text(),
            complete
        );
    }

    #[test]
    fn padding_never_pushes_a_short_row_past_eighty_columns() {
        let command = "c".repeat(84);
        let middle = "m".repeat(52);
        for (source, header, short) in [
            (
                format!("Command | OK\n---|---\n{command} | yes\nls | yes"),
                "Command │ OK",
                "ls │ yes",
            ),
            (
                format!("Name | Action | Status\n---|---|---\nA | {middle} | done\nBreakwater Bay | go | wait for the tide"),
                "Name │ Action │ Status",
                "Breakwater Bay │ go │ wait for the tide",
            ),
            (
                "Destination | From | Via | Departure | Arrival\n---|---|---|---|---\nBreakwater Bay | South Lighthouse | East | 08:00 | 08:30\nBay | Pier | North Harbour Station | Before the first crossing | 11:45".into(),
                "Destination │ From │ Via │ Departure │ Arrival",
                "Breakwater Bay │ South Lighthouse │ East │ 08:00 │ 08:30",
            ),
        ] {
            let text = parse(&source)[0].text();
            let mut lines = text.lines();
            assert_eq!(lines.next(), Some(header));
            assert_eq!(axio_term::width(lines.next().unwrap()), axio_term::width(header));
            assert!(lines.any(|line| line == short), "{text}");
        }
    }

    #[test]
    fn long_descriptions_at_the_end_still_leave_room_to_align_the_first_column() {
        let long = "d".repeat(100);
        let text = parse(&format!(
            "Name | Description\n---|---\nA | {long}\nPoint | short"
        ))[0]
            .text();
        assert!(text.ends_with(&format!("A     │ {long}\nPoint │ short")));
        let text = parse(&format!("{long} | Size\n---|---\n{long} | 1"))[0].text();
        assert_eq!(axio_term::width(text.lines().nth(1).unwrap()), 80);
        for (size, added) in [(76, 75), (77, 0)] {
            let text = parse(&format!("a | b\n---|---\n{} | c", "x".repeat(size)))[0].text();
            assert!(text.starts_with(&format!("a{} │ b\n", " ".repeat(added))));
        }
        for (size, added) in [(100, 80), (101, 0)] {
            let short = "s".repeat(20);
            let text = parse(&format!(
                "{} | b\n---|---\n{short} | {long}",
                "x".repeat(size)
            ))[0]
                .text();
            assert!(text.ends_with(&format!("{short}{} │ {long}", " ".repeat(added))));
        }
    }

    #[test]
    fn a_sparse_table_does_not_pad_every_missing_cell() {
        let started = std::time::Instant::now();
        for (columns, rows) in [(1000, 250), (512, 512)] {
            let header = format!("{} |", "a".repeat(96)).repeat(columns);
            let source = format!(
                "|{header}\n|{}\n{}",
                "---|".repeat(columns),
                "x |\n".repeat(rows)
            );
            let text = parse(&source)[0].text();
            assert!(text.len() < 2_000_000, "{} bytes", text.len());
            assert_eq!(text.lines().count(), rows + 2);
            assert_eq!(text.matches('x').count(), rows);
            assert_eq!(axio_term::width(text.lines().nth(1).unwrap()), 80);
            assert!(
                text.lines()
                    .skip(2)
                    .all(|row| row.matches('│').count() == columns - 1 && row.ends_with('│'))
            );
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }

    #[test]
    fn a_fence_still_being_written_is_already_code() {
        assert_eq!(
            shape("Before\n\n```sh\ncargo test\n"),
            [
                (Kind::Paragraph, 0, "Before".into()),
                (Kind::Code, 0, "cargo test".into()),
            ]
        );
        // Every prefix of a reply must render, since replies arrive in pieces.
        let reply = "## Plan\n\n1. **Read** `a.rs`\n2. Run\n\n```sh\nmake *all*\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n[x](y) ~~z~~";
        for end in 0..=reply.len() {
            if reply.is_char_boundary(end) {
                parse(&reply[..end]);
            }
        }
    }

    #[test]
    fn markup_and_control_characters_are_shown_or_dropped_never_obeyed() {
        let blocks =
            parse("<script>alert(1)</script>\n\nsafe <b>text</b> \u{202e}dlrow\u{0007}\u{1b}[31m");
        let text: String = blocks.iter().map(Block::text).collect();
        assert!(text.contains("<script>alert(1)</script>"));
        assert!(text.contains("<b>text</b>"));
        assert!(!text.contains('\u{202e}') && !text.contains('\u{7}') && !text.contains('\u{1b}'));
        assert!(text.contains("dlrow"));
    }

    #[test]
    fn hostile_nesting_and_repetition_stay_bounded() {
        let started = std::time::Instant::now();
        let quotes = format!("{}deep", "> ".repeat(400));
        assert!(parse(&quotes).iter().all(|b| b.level <= DEPTH));
        let mut lists = String::new();
        for depth in 0..60 {
            lists.push_str(&format!("{}- item\n", "  ".repeat(depth)));
        }
        let items = parse(&lists);
        assert!(!items.is_empty() && items.iter().all(|b| b.level <= DEPTH));
        for noise in ["*", "[", "`", "![", "<", "_a", "|"] {
            parse(&noise.repeat(40_000));
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }

    #[test]
    fn a_reply_cannot_link_to_an_action_of_the_app() {
        let blocks = parse("[Copy](axio:copy/0) <axio:reuse/0> [x](AXIO:copy/0) [y]( axio:copy/0)");
        let runs: Vec<_> = blocks.iter().flat_map(|b| &b.runs).collect();
        assert!(runs.iter().any(|r| r.text.contains("Copy")));
        assert!(runs.iter().all(|r| r.href.is_none()), "{runs:?}");
    }

    #[test]
    fn each_block_is_one_line_of_json() {
        let mut block = Block::new(Kind::Code, vec![Run::new("a\n\"b\"\u{2028}", 0)]);
        block.href = Some("axio:code/0/0".into());
        let line = block.line();
        assert!(!line.contains('\n'));
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["k"], "code");
        assert_eq!(value["r"][0][0], "a\n\"b\"\u{2028}");
        assert_eq!(value["a"], "axio:code/0/0");
    }

    #[test]
    fn links_lead_only_to_project_files_or_confirmed_web_pages() {
        let scratch = std::env::temp_dir().join(format!("axio-links-{}", std::process::id()));
        let root = scratch.join("project");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/tide.rs"), "").unwrap();
        std::fs::write(root.join("top.rs"), "").unwrap();
        std::fs::write(scratch.join("secret.txt"), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(scratch.join("secret.txt"), root.join("escape")).unwrap();
        let file = |s: &str| Target::File(s.into());
        let results = [
            (target(&root, "src/tide.rs"), file("src/tide.rs")),
            (target(&root, "./src/tide.rs:12"), file("src/tide.rs")),
            (target(&root, "src/tide.rs#L3"), file("src/tide.rs")),
            (target(&root, "top.rs:7"), file("top.rs")),
            (target(&root, "top.rs:7:3"), file("top.rs")),
            (target(&root, "src"), Target::Refused),
            (target(&root, "missing.rs"), Target::Refused),
            (target(&root, "../secret.txt"), Target::Refused),
            (target(&root, "escape"), Target::Refused),
            (
                target(&root, scratch.join("secret.txt").to_str().unwrap()),
                Target::Refused,
            ),
            (
                target(&root, "https://example.com/a?b#c"),
                Target::Web("https://example.com/a?b#c".into()),
            ),
            (target(&root, "https://"), Target::Refused),
            (target(&root, "javascript:alert(1)"), Target::Refused),
            (target(&root, "file:///etc/passwd"), Target::Refused),
            (target(&root, "axio:copy/0"), Target::Refused),
            (target(&root, "x-apple.systempreferences:"), Target::Refused),
            (target(&root, ""), Target::Refused),
        ];
        std::fs::remove_dir_all(&scratch).unwrap();
        for (found, expected) in results {
            assert_eq!(found, expected);
        }
    }
}
