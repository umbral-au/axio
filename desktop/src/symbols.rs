//! Bounded lexical outline of the current editor text. An unfinished string
//! or comment can hide later declarations until it is closed.

use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: &'static str,
    // Counted from one, with the same line breaks as the editor.
    pub line: usize,
    // The name's bytes in the original text.
    pub range: Range<usize>,
}

const MAX_SYMBOLS: usize = 2048;
// The editor's own file limit. A longer draft is indexed up to its last whole line.
const MAX_BYTES: usize = 1024 * 1024;

pub fn supported(path: &str) -> bool {
    language(path).is_some()
}

fn language(path: &str) -> Option<Language> {
    let extension = std::path::Path::new(path).extension()?.to_str()?;
    match extension.to_ascii_lowercase().as_str() {
        "rs" => Some(Language::Rust),
        "py" | "pyi" => Some(Language::Python),
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => Some(Language::Script),
        "md" | "markdown" => Some(Language::Markdown),
        _ => None,
    }
}

/// Symbols in source order, and whether a limit left some out. `None` means
/// the file type has no outline.
pub fn index(path: &str, text: &str) -> Option<(Vec<Symbol>, bool)> {
    let language = language(path)?;
    let cut = text.len() > MAX_BYTES;
    let text = if cut {
        let head = &text[..text.floor_char_boundary(MAX_BYTES)];
        &head[..head.rfind(['\n', '\r']).map_or(0, |i| i + 1)]
    } else {
        text
    };
    let mut found = Found::default();
    match language {
        Language::Markdown => markdown(text, &mut found),
        _ => code(text, language, &mut found),
    }
    // An arrow function is known only after its parameters, so it can arrive late.
    found.names.sort_by_key(|(_, range)| range.start);
    let (mut at, mut line) = (0, 1);
    let symbols = found
        .names
        .into_iter()
        .map(|(kind, range)| {
            let breaks = text[at..range.start].char_indices().filter(|&(i, c)| {
                matches!(c, '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
                    || (c == '\r' && !text[at + i + 1..].starts_with('\n'))
            });
            line += breaks.count();
            at = range.start;
            Symbol {
                name: text[range.clone()].into(),
                kind,
                line,
                range,
            }
        })
        .collect();
    Some((symbols, cut || found.full))
}

#[derive(Default)]
struct Found {
    names: Vec<(&'static str, Range<usize>)>,
    full: bool,
}

impl Found {
    fn push(&mut self, kind: &'static str, range: Range<usize>) {
        if self.names.len() < MAX_SYMBOLS {
            self.names.push((kind, range));
        } else {
            self.full = true;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Language {
    Markdown,
    Rust,
    Python,
    Script,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Word,
    // A string, character, number, lifetime, regex or piece of a template.
    Literal,
    Mark,
}

#[derive(Clone, Copy)]
struct Token<'a> {
    kind: Kind,
    text: &'a str,
    start: usize,
    // The first token on its line.
    fresh: bool,
}

impl Token<'_> {
    fn range(&self) -> Range<usize> {
        self.start..self.start + self.text.len()
    }
}

// How far `const name = …` has come towards being an arrow function.
#[derive(Clone, Copy)]
enum Stage {
    Name,
    Value,
    Generics,
    Parameters,
    Head,
    Returns,
}

fn code(text: &str, language: Language, found: &mut Found) {
    let mut lexer = Lexer {
        text,
        language,
        at: 0,
        last: None,
        braces: 0,
        templates: vec![],
        no_regex: 0,
    };
    let mut past: [Option<Token>; 3] = [None; 3];
    let mut depth = 0_usize;
    let mut arrow: Option<(Stage, usize, Token)> = None;
    while !found.full
        && let Some(token) = lexer.token()
    {
        let [before, keyword, name] = past;
        let said = |token: Option<Token<'_>>, word| token.is_some_and(|t| t.text == word);
        // A name belongs on its keyword's line, so a half-typed `fn` does not
        // claim the next line's first word.
        let names = token.kind == Kind::Word && !token.fresh;
        if language != Language::Script {
            if names
                && let Some(last) = name
                && let Some(kind) = item(language, last.text)
            {
                found.push(kind, token.range());
            } else if language == Language::Rust {
                if names && said(keyword, "macro_rules") && said(name, "!") {
                    found.push("Macro", token.range());
                } else if token.text == ":"
                    && let Some(name) = name.filter(|n| n.kind == Kind::Word && n.text != "_")
                {
                    if said(keyword, "static") || (said(before, "static") && said(keyword, "mut")) {
                        found.push("Static", name.range());
                    } else if said(keyword, "const")
                        && !before.is_some_and(|t| matches!(t.text, "<" | "," | "*"))
                    {
                        found.push("Constant", name.range());
                    }
                }
            }
            past = [keyword, name, Some(token)];
            continue;
        }
        if token.text == "*" && said(name, "function") {
            continue;
        }
        if let (Some(keyword), Some(name)) = (keyword, name)
            && name.kind == Kind::Word
            && !name.fresh
            && let Some(kind) = declaration(keyword.text, token.text)
            && (keyword.fresh || before.is_none_or(leads))
        {
            found.push(kind, name.range());
        }
        // A bracket belongs to the level outside it.
        let mut level = depth;
        if matches!(token.text, "(" | "[" | "{") {
            depth += 1;
        } else if matches!(token.text, ")" | "]" | "}") {
            depth = depth.saturating_sub(1);
            level = depth;
        }
        if let Some((stage, base, name)) = arrow
            && level <= base
        {
            let next = match (stage, token.text) {
                _ if level < base => None,
                (Stage::Head | Stage::Returns, "=>") => {
                    found.push("Function", name.range());
                    None
                }
                (Stage::Name, "=") | (Stage::Value, "async") => Some(Stage::Value),
                (Stage::Value, "<") => Some(Stage::Generics),
                (Stage::Value | Stage::Generics, "(") => Some(Stage::Parameters),
                (Stage::Value, _) if token.kind == Kind::Word => Some(Stage::Head),
                (Stage::Parameters, ")") => Some(Stage::Head),
                (Stage::Head, ":") => Some(Stage::Returns),
                (_, ";") | (Stage::Returns, "=") | (Stage::Name, "export" | "const") => None,
                (Stage::Name | Stage::Generics | Stage::Returns, _) => Some(stage),
                _ => None,
            };
            arrow = next.map(|stage| (stage, base, name));
        }
        if names
            && said(name, "const")
            && token.text != "enum"
            && (said(keyword, "export") || (lexer.braces == 0 && lexer.templates.is_empty()))
        {
            arrow = Some((Stage::Name, level, token));
        }
        past = [keyword, name, Some(token)];
    }
}

fn item(language: Language, keyword: &str) -> Option<&'static str> {
    Some(match (language, keyword) {
        (Language::Rust, "fn") | (Language::Python, "def") => "Function",
        (Language::Rust, "struct") => "Struct",
        (Language::Rust, "enum") => "Enum",
        (Language::Rust, "trait") => "Trait",
        (Language::Rust, "mod") => "Module",
        (Language::Rust, "type") => "Type",
        (Language::Python, "class") => "Class",
        _ => return None,
    })
}

// `type` and `interface` are also ordinary names, and JSX text can hold any
// word, so what follows the name has to fit too.
fn declaration(keyword: &str, next: &str) -> Option<&'static str> {
    Some(match (keyword, next) {
        ("function", "(" | "<") => "Function",
        ("class", "{" | "<" | "extends" | "implements") => "Class",
        ("interface", "{" | "<" | "extends") => "Interface",
        ("type", "=" | "<") => "Type",
        ("enum", "{") => "Enum",
        _ => return None,
    })
}

// Words that can come just before a declaration.
const LEADS: [&str; 16] = [
    "const", "abstract", "async", "await", "case", "declare", "default", "do", "else", "export",
    "new", "return", "throw", "typeof", "void", "yield",
];
// Words that can come just before a value, where a slash starts a regex.
const VALUES: [&str; 12] = [
    "await", "case", "delete", "do", "else", "in", "of", "return", "throw", "typeof", "void",
    "yield",
];

// Prose in JSX follows a tag or another word, where no declaration can start.
fn leads(token: Token) -> bool {
    match token.kind {
        Kind::Word => LEADS.contains(&token.text),
        Kind::Literal => false,
        Kind::Mark => !matches!(token.text, "<" | ">" | "/" | "."),
    }
}

struct Lexer<'a> {
    text: &'a str,
    language: Language,
    at: usize,
    last: Option<Token<'a>>,
    braces: usize,
    // The brace count around each open `${`, whose `}` resumes its template.
    templates: Vec<usize>,
    // No regex ends before here, so one long line is searched only once.
    no_regex: usize,
}

