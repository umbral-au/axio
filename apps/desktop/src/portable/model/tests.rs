use super::*;
#[test]
fn a_title_and_a_search_are_one_line_and_longer_texts_are_not() {
    let field = |mode| {
        let mut d = Document::default();
        d.load("a", mode, "", 0);
        d.field()
    };
    // The title of a pull request and both lists of a set-up.
    assert!(
        [
            (32, "Pull request title"),
            (34, "What new worktrees get"),
            (35, "Search choices for this set-up"),
            (36, "Your own words"),
            (37, "Search recent projects")
        ]
        .into_iter()
        .all(field)
    );
    // Dictation words is multiline on this surface.
    assert!(!field((31, "Dictation words")));
    // A draft, a file, a prompt and the text of a pull request.
    assert!(
        ![
            (0, "Draft"),
            (1, "File editor"),
            (3, "Agent prompt"),
            (33, "Pull request text")
        ]
        .into_iter()
        .any(field)
    );
}

#[test]
fn unwrapped_tabs_remember_both_scroll_axes_only_for_unchanged_text() {
    let mut d = Document {
        unwrapped: true,
        ..Default::default()
    };
    let text = "let value = 1;\n".repeat(60);
    d.load("a", (1, "File editor"), &text, 4);
    d.left = 87.5;
    d.scroll = 311;
    d.reveal = false;
    d.load("b", (1, "File editor"), &text, 0);
    assert_eq!((d.left, d.scroll), (0., 0));
    d.load("a", (1, "File editor"), &text, 4);
    assert_eq!((d.left, d.scroll), (87.5, 311));
    assert!(!d.reveal);
    d.load("b", (1, "File editor"), &text, 0);
    d.load("a", (1, "File editor"), "short", 1);
    assert_eq!((d.left, d.scroll), (0., 0));
    assert!(d.reveal);
}

#[test]
fn changing_wrap_in_another_tab_reveals_the_caret_on_return() {
    let mut d = Document::default();
    let line = "界".repeat(500);
    d.load("a", (1, "File editor"), &line, 400);
    d.scroll = 900;
    d.reveal = false;
    d.load("b", (1, "File editor"), "", 0);
    d.unwrapped = true;
    d.load("a", (1, "File editor"), &line, 400);
    assert_eq!(d.cursor(), 400);
    assert!(d.reveal, "the wrapped pixel offset is obsolete");
}

#[test]
fn tab_switch_restores_only_a_selection_on_the_same_file_text() {
    let mut d = Document::default();
    d.load("a", (1, "File editor"), "🪸 tide", 0);
    d.select(5, 0);
    d.load("b", (1, "File editor"), "shore", 0);
    d.load("a", (1, "File editor"), "🪸 tide", 0);
    assert_eq!((d.anchor, d.caret), (5, 0));
    d.load("b", (1, "File editor"), "shore", 0);
    d.load("a", (1, "File editor"), "changed", 1);
    assert_eq!((d.anchor, d.caret), (1, 1));
    d.load("chat", (3, "Agent prompt"), "a draft", 0);
    d.select(5, 0);
    d.load("other", (3, "Agent prompt"), "", 0);
    d.load("chat", (3, "Agent prompt"), "a draft", 4);
    assert_eq!((d.anchor, d.caret), (4, 4));
}

#[test]
fn typing_stops_at_pauses_selection_changes_and_atomic_edits() {
    let mut d = Document::default();
    d.load("draft", (3, "Agent prompt"), "first", 0);
    d.select(5, 0);
    let t = std::time::Instant::now();
    let later = t + std::time::Duration::from_secs(2);
    for c in ["é", "🌊", "!"] {
        d.type_text(c, t);
    }
    d.type_text("b", later);
    d.select(d.caret, d.caret);
    d.type_text("c", later);
    d.insert("d");
    d.type_text("e", later);
    for expected in ["é🌊!bcd", "é🌊!bc", "é🌊!b", "é🌊!", "first"] {
        d.history(false);
        assert_eq!(d.text, expected);
    }
    assert_eq!((d.anchor, d.caret), (5, 0));
    d.history(true);
    d.type_text("v", later);
    d.history(false);
    assert_eq!(d.text, "é🌊!");
    d.history(true);
    d.history(true);
    assert_eq!(d.text, "é🌊!v");
}

