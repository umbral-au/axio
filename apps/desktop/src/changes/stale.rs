//! What puts the comparison on screen out of date.

/// Something that happened in a project after its Changes snapshot.
pub enum Activity<'a> {
    Saved,
    Wrote,
    Typed(&'a [u8]),
    TurnEnded,
}

/// Whether the activity could have changed files, so the snapshot is out of date.
pub fn outdates(activity: Activity) -> bool {
    match activity {
        Activity::Saved | Activity::Wrote | Activity::TurnEnded => true,
        // Return submits a line to the shell or the program reading it.
        Activity::Typed(keys) => keys.iter().any(|&b| b == b'\r' || b == b'\n'),
    }
}

#[test]
fn only_a_save_a_submitted_command_or_a_finished_turn_outdates_changes() {
    assert!(outdates(Activity::Saved));
    assert!(outdates(Activity::Wrote));
    assert!(outdates(Activity::TurnEnded));
    for line in [&b"\r"[..], b"make\r", b"\n", b"\x1b[200~a\nb\x1b[201~"] {
        assert!(outdates(Activity::Typed(line)), "{line:?}");
    }
    for keys in [&b"l"[..], b"ls -la", &[3], &[4], b"\x1b[A", b"\t", b"\x7f"] {
        assert!(!outdates(Activity::Typed(keys)), "{keys:?}");
    }
}