impl<'a> Lexer<'a> {
    fn token(&mut self) -> Option<Token<'a>> {
        let fresh = self.space();
        let (text, start) = (self.text, self.at);
        let c = text[start..].chars().next()?;
        self.at += c.len_utf8();
        let rust = self.language == Language::Rust;
        let script = self.language == Language::Script;
        let mut kind = Kind::Literal;
        match c {
            '\'' if rust => self.character(),
            '"' | '\'' => {
                let quote = &text[start..self.at];
                let triple = if c == '"' { "\"\"\"" } else { "'''" };
                if self.language == Language::Python && text[start..].starts_with(triple) {
                    self.at = start + triple.len();
                    self.quoted(triple, true);
                } else {
                    self.quoted(quote, rust);
                }
            }
            '`' if script => self.template(),
            '}' if script && self.templates.last() == Some(&self.braces) => {
                self.templates.pop();
                self.template();
            }
            '/' if script && self.regex() => {}
            c if self.in_word(c) => {
                self.word();
                let raw = rust && matches!(&text[start..self.at], "r" | "br" | "cr");
                if !c.is_ascii_digit() && !(raw && self.raw()) {
                    kind = Kind::Word;
                }
            }
            _ => {
                kind = Kind::Mark;
                match c {
                    '{' => self.braces += 1,
                    '}' => self.braces = self.braces.saturating_sub(1),
                    '=' if text[self.at..].starts_with('>') => self.at += 1,
                    '+' | '-' if text[self.at..].starts_with(c) => self.at += 1,
                    _ => {}
                }
            }
        }
        self.last = Some(Token {
            kind,
            text: &text[start..self.at],
            start,
            fresh,
        });
        self.last
    }

    // Skips space and comments, and says whether the next token starts a line.
    fn space(&mut self) -> bool {
        let start = self.at;
        let python = self.language == Language::Python;
        loop {
            let rest = &self.text[self.at..];
            match rest.chars().next() {
                Some(c) if c.is_whitespace() || c == '\u{feff}' => self.at += c.len_utf8(),
                Some('#') if python => self.line(),
                Some('/') if !python && rest.starts_with("//") => self.line(),
                Some('/') if !python && rest.starts_with("/*") => self.comment(),
                _ => break,
            }
        }
        start == 0 || self.text[start..self.at].contains(['\n', '\r'])
    }

    fn line(&mut self) {
        let rest = &self.text[self.at..];
        self.at += rest.find(['\n', '\r']).unwrap_or(rest.len());
    }

    fn comment(&mut self) {
        let bytes = self.text.as_bytes();
        let mut open = 0;
        while self.at < bytes.len() {
            let rest = &bytes[self.at..];
            if rest.starts_with(b"/*") && (open == 0 || self.language == Language::Rust) {
                open += 1;
                self.at += 2;
            } else if rest.starts_with(b"*/") {
                open -= 1;
                self.at += 2;
                if open == 0 {
                    return;
                }
            } else {
                self.at += 1;
            }
        }
    }

    fn in_word(&self, c: char) -> bool {
        c.is_ascii_alphanumeric()
            || c == '_'
            || (c == '$' && self.language == Language::Script)
            || (!c.is_ascii() && !c.is_whitespace() && c != '\u{feff}')
    }

    fn word(&mut self) {
        let rest = &self.text[self.at..];
        self.at += rest.find(|c| !self.in_word(c)).unwrap_or(rest.len());
    }

    // A string that may not span lines ends at the break, so an unfinished
    // one hides only its own line.
    fn quoted(&mut self, close: &str, lines: bool) {
        let bytes = self.text.as_bytes();
        while let Some(&b) = bytes.get(self.at) {
            if bytes[self.at..].starts_with(close.as_bytes()) {
                self.at += close.len();
                return;
            }
            if !lines && matches!(b, b'\n' | b'\r') {
                return;
            }
            self.at += match b {
                b'\\' if bytes[self.at + 1..].starts_with(b"\r\n") => 3,
                b'\\' => 2,
                _ => 1,
            };
        }
        self.at = bytes.len();
    }

    // Rust's character literal, or a lifetime when no quote closes it.
    fn character(&mut self) {
        let mut chars = self.text[self.at..].chars();
        match (chars.next(), chars.next()) {
            (Some('\\'), _) => self.quoted("'", false),
            (Some(c), Some('\'')) => self.at += c.len_utf8() + 1,
            _ => self.word(),
        }
    }

    // After `r`, `br` or `cr`: reads a raw string, or the rest of a raw name.
    fn raw(&mut self) -> bool {
        let rest = &self.text[self.at..];
        let hashes = run(rest, '#');
        if !rest[hashes..].starts_with('"') {
            if hashes == 1 && rest[1..].starts_with(|c| self.in_word(c)) {
                self.at += 1;
                self.word();
            }
            return false;
        }
        self.at += hashes + 1;
        while let Some(i) = self.text[self.at..].find('"') {
            self.at += i + 1;
            let tail = self.text[self.at..].bytes().take(hashes);
            if tail.take_while(|b| *b == b'#').count() == hashes {
                self.at += hashes;
                return true;
            }
        }
        self.at = self.text.len();
        true
    }

    fn template(&mut self) {
        let bytes = self.text.as_bytes();
        while let Some(&b) = bytes.get(self.at) {
            self.at += 1;
            match b {
                b'`' => return,
                b'\\' => self.at += 1,
                b'$' if bytes.get(self.at) == Some(&b'{') => {
                    self.at += 1;
                    self.templates.push(self.braces);
                    return;
                }
                _ => {}
            }
        }
        self.at = bytes.len();
    }

    // Reads a regex where a value can start and it ends on this line.
    // Otherwise the slash divides or closes a tag.
    fn regex(&mut self) -> bool {
        let value = self.last.is_none_or(|t| match t.kind {
            Kind::Word => VALUES.contains(&t.text),
            Kind::Literal => false,
            Kind::Mark => !matches!(t.text, ")" | "]" | "}" | "<" | "++" | "--"),
        });
        if !value || self.at <= self.no_regex {
            return false;
        }
        let bytes = self.text.as_bytes();
        let (mut at, mut class) = (self.at, false);
        while let Some(&b) = bytes.get(at) {
            match b {
                b'\n' | b'\r' => break,
                b'\\' => at += 1,
                b'[' => class = true,
                b']' => class = false,
                b'/' if !class => {
                    self.at = at + 1;
                    return true;
                }
                _ => {}
            }
            at += 1;
        }
        self.no_regex = at;
        false
    }
}