#[test]
fn switching_buffers_and_composing_cannot_merge_unrelated_edits() {
    let mut d = Document::default();
    d.load("a", (3, "Agent prompt"), "", 0);
    let t = std::time::Instant::now();
    d.type_text("a", t);
    d.load("b", (1, "File editor"), "", 0);
    d.type_text("b", t);
    d.load("a", (3, "Agent prompt"), "a", 1);
    d.type_text("s", t);
    d.insert("k");
    d.marked = Some(2..3);
    d.select(2, 3);
    d.insert("木");
    d.type_text("!", t);
    for expected in ["as木", "as", "a", ""] {
        d.history(false);
        assert_eq!(d.text, expected);
    }
    assert_eq!(d.history.bytes, "as木!".len());
    d.type_text("v", t);
    assert_eq!(d.history.bytes, 1);
}

#[test]
fn repeated_deletion_restores_the_whole_run_and_original_caret() {
    let mut d = Document::default();
    let text = "a🌊e\u{301}c";
    d.load("draft", (3, "Agent prompt"), text, 5);
    let cursor = d.caret;
    d.delete(true, false);
    d.delete(true, false);
    assert_eq!(d.text, "ac");
    d.history(false);
    assert_eq!(d.text, text);
    assert_eq!(d.range(), cursor..cursor);
    d.history(true);
    assert_eq!(d.text, "ac");
    d.history(false);
    d.select(1, 1);
    d.delete(false, false);
    d.delete(false, false);
    d.delete(true, false);
    assert_eq!(d.text, "c");
    d.history(false);
    assert_eq!(d.text, "ac");
    d.history(false);
    assert_eq!(d.text, text);
    assert_eq!(d.range(), 1..1);
}

#[test]
fn undo_preserves_the_direction_of_a_replaced_selection_and_redo_survives_noop() {
    let mut d = Document::default();
    d.load("draft", (3, "Agent prompt"), "a line", 0);
    d.select(6, 2);
    d.insert("word");
    d.history(false);
    assert_eq!(d.text, "a line");
    assert_eq!((d.anchor, d.caret), (6, 2));
    d.insert("line");
    d.history(true);
    assert_eq!(d.text, "a word");
}

#[test]
fn read_only_delete_cannot_change_the_selection() {
    let mut d = Document::default();
    d.load("review", (2, "Review edits"), "read", 2);
    d.delete(true, false);
    assert_eq!(d.range(), 2..2);
}

#[test]
fn column_jumps_count_graphemes_and_keep_the_caret_on_bad_input() {
    let mut d = Document::default();
    d.load("file", (1, "File editor"), "🐚e\u{301}雪\r\n\r\nx\n", 0);
    assert!(d.jump_to(1, 3));
    assert_eq!(d.cursor(), 4);
    for (line, column) in [(1, 5), (1, 0), (0, 1), (2, 2), (5, 1), (1, usize::MAX)] {
        assert!(!d.jump_to(line, column));
        assert_eq!(d.cursor(), 4);
    }
    assert!(d.jump_to(1, 4));
    assert_eq!(d.cursor(), 5);
    assert!(d.jump_to(4, 1));
    assert_eq!(d.caret, d.text.len());
}

