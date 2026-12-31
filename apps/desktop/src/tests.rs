use super::Notice;
use crate::agent::Answer;
use crate::ui::messages::Copied;

#[test]
fn a_later_status_can_be_read_without_losing_an_undismissed_error() {
    let mut notice = Notice::default();
    notice.failure("Could not reload.".into());
    notice.confirm("Copy saved".into());
    assert_eq!(notice.problem.as_deref(), Some("Could not reload."));
    assert_eq!(notice.text, "Copy saved");
    notice.settle();
    assert!(notice.text.is_empty());
    assert_eq!(notice.problem.as_deref(), Some("Could not reload."));
}

#[test]
fn errors_stay_until_dismissed_and_confirmations_clear_themselves() {
    let mut error = Notice::default();
    error.failure("Could not reload.".into());
    error.settle();
    assert_eq!(error.problem.as_deref(), Some("Could not reload."));
    let mut confirmation = Notice {
        text: "Reply copied".into(),
        ..Default::default()
    };
    confirmation.settle();
    assert!(confirmation.text.is_empty());
}

#[test]
fn words_about_a_stop_go_with_their_turn_and_nothing_else_does() {
    const STOPPING: &str = "Stopping this turn.";
    let stops = |turn| {
        let mut notice = Notice::default();
        notice.failure("Could not reload.".into());
        notice.confirm(STOPPING.into());
        notice.stopping = Some(turn);
        notice
    };
    let mut notice = stops(7);
    assert!(!notice.turn_over(|turn| turn == 7));
    assert_eq!(notice.text, STOPPING);
    // The next turn is not the one that stops.
    assert!(notice.turn_over(|turn| turn == 8));
    assert!(notice.text.is_empty());
    assert_eq!(notice.problem.as_deref(), Some("Could not reload."));
    assert!(!notice.turn_over(|_| false), "it goes only once");

    // Something else was said since, even in the same words.
    for later in ["Reply copied", STOPPING] {
        let mut notice = stops(7);
        notice.confirm(later.into());
        assert!(!notice.turn_over(|_| false));
        assert_eq!(notice.text, later);
    }
    let mut notice = stops(7);
    notice.failure("Could not save.".into());
    assert!(!notice.turn_over(|_| false));
    assert_eq!(notice.problem.as_deref(), Some("Could not save."));
}

#[test]
fn copied_clears_with_the_confirmation() {
    let copied = |link: &str| Some(Copied::new((1, 0), link.into(), None, &[]));
    let mut notice = Notice::default();
    notice.failure("The chart could not be read.".into());
    notice.confirm("Reply copied".into());
    notice.copied = copied("axio:copy/2");
    notice.confirm("Code copied".into());
    assert!(notice.copied.is_none());
    notice.copied = copied("axio:saved-code/1/3");
    notice.settle();
    assert!(notice.copied.is_none());
    assert!(notice.text.is_empty());
    assert_eq!(
        notice.problem.as_deref(),
        Some("The chart could not be read.")
    );
}

#[test]
fn copied_belongs_to_one_chat_and_to_the_reply_as_it_was() {
    let reply = |id: u64, text: &str| {
        let mut answer = Answer::default();
        answer.id = id;
        answer.text = text.into();
        answer
    };
    let mut turns = vec![reply(7, "High at noon."), reply(9, "Low at")];
    let first = Copied::new((1, 2), "axio:copy/7".into(), Some(7), &turns);
    let last = Copied::new((1, 2), "axio:code/9/0".into(), Some(9), &turns);
    let saved = Copied::new((1, 2), "axio:saved-code/4/0".into(), None, &turns);
    assert_eq!(first.link((1, 2), &turns), Some("axio:copy/7"));
    assert_eq!(last.link((1, 2), &turns), Some("axio:code/9/0"));
    for elsewhere in [(1, 3), (2, 2)] {
        assert_eq!(first.link(elsewhere, &turns), None, "{elsewhere:?}");
        assert_eq!(saved.link(elsewhere, &turns), None, "{elsewhere:?}");
    }
    turns[1].text.push_str(" six.");
    assert_eq!(last.link((1, 2), &turns), None, "only a part was copied");
    assert_eq!(first.link((1, 2), &turns), Some("axio:copy/7"));
    assert_eq!(saved.link((1, 2), &turns), Some("axio:saved-code/4/0"));
    // A long chat drops its first turns, and the next one takes their place.
    let kept = Copied::new((1, 2), "axio:copy/9".into(), Some(9), &turns);
    turns.remove(0);
    turns[0].text = "High at noon.".into();
    assert_eq!(first.link((1, 2), &turns), None, "another reply was marked");
    turns[0].text = "Low at six.".into();
    assert_eq!(kept.link((1, 2), &turns), Some("axio:copy/9"));
}
