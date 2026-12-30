use super::{Called, Status, strict_error};

#[test]
fn strict_requires_finished_tools_and_complete_cleanup() {
    let mut call = Called {
        call_id: "example".into(),
        name: "read_file".into(),
        status: Some(Status::Done),
    };
    assert!(strict_error(std::slice::from_ref(&call), false).is_none());
    assert!(strict_error(&[], true).unwrap().contains("cleanup"));
    for status in [
        Some(Status::Running),
        Some(Status::Failed),
        Some(Status::Interrupted),
        None,
    ] {
        call.status = status;
        assert!(strict_error(std::slice::from_ref(&call), false).is_some());
    }
}