#[test]
fn grapheme_edits_and_native_utf16_offsets_agree() {
    let mut d = Document::default();
    d.load("file", (1, "File editor"), "a🌊e\u{301}\r\nλ", 3);
    assert_eq!(d.range(), 1 + "🌊".len()..5);
    assert_eq!(d.position(), (1, 3));
    d.delete(true, false);
    assert_eq!(d.text, "ae\u{301}\r\nλ");
    d.history(false);
    assert_eq!(d.text, "a🌊e\u{301}\r\nλ");
    assert!(d.jump(2));
    assert_eq!(d.position(), (2, 1));
    assert!(!d.jump(3));
    d.delete(true, false);
    assert_eq!(d.text, "a🌊e\u{301}λ");
}
#[test]
fn unchanged_first_preedit_cannot_absorb_the_previous_undo_step() {
    let mut d = Document::default();
    d.load("draft", (3, "Agent prompt"), "", 0);
    d.insert("k");
    d.select(0, 1);
    d.insert("k");
    d.marked = Some(0..1);
    d.select(0, 1);
    d.insert("木");
    d.history(false);
    assert_eq!(d.text, "k");
    d.history(false);
    assert_eq!(d.text, "");
}

#[test]
fn an_ime_commit_replaces_selected_text_in_one_undo_step() {
    let mut d = Document::default();
    d.load("a", (1, "File editor"), "a tree", 0);
    d.select(2, 6);
    d.insert("k");
    for text in ["ki", "木"] {
        d.marked = Some(2..d.caret);
        d.select(2, d.caret);
        d.insert(text);
    }
    assert_eq!(d.text, "a 木");
    d.history(false);
    assert_eq!(d.text, "a tree");
    d.history(true);
    assert_eq!(d.text, "a 木");
}

#[test]
fn word_delete_respects_unicode_and_a_selection_wins() {
    let mut d = Document::default();
    d.load("a", (1, "File editor"), "first café last", 10);
    d.delete(true, true);
    assert_eq!(d.text, "first  last");
    d.history(false);
    d.select(0, 0);
    d.delete(false, true);
    assert_eq!(d.text, " café last");
    d.select(1, 3);
    d.delete(true, true);
    assert_eq!(d.text, " fé last");
}

#[test]
fn prompt_word_motion_keeps_contractions_and_groups_punctuation() {
    let mut d = Document::default();
    d.load("chat", (3, "Agent prompt"), "don't wait...", 13);
    d.delete(true, true);
    assert_eq!(d.text, "don't wait");
    d.delete(true, true);
    assert_eq!(d.text, "don't ");
    d.delete(true, true);
    assert_eq!(d.text, "");
    d.load("next", (3, "Agent prompt"), "?! 🇦🇺\nnext", 0);
    d.delete(false, true);
    assert_eq!(d.text, " 🇦🇺\nnext");
    d.delete(false, true);
    assert_eq!(d.text, "\nnext");
}

#[test]
fn word_edits_stop_at_code_punctuation_and_line_breaks() {
    for (before, after, back, expected) in [
        ("call();\n}\n\n    ", "", true, "call();\n}\n\n"),
        ("self.raw.borrow", "", true, "self.raw."),
        ("{\n  (", "", true, "{\n  "),
        ("a", "\nbeta", false, "abeta"),
        ("a", "  \r\nbeta", false, "a\r\nbeta"),
        ("a\r\n", "beta", true, "abeta"),
        ("", "field_name::next", false, "::next"),
        ("member.", "e\u{301}lan()", false, "member.()"),
        ("let ", "🧑‍💻.foo", false, "let .foo"),
        ("name::", "item", true, "nameitem"),
        ("one\u{2028}  ", "two", true, "one\u{2028}two"),
    ] {
        let mut d = Document::default();
        let value = format!("{before}{after}");
        d.load(
            "a",
            (1, "File editor"),
            &value,
            before.encode_utf16().count(),
        );
        d.delete(back, true);
        assert_eq!(d.text, expected, "editing {value:?}");
        d.history(false);
        assert_eq!(d.text, value);
        assert_eq!(d.caret, before.len());
    }
}

#[test]
fn line_edit_refusal_does_not_change_the_previous_redo_selection() {
    let mut d = Document::default();
    d.load("a", (1, "File editor"), "one", 0);
    d.insert("x");
    let revision = d.revision;
    assert!(!d.edit_lines(
        revision,
        crate::project::lines::Edit {
            range: 0..1,
            value: "\0".into(),
            after: crate::project::Selection {
                anchor: 0,
                caret: 0
            },
        }
    ));
    assert_eq!(d.revision, revision);
    assert_eq!(d.range(), 1..1);
    d.history(false);
    d.history(true);
    assert_eq!(d.range(), 1..1);
}

