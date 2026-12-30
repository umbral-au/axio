//! Bounded lexical colour for editable source. Ranges always index the original UTF-8.
#[cfg(test)]
#[test]
fn syntax_preserves_offsets_and_skips_literals() {
    let text = "let 🪸 = \"fn /*\"; // let\n/* hi\n */ return 42;";
    let pieces: Vec<_> = spans("file 1 src/a.rs", text)
        .into_iter()
        .map(|(r, k)| (&text[r], k))
        .collect();
    assert_eq!(
        pieces,
        [
            ("let", KEYWORD),
            ("\"fn /*\"", STRING),
            ("// let", COMMENT),
            ("/* hi\n */", COMMENT),
            ("return", KEYWORD),
            ("42", NUMBER)
        ]
    );
    assert!(spans("notes.txt", text).is_empty());
    assert!(spans("a.js", &"let ".repeat(70000)).is_empty());
    let python = "def café(): # \"\"";
    assert_eq!(&python[spans("a.py", python)[1].0.clone()], "# \"\"");
    let rust = "fn borrow<'a>(x: &'a str) -> bool { true }";
    assert_eq!(&rust[spans("a.rs", rust).last().unwrap().0.clone()], "true");
    assert_eq!(spans("config.json", r#"{"a": "b\"d", "n": null}"#).len(), 4);
}

pub const KEYWORD: u8 = 1;
pub const STRING: u8 = 2;
pub const COMMENT: u8 = 3;
pub const NUMBER: u8 = 4;

pub fn spans(key: &str, text: &str) -> Vec<(std::ops::Range<usize>, u8)> {
    let mut spans = vec![];
    let Some((_, ext)) = key.rsplit_once('.') else {
        return spans;
    };
    let python = ext == "py";
    let json = ext == "json";
    let rust = ext == "rs";
    if text.len() > 256 * 1024 || !matches!(ext, "rs" | "js" | "jsx" | "ts" | "tsx" | "py" | "json")
    {
        return spans;
    }
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();
        let mut ink = 0;
        i += 1;
        if (python && b == b'#') || (!python && !json && b == b'/' && next == Some(b'/')) {
            while i < bytes.len() && !matches!(bytes[i], b'\r' | b'\n') {
                i += 1;
            }
            ink = COMMENT;
        } else if !python && !json && b == b'/' && next == Some(b'*') {
            i += 1;
            i += text[i..].find("*/").map_or(bytes.len() - i, |n| n + 2);
            ink = COMMENT;
        } else if b == b'"' || (!json && b == b'\'') || (!rust && !python && !json && b == 96) {
            if rust
                && b == b'\''
                && next.is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
                && bytes.get(i + 1) != Some(&b)
            {
                continue;
            }
            while i < bytes.len() {
                let c = bytes[i];
                i += 1;
                if c == b'\\' && i < bytes.len() {
                    i += 1;
                } else if c == b || (c == b'\n' && b != 96) {
                    break;
                }
            }
            ink = STRING;
        } else if b.is_ascii_alphanumeric() || b == b'_' || b >= 128 {
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] >= 128)
            {
                i += 1;
            }
            let word = &text[start..i];
            if b.is_ascii_digit() {
                ink = NUMBER;
            } else if matches!(word, "true" | "false" | "null")
                || (!json
                    && matches!(
                        word,
                        "as" | "async"
                            | "await"
                            | "break"
                            | "class"
                            | "const"
                            | "continue"
                            | "def"
                            | "else"
                            | "enum"
                            | "export"
                            | "fn"
                            | "for"
                            | "from"
                            | "function"
                            | "if"
                            | "impl"
                            | "import"
                            | "in"
                            | "let"
                            | "loop"
                            | "match"
                            | "mod"
                            | "move"
                            | "mut"
                            | "new"
                            | "pub"
                            | "return"
                            | "self"
                            | "static"
                            | "struct"
                            | "super"
                            | "throw"
                            | "trait"
                            | "try"
                            | "type"
                            | "unsafe"
                            | "use"
                            | "var"
                            | "where"
                            | "while"
                            | "yield"
                            | "False"
                            | "True"
                            | "None"
                            | "and"
                            | "or"
                            | "not"
                            | "with"
                            | "except"
                            | "raise"
                            | "elif"
                    ))
            {
                ink = KEYWORD;
            }
        }
        if ink != 0 {
            if spans.len() >= 16_384 {
                return Vec::new();
            }
            spans.push((start..i, ink));
        }
    }
    spans
}
