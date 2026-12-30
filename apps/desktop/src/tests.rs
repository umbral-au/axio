use super::Notice;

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
fn copied_belongs_to_one_link_and_clears_with_the_confirmation() {
    let mut notice = Notice::default();
    notice.failure("The chart could not be read.".into());
    notice.confirm("Reply copied".into());
    notice.copied = Some("axio:copy/2".into());
    notice.confirm("Code copied".into());
    assert!(notice.copied.is_none());
    notice.copied = Some("axio:saved-code/1/3".into());
    notice.settle();
    assert!(notice.copied.is_none());
    assert!(notice.text.is_empty());
    assert_eq!(
        notice.problem.as_deref(),
        Some("The chart could not be read.")
    );
}