#[test]
fn line_edits_guard_composition_keep_reverse_selections_and_leave_the_save_base_alone() {
    use crate::project::{
        Selection,
        lines::{Action, plan},
    };
    let mut d = Document::default();
    d.load("a", (1, "File editor"), "one\ntwo\nthree", 0);
    let before = Selection {
        anchor: 6,
        caret: 4,
    };
    assert!(d.combine(
        "one\ntwo\nTHREE",
        "one\ntwo\nthree",
        "one\ntwo\nThree",
        before
    ));
    let edit = || plan("one\ntwo\nTHREE", "a.rs", before, Action::Down).unwrap();
    let revision = d.revision;
    d.marked = Some(4..6);
    assert!(!d.edit_lines(revision, edit()));
    assert_eq!(d.marked, Some(4..6));
    d.marked = None;
    assert!(!d.edit_lines(revision - 1, edit()));
    assert!(d.edit_lines(revision, edit()));
    assert_eq!(d.text, "one\nTHREE\ntwo");
    assert_eq!((d.anchor, d.caret), (12, 10));
    d.history(false);
    assert_eq!((d.anchor, d.caret), (6, 4));
    d.history(true);
    assert_eq!((d.anchor, d.caret), (12, 10));
    d.history(false);
    assert!(d.pending_base.is_none());
    d.history(false);
    assert_eq!(d.pending_base.as_deref(), Some("one\ntwo\nthree"));
    assert_eq!(d.text, "one\ntwo\nthree");
}

#[test]
fn line_edit_indent_keeps_logical_rows_and_replays_the_selection() {
    for sep in ["\r", "\r\n", "\n", "\u{85}", "\u{2028}", "\u{2029}"] {
        let mut d = Document::default();
        let before = format!("one{sep}  two{sep}three");
        d.load("a", (1, "File editor"), &before, 0);
        let end = before.find("three").unwrap();
        d.select(end, 1);
        d.indent(false);
        assert_eq!(d.text, format!("  one{sep}    two{sep}three"));
        assert_eq!((d.anchor, d.caret), (end + 4, 0));
        d.history(false);
        assert_eq!((d.anchor, d.caret), (end, 1));
        d.history(true);
        assert_eq!((d.anchor, d.caret), (end + 4, 0));
        d.indent(true);
        assert_eq!(d.text, before);
        d.select(end - sep.len(), end - sep.len());
        d.newline();
        assert_eq!(d.text, format!("one{sep}  two{sep}  {sep}three"));
    }
}

#[test]
fn pasted_line_breaks_stay_text_in_a_message() {
    for sep in ["\n", "\r\n"] {
        let mut d = Document::default();
        d.load("a", (3, "Agent prompt"), "Read this:", 10);
        let pasted = format!("{sep}one{sep}two{sep}");
        d.insert(&pasted);
        assert_eq!(d.text, format!("Read this:{pasted}"));
        d.history(false);
        assert_eq!(d.text, "Read this:");
    }
}

#[test]
fn line_edit_newline_uses_the_nearest_ending() {
    let mut d = Document::default();
    d.load("a", (1, "File editor"), "a\r\nb\nc", 0);
    d.select(4, 4);
    d.newline();
    assert_eq!(d.text, "a\r\nb\n\nc");
    d.select(7, 7);
    d.newline();
    assert_eq!(d.text, "a\r\nb\n\nc\n");
}

