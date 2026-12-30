//! Made-up keys only. Nothing here reaches a store or a terminal.

use axio_term::Key;

use super::*;

const KEY: &str = "fixture-key-0123456789";

fn press(key: &mut String, code: KeyCode, mods: Modifiers) -> Edited {
    edit(key, Event::Key(Key::new(code, mods)))
}

/// What is left of `before` after a press that ends nothing.
fn after(before: &str, code: KeyCode, mods: Modifiers) -> String {
    let mut key = before.to_owned();
    assert!(matches!(press(&mut key, code, mods), Edited::Pending));
    key
}

#[test]
fn only_providers_with_a_saved_key_are_found() {
    for provider in &PROVIDERS {
        assert_eq!(find(provider.id), Some(provider));
    }
    for other in ["chatgpt", "OpenAI", "tide", KEY, ""] {
        assert_eq!(find(other), None);
    }
}

#[test]
fn a_key_is_one_line_of_visible_ascii_and_no_refusal_repeats_it() {
    let accept = |text: &str| assert_eq!(checked(text.into()).as_deref(), Ok(text.trim()));
    accept(KEY);
    accept(&format!("  {KEY}\r\n"));
    accept(&"k".repeat(MAX_KEY));
    for (bytes, expected) in [
        (vec![0xff, 0xfe], "Expected a UTF-8 key."),
        (b" \r\n".to_vec(), "Expected a key."),
        (vec![b'k'; MAX_KEY + 1], "The key exceeds 4096 bytes."),
        (
            format!("{KEY} {KEY}").into_bytes(),
            "A key is one line without spaces or control characters.",
        ),
        (
            format!("{KEY}\u{7}{KEY}").into_bytes(),
            "A key is one line without spaces or control characters.",
        ),
        (
            format!("{KEY}é").into_bytes(),
            "Expected a visible ASCII key.",
        ),
    ] {
        assert_eq!(checked(bytes), Err((2, expected)));
    }
}

#[test]
fn a_press_types_deletes_or_clears() {
    assert_eq!(after("ab", KeyCode::Char('c'), Modifiers::NONE), "abc");
    assert_eq!(after("ab", KeyCode::Char('C'), Modifiers::SHIFT), "abC");
    assert_eq!(after("ab", KeyCode::Backspace, Modifiers::NONE), "a");
    assert_eq!(after("ab", KeyCode::Char('u'), Modifiers::CTRL), "");
    assert_eq!(after("ab", KeyCode::Char('x'), Modifiers::CTRL), "ab");
    assert_eq!(after("ab", KeyCode::Char('x'), Modifiers::ALT), "ab");
}

#[test]
fn escape_and_ctrl_c_cancel_and_ctrl_d_only_without_a_key() {
    let cancelled = |before: &str, code, mods| {
        matches!(press(&mut before.to_owned(), code, mods), Edited::Cancelled)
    };
    assert!(cancelled(KEY, KeyCode::Escape, Modifiers::NONE));
    assert!(cancelled(KEY, KeyCode::Char('c'), Modifiers::CTRL));
    assert!(cancelled("", KeyCode::Char('d'), Modifiers::CTRL));
    assert_eq!(after(KEY, KeyCode::Char('d'), Modifiers::CTRL), KEY);
}

#[test]
fn enter_takes_the_key_and_too_much_text_is_dropped() {
    let mut key = format!("{KEY}\n");
    let Edited::Entered(entered) = press(&mut key, KeyCode::Enter, Modifiers::NONE) else {
        panic!("Enter ends the entry");
    };
    assert_eq!(entered.as_deref(), Ok(KEY));
    assert_eq!(key, "");

    // Room for a line ending after the longest key, and no more.
    let mut key = String::new();
    let paste = |key: &mut String, length| edit(key, Event::Paste("k".repeat(length)));
    assert!(matches!(paste(&mut key, MAX_KEY + 2), Edited::Pending));
    let typed = press(&mut key, KeyCode::Char('k'), Modifiers::NONE);
    assert!(matches!(typed, Edited::Entered(Err(failure)) if failure == too_long()));
    assert_eq!(key, "");
    let pasted = paste(&mut key, MAX_KEY + 3);
    assert!(matches!(pasted, Edited::Entered(Err(failure)) if failure == too_long()));
    assert_eq!(key, "");
}