fn markdown(text: &str, found: &mut Found) {
    let mut at = if text.starts_with('\u{feff}') { 3 } else { 0 };
    at += front_matter(&text[at..]);
    // The open fence's mark, length and column.
    let mut fence: Option<(char, usize, usize)> = None;
    let mut comment = false;
    // The paragraph line above, which an underline turns into a heading.
    let mut above: Option<Range<usize>> = None;
    for line in text[at..].split_inclusive(['\n', '\r']) {
        let start = at;
        at += line.len();
        if found.full {
            return;
        }
        if line == "\n" && text[..start].ends_with('\r') {
            continue;
        }
        let body = line.trim();
        let lead = &line[..line.len() - line.trim_start().len()];
        let from = start + lead.len();
        let column = lead.len() + if lead.contains('\t') { 4 } else { 0 };
        if let Some((mark, size, open)) = fence {
            let marks = run(body, mark);
            if marks >= size && marks == body.len() && column <= open + 3 {
                fence = None;
            }
            continue;
        }
        if comment {
            comment = !body.contains("-->");
            continue;
        }
        let title = above.take();
        if column > 3 {
            continue;
        }
        let content = unlisted(body);
        if let Some(mark) = content.chars().next().filter(|c| matches!(c, '`' | '~')) {
            let size = run(content, mark);
            if size > 2 && (mark == '~' || !content[size..].contains('`')) {
                fence = Some((mark, size, column + body.len() - content.len()));
                continue;
            }
        }
        if body.starts_with("<!--") {
            comment = !body.contains("-->");
            continue;
        }
        let level = run(body, '#');
        let rest = &body[level..];
        if (1..=6).contains(&level) && (rest.is_empty() || rest.starts_with([' ', '\t'])) {
            let name = rest.trim_start();
            let from = from + body.len() - name.len();
            let open = name.trim_end_matches('#');
            let closed = open.is_empty() || open.ends_with([' ', '\t']);
            let name = if closed { open.trim_end() } else { name };
            if !name.is_empty() {
                found.push("Heading", from..from + name.len());
            }
            continue;
        }
        if !body.is_empty() && [run(body, '='), run(body, '-')].contains(&body.len()) {
            if let Some(title) = title {
                found.push("Heading", title);
            }
        } else if !body.is_empty()
            && content.len() == body.len()
            && !body.starts_with(['>', '|', '<'])
        {
            above = Some(from..from + body.len());
        }
    }
}

