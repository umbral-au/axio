//! JSON Lines that are safe to show on a terminal.

use std::fmt::Write;

use serde_json::Value;

/// One line of the stream. JSON escapes C0 controls but leaves DEL, C1
/// controls and bidirectional controls as they are, and a terminal acts
/// on C1 controls and reorders text around the others. They can only be
/// in strings, so they are escaped too, which changes no value.
pub(crate) fn line(value: &Value) -> Vec<u8> {
    let unsafe_char = |c: char| c.is_control() || axio_term::is_bidi_control(c);
    let mut text = value.to_string();
    if text.contains(unsafe_char) {
        let mut escaped = String::with_capacity(text.len() + 16);
        for c in text.chars() {
            if unsafe_char(c) {
                let _ = write!(escaped, "\\u{:04x}", u32::from(c));
            } else {
                escaped.push(c);
            }
        }
        text = escaped;
    }
    let mut line = text.into_bytes();
    line.push(b'\n');
    line
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_line_escapes_c1_and_bidirectional_controls_and_keeps_every_value() {
        let text = "a\u{1b}]52;c;eA==\u{7} \u{9d}0;t\u{9c} \u{7f}\u{85} \u{202e}\u{2066} 漢字 😀\n";
        let value = json!({ "text": text, "key\u{9b}": [text] });
        let line = line(&value);
        let shown = String::from_utf8(line).unwrap();
        let (encoded, rest) = shown.split_once('\n').unwrap();
        assert_eq!(rest, "");
        assert!(!encoded.chars().any(char::is_control), "{encoded}");
        assert!(!encoded.contains(['\u{202e}', '\u{2066}']), "{encoded}");
        assert!(encoded.contains("\\u009d0;t\\u009c"), "{encoded}");
        assert!(encoded.contains("漢字 😀"), "{encoded}");
        assert_eq!(serde_json::from_str::<Value>(encoded).unwrap(), value);
    }

    #[test]
    fn a_line_without_controls_is_the_plain_encoding() {
        let value = json!({ "text": "plain 漢字\t\"quoted\"\n" });
        let mut plain = value.to_string().into_bytes();
        plain.push(b'\n');
        assert_eq!(line(&value), plain);
    }
}
