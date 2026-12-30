#[test]
fn read_only_calls_do_not_trigger_a_workspace_walk() {
    for name in ["read_file", "find_files", "search_files", "read_output"] {
        assert!(
            !super::may_change_files(&super::Call::new("1", name, "{}")),
            "{name}"
        );
    }
    for name in ["write_file", "edit_file", "shell", "process"] {
        assert!(
            super::may_change_files(&super::Call::new("1", name, "{}")),
            "{name}"
        );
    }
}

#[test]
fn earlier_undo_refuses_later_file_or_command_overlap_and_incomplete_scans() {
    use super::{FileEdit, TurnChanges, earlier_change, files};
    let root = std::path::Path::new(".");
    let edit = FileEdit::new("a.txt".into(), None, files::digest(b"new"));
    let first = TurnChanges {
        turn: 1,
        files: vec![edit.clone()],
        command_paths: vec![],
        command_incomplete: false,
    };
    let mut changes = [first.clone(), TurnChanges { turn: 2, ..first }];
    assert!(earlier_change(&changes, 2, root).is_err());
    changes[1].files.clear();
    changes[1].command_paths.push("a.txt".into());
    assert!(earlier_change(&changes, 2, root).is_err());
    changes[1].command_paths[0] = "b.txt".into();
    assert_eq!(earlier_change(&changes, 2, root).unwrap().turn, 1);
    changes[1].command_incomplete = true;
    assert!(earlier_change(&changes, 2, root).is_err());
    assert!(earlier_change(&changes, 3, root).is_err());
    assert!(earlier_change(&changes, 0, root).is_err());
}

#[test]
fn a_running_turn_keeps_a_broken_edit_chain_and_drops_a_net_no_op() {
    use super::{TurnCollector, files};
    let applied = |path: &str, before: &[u8], after: &[u8]| files::Applied {
        path: path.into(),
        before: Some(files::digest(before)),
        after: files::digest(after),
        prior: Some(before.to_vec()),
        written: after.to_vec(),
    };
    let mut collector = TurnCollector::new(1);
    collector.file(&applied("same.txt", b"A", b"B"));
    collector.file(&applied("same.txt", b"B", b"A"));
    assert!(collector.finish().is_none());

    let mut collector = TurnCollector::new(1);
    collector.file(&applied("broken.txt", b"A", b"B"));
    collector.file(&applied("broken.txt", b"C", b"A"));
    collector.file(&applied("whole.txt", b"A", b"B"));
    collector.file(&applied("whole.txt", b"B", b"D"));
    let files = collector.finish().unwrap().files;
    let edits: Vec<_> = files
        .iter()
        .map(|edit| (edit.path.to_str().unwrap(), edit.interrupted))
        .collect();
    assert_eq!(edits, [("broken.txt", true), ("whole.txt", false)]);
}
