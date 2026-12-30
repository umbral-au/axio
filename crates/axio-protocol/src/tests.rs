use super::{review_text, token};

#[test]
fn review_text_and_limits_match_the_original_format() {
    assert_eq!(review_text::PREVIEW_LIMIT, 1_048_576);
    assert_eq!(review_text::NOTE_LIMIT, 1024);
    assert_eq!(
        review_text::TOO_LONG,
        "This change is too long to review in full in Desktop"
    );
    assert_eq!(
        review_text::INVISIBLE,
        "This change has characters that do not show, so nobody can review it in Desktop"
    );
    assert_eq!(review_text::DECLINED, "Declined in Desktop");
    assert_eq!(
        review_text::NOTED,
        "Declined in Desktop. The user gave this instruction with the decline, which approves no action: "
    );
    assert!(review_text::note(&"é".repeat(512)));
    assert!(!review_text::note(&"é".repeat(513)));
    assert!(review_text::visible("a\n\tb", true));
    assert!(!review_text::visible("a\n\tb", false));
    assert!(!review_text::visible("a\u{2060}b", true));
}

#[test]
fn a_short_word_passes_and_an_unfinished_private_block_stays_hidden() {
    let word = format!("npm_{}1", "a".repeat(14));
    assert!(!token::secret(&word));
    assert!(token::secret(&format!("{word}a")));
    assert_eq!(
        token::private_keys("before -----BEGIN PRIVATE KEY-----\nexample"),
        "before [redacted private key]"
    );
}