#[test]
fn read_only_and_per_buffer_history() {
    let mut d = Document::default();
    d.load("a", (3, "Agent prompt"), "", 0);
    d.insert("first");
    d.load("b", (1, "File editor"), "one\n  two\nthree", 0);
    d.select(0, 10);
    d.indent(false);
    assert_eq!(d.text, "  one\n    two\nthree");
    d.indent(true);
    assert_eq!(d.text, "one\n  two\nthree");
    d.history(false);
    assert_eq!(d.text, "  one\n    two\nthree");
    for mode in [
        (2, "Review edits"),
        (9, "Terminal output"),
        (13, "Conversation"),
    ] {
        d.load("", mode, "read", 0);
        d.select(0, 4);
        d.insert("bad");
        d.history(false);
        assert_eq!(d.text, "read");
    }
    d.load("a", (3, "Agent prompt"), "first", 5);
    d.history(false);
    assert_eq!(d.text, "");
    d.history(true);
    assert_eq!(d.text, "first");
    d.load("a", (3, "Agent prompt"), "outside", 0);
    d.history(false);
    assert_eq!(d.text, "outside");
}
#[test]
fn a_renamed_buffer_keeps_its_own_history_and_drops_the_old_one() {
    let mut d = Document::default();
    d.load("b", (1, "File editor"), "stale", 0);
    d.insert("!");
    d.load("a", (1, "File editor"), "", 0);
    d.insert("first");
    d.rename("a", "b");
    d.load("other", (1, "File editor"), "x", 0);
    d.load("b", (1, "File editor"), "first", 5);
    d.history(false);
    assert_eq!(d.text, "");
    d.history(true);
    d.load("other", (1, "File editor"), "x", 0);
    d.rename("b", "c");
    d.load("b", (1, "File editor"), "first", 0);
    d.history(false);
    assert_eq!(d.text, "first");
    d.load("c", (1, "File editor"), "first", 0);
    d.history(false);
    assert_eq!(d.text, "");
}
#[test]
fn greek_sigma_matches_all_cases_and_replaces_only_whole_graphemes() {
    let text = "ΟΔΟΣ οδος οδοσ Οδός";
    let mut d = Document::default();
    d.load("greek", (1, "File editor"), text, 0);
    for query in ["ΟΔΟΣ", "οδος", "οδοσ", "ΟδΟς"] {
        assert_eq!(d.find(query, 0, Default::default()), (3, 1));
        assert_eq!(&d.text[d.range()], "ΟΔΟΣ");
    }
    assert_eq!(d.replace("ΟΔΟΣ", "road", true, Default::default()), 3);
    assert_eq!(d.text, "road road road Οδός");
    d.history(false);
    assert_eq!(d.text, text);
}

#[test]
fn precise_find_handles_overlaps_and_unicode_edges_without_replacing_near_misses() {
    let both = Options {
        match_case: true,
        whole_word: true,
    };
    let mut d = Document::default();
    d.load(
        "a",
        (1, "File editor"),
        "Cafe\u{301} cafe\u{301} café CAFÉ ☀️café 𠮷café café𝑥",
        0,
    );
    assert_eq!(d.find("café", 0, both), (3, 1));
    assert_eq!(&d.text[d.range()], "cafe\u{301}");
    d.select(0, "Cafe\u{301}".len());
    assert_eq!(d.replace("café", "tea", false, both), 0);
    assert_eq!(d.replace("café", "tea", true, both), 3);
    assert_eq!(d.text, "Cafe\u{301} tea tea CAFÉ ☀️tea 𠮷café café𝑥");
    d.load("b", (1, "File editor"), "ba.a.a i++ ++j", 0);
    assert_eq!(d.find("a.a", 0, both), (1, 1));
    assert_eq!(d.range(), 3..6);
    assert_eq!(d.find("++", 0, both), (2, 1));
    d.load("c", (1, "File editor"), "a aa aa", 0);
    let fill = "x".repeat(600000);
    assert_eq!(d.replace("a", &fill, true, Default::default()), -2);
    assert_eq!(d.replace("a", &fill, true, both), 1);
    let flags = matches("🇧🇦🇦🇦", "🇦🇦");
    assert_eq!(flags.len(), 1);
    assert_eq!(flags[0], 8..16);
}