// The length of a leading metadata block, whose comments look like headings.
fn front_matter(text: &str) -> usize {
    let mut at = 0;
    for line in text.split_inclusive(['\n', '\r']) {
        let first = at == 0;
        at += line.len();
        match line.trim_end() {
            "---" if first => {}
            _ if first => return 0,
            "---" | "..." => return at,
            _ => {}
        }
    }
    0
}

// A list item can open a fence on its own line.
fn unlisted(body: &str) -> &str {
    let rest = body.trim_start_matches(|c: char| c.is_ascii_digit());
    let bullet = rest.len() == body.len();
    let marker = |c| matches!((bullet, c), (true, '-' | '*' | '+') | (false, '.' | ')'));
    match rest.strip_prefix(marker) {
        Some(content) if content.starts_with([' ', '\t']) => content.trim_start(),
        _ => body,
    }
}

fn run(text: &str, mark: char) -> usize {
    text.len() - text.trim_start_matches(mark).len()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Checks what every result promises, then lists "line kind name".
    fn list(path: &str, text: &str) -> Vec<String> {
        let (symbols, partial) = index(path, text).unwrap();
        assert!(!partial);
        assert!(symbols.is_sorted_by(|a, b| a.range.end <= b.range.start));
        symbols
            .iter()
            .map(|s| {
                assert_eq!(text[s.range.clone()], s.name);
                format!("{} {} {}", s.line, s.kind, s.name)
            })
            .collect()
    }

    #[test]
    fn rust_items_and_methods() {
        let text = r####"//! fn doc() {}
pub(crate) struct Point<'a> { x: &'a str }
impl<'a> Point<'a> {
    pub(in crate::a) const fn new(f: fn(u8) -> u8) -> Self { todo!() }
    pub async unsafe fn r#move(&self) { fn inner() {} }
}
enum Kind { A }
pub trait Draw { type Item; fn draw(&self); }
mod tests;
type Alias = fn(usize);
/* fn a() {} /* fn b() {} */ fn c() {} */
const TEXT: &str = "
fn quoted() {} \" struct Q;
";
const RAW: &[u8] = br##"fn raw() {} "# fn raw2() {}"##;
const MARKS: [char; 5] = ['"', '\'', '\\', '\u{22}', '🪸'];
macro_rules! make { ($n:ident) => { fn $n() {} } }
extern "C" { fn linked(); }
"####;
        assert_eq!(
            list("src/a.rs", text),
            [
                "2 Struct Point",
                "4 Function new",
                "5 Function r#move",
                "5 Function inner",
                "7 Enum Kind",
                "8 Trait Draw",
                "8 Type Item",
                "8 Function draw",
                "9 Module tests",
                "10 Type Alias",
                "12 Constant TEXT",
                "15 Constant RAW",
                "16 Constant MARKS",
                "17 Macro make",
                "18 Function linked",
            ]
        );
    }

    #[test]
    fn python_definitions() {
        let text = r#"# def no(): pass
class Shape(Base):
    """
    def doc(self): pass
    class Doc: ""
    """
    async def area(self): return 'def no(): \' class No:'
    def café(self): return rb'''
def raw(): \'''
class Raw:
'''
broken = "class No:
def after(): pass
print(f"{x!r} def no()")
long = 'a \
def no(): pass'
def \
"#;
        assert_eq!(
            list("a.py", text),
            [
                "2 Class Shape",
                "7 Function area",
                "8 Function café",
                "13 Function after",
            ]
        );
    }

    #[test]
    fn script_declarations() {
        let text = r#"import { type Foo, type Bar } from "x"; // class No {
import type Baz from 'function no() {}'
export default async function load<T>(x) {}
function* walk() {}
export abstract class View extends Base {
  type = 1; class = 2
}
export default class extends Base {}
class Plain
{
}
export interface Props<T> { type: string; function(): void }
export type Id = string | number
declare function over(a: string): void;
const make = function named() {}, $el = class Inner {}
/* function no() {}
class No {} */
const t = `
function no() {} ${ [`class No {}`, { a: 1 }].map(function deep() {}) }
class No {} \` \${ `
const r = /[/"'`]\/ class No {}/g, half = total / 2 / "class No {".length
obj.class.function.type; const n = i++ / 2, slash = '/'; function odd() {}
function last() {}
"#;
        let expected = [
            "3 Function load",
            "4 Function walk",
            "5 Class View",
            "9 Class Plain",
            "12 Interface Props",
            "13 Type Id",
            "14 Function over",
            "15 Function named",
            "15 Class Inner",
            "19 Function deep",
            "22 Function odd",
            "23 Function last",
        ];
        for path in ["a.ts", "a.tsx", "a.js", "a.jsx", "a.mjs", "a.cts"] {
            assert_eq!(list(path, text), expected, "{path}");
        }
    }

    #[test]
    fn script_exported_arrows() {
        let text = r#"export const a = () => 1
export const b = async (x: () => void, y = { z: 1 }): Promise<{ n: number }> => {}
export const c: Handler<(e: Event) => void> = e => {
  const local = () => 1
}
export const d = <T,>(x: T) => x, e2 = 1;
export const no1 = items.map(x => x)
export const no2 = (1 + 2) * 3
export const no3 = ok ? (x) : y => y
export const no4 = call(x)
other = y => y
export const no5: (x: string) => void
export const { no6 } = x => x
export const enum No7 { A = 1 }
const no8 = () => 1
export const f = (g = function inner() {}) => 1
"#;
        assert_eq!(
            list("a.ts", text),
            [
                "1 Function a",
                "2 Function b",
                "3 Function c",
                "6 Function d",
                "14 Enum No7",
                "15 Function no8",
                "16 Function f",
                "16 Function inner",
            ]
        );
    }

    #[test]
    fn module_items_and_types_do_not_create_parameter_or_body_symbols() {
        assert_eq!(
            list(
                "service.rs",
                r#"static mut FLAG: bool = false;
pub static TAGS: &[u8] = &[];
pub const fn load<const N: usize>() {}
type Ptr = *const u8;
const _: () = ();
struct Buf<T, const M: usize>([T; M]);"#
            ),
            [
                "1 Static FLAG",
                "2 Static TAGS",
                "3 Function load",
                "4 Type Ptr",
                "6 Struct Buf"
            ]
        );
        assert_eq!(
            list(
                "app.tsx",
                r#"export enum Color { Green }
const Card = (title: string) => <b>{title}</b>
export default Card;
const load = async () => {
  const inner = () => 1
}
const title = format(x => x)"#
            ),
            ["1 Enum Color", "2 Function Card", "4 Function load"]
        );
    }

    #[test]
    fn jsx_text_is_not_code() {
        let text = r#"export const App = () => (
  <main title="function no() {}">
    <p>Don't call the class foo</p><br />
    <p>class foo</p> <a href="/x">/</a> or function foo (here)
    {items.map(i => <b key={i}>{i}</b>)}
  </main>
)
function After() { return <div>/ 'quote</div> }
class Last {}
"#;
        assert_eq!(
            list("a.tsx", text),
            ["1 Function App", "8 Function After", "9 Class Last"]
        );
    }

    #[test]
    fn markdown_headings() {
        let text = "---\ntitle: No\n# no\n---\n# One `x` ##\n#hashtag\n\n   ###\tThree #3\n\
                    \x20   # code\n```sh\n# no\n~~~\n```\n- ~~~\n  # no\n  ~~~\n<!-- a\n# no\n-->\n\
                    ## \n```inline```\nSetext 🪸\n===\nTwo\n---\n\n---\n- item\n---\n####### no\n\
                    ````\n```\n# no\n";
        assert_eq!(
            list("README.MD", text),
            [
                "5 Heading One `x`",
                "8 Heading Three #3",
                "22 Heading Setext 🪸",
                "24 Heading Two",
            ]
        );
        assert_eq!(list("a.md", "---\n# Open"), ["2 Heading Open"]);
    }

    #[test]
    fn offsets_survive_bom_unicode_and_line_breaks() {
        for (path, first, second) in [
            ("a.rs", "fn 雪() {} // 🪸", "struct É;"),
            ("a.py", "class 雪: # 🪸", "def É(): pass"),
            ("a.js", "class 雪 {} // 🪸", "function É() {}"),
            ("a.md", "# 雪", "# É"),
        ] {
            for end in ["\n", "\r\n", "\r"] {
                let text = format!("\u{feff}{first}{end}{end}{second}{end}");
                let (found, partial) = index(path, &text).unwrap();
                let got: Vec<_> = found
                    .iter()
                    .map(|s| (s.name.as_str(), s.line, s.range.clone()))
                    .collect();
                let at =
                    |name: &str| text.find(name).unwrap()..text.find(name).unwrap() + name.len();
                assert_eq!(
                    got,
                    [("雪", 1, at("雪")), ("É", 3, at("É"))],
                    "{path} {end:?}"
                );
                assert!(!partial);
            }
        }
        // The editor also breaks lines here, even inside a comment.
        assert_eq!(
            list("a.rs", "/*\u{2028}\u{85}*/ fn a() {}"),
            ["3 Function a"]
        );
    }

    #[test]
    fn half_typed_source_keeps_its_outline() {
        assert_eq!(
            list("a.rs", "fn \nstruct A {\nfn b("),
            ["2 Struct A", "3 Function b"]
        );
        assert_eq!(list("a.py", "class\ndef a("), ["2 Function a"]);
        assert_eq!(
            list("a.ts", "class \nfunction a() {\nclass B {"),
            ["2 Function a", "3 Class B"]
        );
        let text = "\u{feff}fn a<'a>() { r#\"é\"#; '\\''; \"\\é\" } /* /* */ */ `${ {`é`} }` \
                    export const é = (a): b => /[/]/ \"\"\"\\\"\"\"\" ```\n# é #\né\n===\n<!--\r\n-->";
        for path in ["a.rs", "a.py", "a.ts", "a.md"] {
            for (at, _) in text.char_indices() {
                list(path, &text[..at]);
                list(path, &text[at..]);
            }
        }
    }

    #[test]
    fn results_are_bounded() {
        for path in ["a.txt", "a.json", "Makefile", "rs", ""] {
            assert_eq!(index(path, "fn a() {}"), None);
        }
        assert_eq!(index("a.rs", ""), Some((vec![], false)));
        let (found, partial) = index("a.rs", &"fn a() {}\n".repeat(MAX_SYMBOLS)).unwrap();
        assert_eq!((found.len(), partial), (MAX_SYMBOLS, false));
        for (path, line) in [("a.rs", "fn a() {}\n"), ("a.md", "# a\n")] {
            let (found, partial) = index(path, &line.repeat(MAX_SYMBOLS + 1)).unwrap();
            assert_eq!((found.len(), partial), (MAX_SYMBOLS, true));
        }
        // A name cut by the size limit is left out.
        let text = format!("fn a() {{}}\n{}\nfn né() {{}}", " ".repeat(MAX_BYTES - 15));
        assert!(text.len() > MAX_BYTES);
        let (found, partial) = index("a.rs", &text).unwrap();
        assert_eq!((found.len(), partial), (1, true));
    }

    // Each of these would run for minutes if any scan restarted per character.
    #[test]
    fn hostile_input_stays_linear() {
        for (path, unit) in [
            ("a.js", "/["),
            ("a.js", "`${"),
            ("a.js", "export const a = ("),
            ("a.js", "{"),
            ("a.rs", "r#"),
            ("a.rs", "r##\"#"),
            ("a.rs", "/*"),
            ("a.rs", "'"),
            ("a.py", "'''\\"),
            ("a.md", "- "),
            ("a.md", "---\n"),
            ("a.md", "<!-- \n"),
            ("a.md", "# # "),
        ] {
            let text = unit.repeat(MAX_BYTES / unit.len());
            assert!(index(path, &text).is_some());
        }
    }
}