#[test]
fn replace_one_requires_the_selected_match() {
    let mut d = Document::default();
    let text = "sea one\nsea two\nsea three";
    d.load("a", (1, "File editor"), text, 0);
    for (start, end) in [(7, 7), (4, 7), (0, 2), (text.len(), text.len())] {
        d.select(start, end);
        assert_eq!(d.replace("sea", "bay", false, Default::default()), 0);
        assert_eq!(d.text, text);
        assert_eq!(d.range(), start..end);
    }
    d.select(11, 8);
    assert_eq!(d.replace("sea", "bay", false, Default::default()), 1);
    assert_eq!(d.text, "sea one\nbay two\nsea three");
    d.history(false);
    assert_eq!(d.text, text);
}
#[test]
fn canonical_search_replace_navigation_and_recall() {
    let mut d = Document::default();
    d.load("a", (1, "File editor"), "Café 🍃 CAFE\u{301} café", 0);
    assert_eq!(d.find("café", 0, Default::default()), (3, 1));
    assert_eq!(d.find("café", -1, Default::default()), (3, 3));
    assert_eq!(d.find("café", 1, Default::default()), (3, 1));
    assert_eq!(d.replace("café", "🌊", true, Default::default()), 3);
    assert_eq!(d.text, "🌊 🍃 🌊 🌊");
    d.history(false);
    assert_eq!(d.text, "Café 🍃 CAFE\u{301} café");
    d.load("draft", (3, "Agent prompt"), "", 0);
    d.prompts = vec!["a".into(), "b".into()];
    assert!(d.recall(true));
    assert_eq!(d.text, "b");
    assert!(d.recall(false));
    assert_eq!(d.text, "");
    d.insert("mine");
    assert!(!d.recall(true));
}

/// A Compose key shows nothing until the letter is there, and X11 and Wayland
/// hand over the key that breaks it off like any other.
#[test]
fn the_key_that_breaks_off_an_unseen_letter_ends_a_word() {
    let mut d = Document::default();
    d.load("a", (3, "Agent prompt"), "", 0);
    assert!(!d.ends_word());
    // Each key that goes on with it marks nothing once more.
    for _ in 0..2 {
        d.begins = true;
        d.key_down(None);
    }
    assert!(d.ends_word(), "Return broke it off");
    assert!(!d.ends_word(), "the next Return is one of its own");

    d.begins = true;
    d.key_down(None);
    d.key_down(Some("é"));
    assert!(!d.ends_word(), "the letter is there");
    // An input method can take away its mark long before a key.
    d.begins = true;
    d.key_down(Some("a"));
    assert!(!d.ends_word());
}

/// X11 and Wayland can commit an accent before they hand over the Return that
/// ended it, and then nothing is marked any more.
#[test]
fn the_end_of_a_word_is_known_until_the_next_key() {
    let start = |marked: &str| {
        let mut d = Document::default();
        d.load("a", (3, "Agent prompt"), "", 0);
        d.key_down(None);
        d.insert(marked);
        d.marked = Some(0..marked.len());
        assert!(!d.composed(false) && !d.ended);
        d
    };
    let mut d = start("´");
    d.select(0, 2);
    d.insert("´");
    assert!(d.composed(true) && d.ended, "commit, then Return");
    d.key_down(Some("x"));
    assert!(!d.ended, "another key came first");
    d.insert("x");
    assert!(!d.composed(false) && !d.ended, "a letter as usual");

    // Some input methods take the mark away before they commit.
    let mut d = start("ga");
    d.select(0, 2);
    d.insert("");
    assert!(d.composed(true) && d.ended);
    d.insert("가");
    assert!(!d.composed(false) && d.ended);

    // The key that completes an accent is a key of its own, and Return can
    // follow right after it. A single byte can stand for a commit.
    for (text, ended) in [("é", false), ("a", true)] {
        let mut d = start("´");
        d.key_down(Some(text));
        d.select(0, 2);
        d.insert(text);
        assert_eq!((d.composed(true), d.ended), (ended, ended), "{text}");
    }
}
