//! Durable prior bytes, file and command change records, hash-checked undo
//! and resume file summaries.

use std::fs;
use std::path::{Path, PathBuf};

use axio_core::permission::Rules;
use serde_json::json;

use super::super::{
    Checkpoint, CommandChanges, FileChange, FileEdit, Store, TurnChanges, UndoRecord, Writer,
};
use super::Scratch;
use crate::Cancel;
use crate::files::{self, EDIT, Files, READ, Snapshot, UndoChoice, UndoPlan, UndoStatus, WRITE};

fn work(scratch: &Scratch, entries: &[(&str, &[u8])]) -> PathBuf {
    let dir = scratch.0.join("work");
    fs::create_dir(&dir).unwrap();
    for (name, bytes) in entries {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, bytes).unwrap();
    }
    fs::canonicalize(dir).unwrap()
}

fn call_file(files: &mut Files, name: &str, arguments: serde_json::Value) -> files::Done {
    files
        .call(
            name,
            &arguments.to_string(),
            &Cancel::new(),
            &Rules::default(),
        )
        .unwrap()
        .unwrap()
}

#[test]
fn blobs_are_content_addressed_private_link_safe_and_verified() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let bytes = b"\xef\xbb\xbfline one\r\nline two\r\n";
    let digest = files::digest(bytes);

    store.keep().unwrap().put(digest, bytes).unwrap();
    // Putting the same content again deduplicates cleanly.
    store.keep().unwrap().put(digest, bytes).unwrap();
    assert_eq!(store.get_blob(digest).unwrap(), Some(bytes.to_vec()));

    let blobs_dir = store.blobs_dir();
    let blob_path = blobs_dir.join(digest.to_string());
    assert!(blob_path.is_file());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(blobs_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&blob_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // Tampered blob fails verification instead of returning wrong bytes.
    fs::write(&blob_path, b"tampered").unwrap();
    assert!(store.get_blob(digest).is_err());

    // A symlink in place of a blob is refused.
    #[cfg(unix)]
    {
        let decoy = scratch.0.join("decoy");
        fs::write(&decoy, bytes).unwrap();
        fs::remove_file(&blob_path).unwrap();
        std::os::unix::fs::symlink(&decoy, &blob_path).unwrap();
        assert!(store.get_blob(digest).is_err());
    }
}

#[test]
fn turn_changes_collapse_edits_and_undo_restores_byte_exact_and_permissions() {
    let scratch = Scratch::new();
    let prior_a = b"\xef\xbb\xbfone\r\ntwo\r\n";
    let prior_b = b"alpha\nbeta\n";
    let root = work(&scratch, &[("a.txt", prior_a), ("b.txt", prior_b)]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root.join("a.txt"), fs::Permissions::from_mode(0o751)).unwrap();
    }

    let store = scratch.store();
    let mut writer = store.create(&root.to_string_lossy()).unwrap();
    let id = writer.id().to_owned();
    let mut files = Files::new(&root).unwrap();

    // Turn 1: edit a.txt twice, edit b.txt, create c.txt.
    let turn1 = writer.prompt("First turn").unwrap();
    let r_a = call_file(&mut files, READ, json!({"path": "a.txt"}));
    writer.seen("r1", r_a.seen.as_ref().unwrap());
    let r_b = call_file(&mut files, READ, json!({"path": "b.txt"}));
    writer.seen("r2", r_b.seen.as_ref().unwrap());

    for (cid, name, args) in [
        (
            "e1",
            EDIT,
            json!({"path": "a.txt", "old_text": "one", "new_text": "ONE"}),
        ),
        (
            "e2",
            EDIT,
            json!({"path": "a.txt", "old_text": "two", "new_text": "TWO"}),
        ),
        (
            "e3",
            EDIT,
            json!({"path": "b.txt", "old_text": "alpha", "new_text": "ALPHA"}),
        ),
        (
            "w1",
            WRITE,
            json!({"path": "c.txt", "content": "created\n"}),
        ),
    ] {
        let done = call_file(&mut files, name, args);
        let applied = done.change.as_ref().unwrap();
        if let Some(prior) = &applied.prior {
            store
                .keep()
                .unwrap()
                .put(applied.before.unwrap(), prior)
                .unwrap();
        }
        store
            .keep()
            .unwrap()
            .put(applied.after, &applied.written)
            .unwrap();
        writer
            .file_change(&FileChange {
                call_id: cid.into(),
                path: applied.path.clone(),
                before: applied.before,
                after: applied.after,
            })
            .unwrap();
    }
    writer.commit().unwrap();
    drop(writer);

    // Reopen session and inspect collapsed changes.
    let (log, mut writer) = store.open(&id).unwrap();
    let branch = log.branch();
    assert_eq!(branch.changes.len(), 1);
    let latest = &branch.changes[0];
    assert_eq!(latest.turn, turn1);
    assert_eq!(latest.files.len(), 3);
    assert_eq!(latest.files[0].path, root.join("a.txt"));
    assert_eq!(latest.files[0].before, Some(files::digest(prior_a)));
    assert_eq!(
        latest.files[0].after,
        files::digest(b"\xef\xbb\xbfONE\r\nTWO\r\n")
    );
    assert_eq!(latest.files[2].path, root.join("c.txt"));
    assert_eq!(latest.files[2].before, None);

    // Inspect and apply undo when nothing changed outside Axio.
    let plan = files::inspect_undo(&store, latest);
    assert!(!plan.has_conflicts());
    let outcome = files::apply_undo(&store, &plan, UndoChoice::All).unwrap();
    assert_eq!(outcome.restored.len(), 3);
    assert!(outcome.kept.is_empty());

    assert_eq!(fs::read(root.join("a.txt")).unwrap(), prior_a);
    assert_eq!(fs::read(root.join("b.txt")).unwrap(), prior_b);
    assert!(!root.join("c.txt").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(root.join("a.txt"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o751
        );
    }

    writer
        .undo(&UndoRecord {
            turn: latest.turn,
            restored: outcome.restored.clone(),
            kept: outcome.kept.clone(),
        })
        .unwrap();
    writer.commit().unwrap();
    drop(writer);

    // After undo is recorded, reopening shows nothing left to undo.
    let log = store.read(&id).unwrap();
    assert!(log.branch().changes.is_empty());
}

#[test]
fn undo_refuses_to_overwrite_manual_edit_and_selective_restore_keeps_it() {
    let scratch = Scratch::new();
    let root = work(&scratch, &[("a.txt", b"a0\n"), ("b.txt", b"b0\n")]);
    let store = scratch.store();
    let mut files = Files::new(&root).unwrap();

    call_file(&mut files, READ, json!({"path": "a.txt"}));
    call_file(&mut files, READ, json!({"path": "b.txt"}));
    let da = call_file(
        &mut files,
        EDIT,
        json!({"path": "a.txt", "old_text": "a0", "new_text": "a1"}),
    );
    let db = call_file(
        &mut files,
        EDIT,
        json!({"path": "b.txt", "old_text": "b0", "new_text": "b1"}),
    );
    let ca = da.change.unwrap();
    let cb = db.change.unwrap();
    store
        .keep()
        .unwrap()
        .put(ca.before.unwrap(), ca.prior.as_ref().unwrap())
        .unwrap();
    store.keep().unwrap().put(ca.after, &ca.written).unwrap();
    store
        .keep()
        .unwrap()
        .put(cb.before.unwrap(), cb.prior.as_ref().unwrap())
        .unwrap();
    store.keep().unwrap().put(cb.after, &cb.written).unwrap();

    // User manually edits b.txt after Axio wrote it.
    fs::write(root.join("b.txt"), b"b_user\n").unwrap();

    let turn = TurnChanges {
        turn: 1,
        files: vec![
            FileEdit::new(ca.path, ca.before, ca.after),
            FileEdit::new(cb.path, cb.before, cb.after),
        ],
        command_paths: vec![root.join("cmd.txt")],
        command_incomplete: false,
    };
    fs::write(root.join("cmd.txt"), b"from shell\n").unwrap();

    let plan: UndoPlan = files::inspect_undo(&store, &turn);
    assert!(plan.has_conflicts());
    assert_eq!(plan.clean().count(), 1);
    assert_eq!(plan.conflicts().count(), 1);
    assert_eq!(plan.items[0].status, UndoStatus::Ready);
    assert!(matches!(plan.items[1].status, UndoStatus::Changed));

    // All-or-nothing refuses when there is a conflict and leaves everything untouched.
    assert!(files::apply_undo(&store, &plan, UndoChoice::All).is_err());
    assert_eq!(fs::read(root.join("a.txt")).unwrap(), b"a1\n");
    assert_eq!(fs::read(root.join("b.txt")).unwrap(), b"b_user\n");
    assert_eq!(fs::read(root.join("cmd.txt")).unwrap(), b"from shell\n");

    // Choosing to restore the others restores only a.txt and leaves b.txt and cmd.txt intact.
    let outcome = files::apply_undo(&store, &plan, UndoChoice::RestoreClean).unwrap();
    assert_eq!(outcome.restored, [root.join("a.txt")]);
    assert_eq!(outcome.kept, [root.join("b.txt")]);
    assert_eq!(fs::read(root.join("a.txt")).unwrap(), b"a0\n");
    assert_eq!(fs::read(root.join("b.txt")).unwrap(), b"b_user\n");
    assert_eq!(fs::read(root.join("cmd.txt")).unwrap(), b"from shell\n");
}

#[test]
fn snapshot_detects_created_modified_same_length_and_deleted_files_skipping_ignored() {
    let scratch = Scratch::new();
    let root = work(
        &scratch,
        &[
            (".gitignore", b"ignored.txt\n"),
            ("keep.txt", b"unchanged\n"),
            ("mod.txt", b"aaaa\n"),
            ("del.txt", b"gone\n"),
            ("ignored.txt", b"ignore me\n"),
        ],
    );
    let cancel = Cancel::new();
    let rules = Rules::default();
    let before = Snapshot::capture(&root, &rules, &[], &cancel);

    // Same-length modification immediately after capture (tests coarse mtime resistance),
    // creation, deletion, and ignored modification.
    fs::write(root.join("mod.txt"), b"bbbb\n").unwrap();
    fs::write(root.join("new.txt"), b"hello\n").unwrap();
    fs::remove_file(root.join("del.txt")).unwrap();
    fs::write(root.join("ignored.txt"), b"changed ignored\n").unwrap();

    let after = Snapshot::capture(&root, &rules, &[], &cancel);
    let diff = before.diff(&after, &root, &rules);
    assert!(!diff.incomplete);
    let mut expected = vec![
        root.join("del.txt"),
        root.join("mod.txt"),
        root.join("new.txt"),
    ];
    expected.sort();
    assert_eq!(diff.paths, expected);
}

#[test]
fn resume_file_summary_reports_intact_external_and_command_changes() {
    let scratch = Scratch::new();
    let root = work(&scratch, &[("a.txt", b"a0\n"), ("b.txt", b"b0\n")]);
    let store = scratch.store();
    let mut writer = store.create(&root.to_string_lossy()).unwrap();
    let id = writer.id().to_owned();
    let mut files = Files::new(&root).unwrap();

    writer.prompt("Edit both").unwrap();
    call_file(&mut files, READ, json!({"path": "a.txt"}));
    call_file(&mut files, READ, json!({"path": "b.txt"}));
    let da = call_file(
        &mut files,
        EDIT,
        json!({"path": "a.txt", "old_text": "a0", "new_text": "a1"}),
    );
    let db = call_file(
        &mut files,
        EDIT,
        json!({"path": "b.txt", "old_text": "b0", "new_text": "b1"}),
    );
    for (cid, applied) in [("e1", da.change.unwrap()), ("e2", db.change.unwrap())] {
        writer
            .file_change(&FileChange {
                call_id: cid.into(),
                path: applied.path,
                before: applied.before,
                after: applied.after,
            })
            .unwrap();
    }
    writer
        .command_changes(&CommandChanges {
            call_id: "sh1".into(),
            paths: vec![root.join("cmd.txt")],
            incomplete: false,
        })
        .unwrap();
    writer.commit().unwrap();
    drop(writer);

    // Externally edit b.txt before resuming.
    fs::write(root.join("b.txt"), b"b_outside\n").unwrap();

    let log = store.read(&id).unwrap();
    let summary = files::summarize_resume(&log.branch().changes);
    assert_eq!(summary.intact, [root.join("a.txt")]);
    assert_eq!(summary.changed_outside, [root.join("b.txt")]);
    assert!(summary.removed_outside.is_empty());
    assert_eq!(summary.command_paths, [root.join("cmd.txt")]);
    assert!(!summary.command_incomplete);
}

#[test]
fn undo_records_forget_restored_files_from_seen_on_resume() {
    let scratch = Scratch::new();
    let root = work(&scratch, &[("a.txt", b"one\n")]);
    let store = scratch.store();
    let mut writer = store.create(&root.to_string_lossy()).unwrap();
    let id = writer.id().to_owned();

    let turn = writer.prompt("Edit a").unwrap();
    let before = files::digest(b"one\n");
    let after = files::digest(b"two\n");
    let seen = files::Seen {
        path: root.join("a.txt"),
        digest: after,
    };
    writer.seen("e1", &seen);
    writer
        .item(&axio_core::Item::ToolResult {
            call_id: "e1".into(),
            status: axio_core::Status::Done,
            output: "Edited a.txt".into(),
        })
        .unwrap();
    writer
        .file_change(&FileChange {
            call_id: "e1".into(),
            path: root.join("a.txt"),
            before: Some(before),
            after,
        })
        .unwrap();
    writer.commit().unwrap();

    assert_eq!(store.read(&id).unwrap().branch().seen.len(), 1);

    writer
        .undo(&UndoRecord {
            turn,
            restored: vec![root.join("a.txt")],
            kept: Vec::new(),
        })
        .unwrap();
    writer.commit().unwrap();
    drop(writer);

    let branch = store.read(&id).unwrap().branch();
    assert!(branch.seen.is_empty());
    assert!(branch.changes.is_empty());
    assert!(Path::new(&root).exists());
}

#[test]
fn undo_refuses_symlinks_hardlinks_and_corrupt_or_missing_blobs() {
    let scratch = Scratch::new();
    let root = work(&scratch, &[("a.txt", b"v1\n"), ("b.txt", b"v1\n")]);
    let store = scratch.store();
    let before = files::digest(b"v0\n");
    let after = files::digest(b"v1\n");

    // Missing prior blob is blocked, nothing changed.
    let turn = TurnChanges {
        turn: 1,
        files: vec![FileEdit {
            path: root.join("a.txt"),
            before: Some(before),
            after,
            interrupted: false,
        }],
        command_paths: Vec::new(),
        command_incomplete: false,
    };
    let plan = files::inspect_undo(&store, &turn);
    assert!(matches!(plan.items[0].status, UndoStatus::Blocked(_)));
    assert!(files::apply_undo(&store, &plan, UndoChoice::All).is_err());
    assert_eq!(fs::read(root.join("a.txt")).unwrap(), b"v1\n");

    // Store prior blob, then replace a.txt with a hard link and b.txt with a symlink.
    store.keep().unwrap().put(before, b"v0\n").unwrap();
    fs::hard_link(root.join("a.txt"), root.join("a_hard.txt")).unwrap();
    let plan = files::inspect_undo(&store, &turn);
    assert!(matches!(plan.items[0].status, UndoStatus::Blocked(_)));
    assert!(files::apply_undo(&store, &plan, UndoChoice::All).is_err());

    #[cfg(unix)]
    {
        fs::remove_file(root.join("b.txt")).unwrap();
        std::os::unix::fs::symlink(root.join("a.txt"), root.join("b.txt")).unwrap();
        let sym_turn = TurnChanges {
            turn: 2,
            files: vec![FileEdit {
                path: root.join("b.txt"),
                before: Some(before),
                after,
                interrupted: false,
            }],
            command_paths: Vec::new(),
            command_incomplete: false,
        };
        let plan = files::inspect_undo(&store, &sym_turn);
        assert!(matches!(plan.items[0].status, UndoStatus::Blocked(_)));
    }
}

#[test]
fn conflict_diff_shows_unified_diff_and_handles_removed_and_binary_files() {
    let scratch = Scratch::new();
    let root = work(
        &scratch,
        &[
            ("text.txt", b"line 1\nuser edit\n"),
            ("bin.dat", b"\x00\x01\x02"),
        ],
    );
    let store = scratch.store();
    let axio_text = b"line 1\naxio edit\n";
    let after_text = files::digest(axio_text);
    store.keep().unwrap().put(after_text, axio_text).unwrap();

    let item = files::UndoItem {
        path: root.join("text.txt"),
        before: Some(files::digest(b"line 1\norig\n")),
        after: after_text,
        status: UndoStatus::Changed,
    };
    let diff = files::conflict_diff(&store, &item, "text.txt");
    assert!(diff.contains("-axio edit"), "{diff}");
    assert!(diff.contains("+user edit"), "{diff}");

    let removed_item = files::UndoItem {
        path: root.join("gone.txt"),
        before: Some(files::digest(b"orig\n")),
        after: after_text,
        status: UndoStatus::Removed,
    };
    let removed_diff = files::conflict_diff(&store, &removed_item, "gone.txt");
    assert!(removed_diff.contains("removed on disk"), "{removed_diff}");

    let bin_item = files::UndoItem {
        path: root.join("bin.dat"),
        before: Some(files::digest(b"orig\n")),
        after: after_text,
        status: UndoStatus::Changed,
    };
    let bin_diff = files::conflict_diff(&store, &bin_item, "bin.dat");
    assert!(bin_diff.contains("binary file"), "{bin_diff}");
}

#[test]
fn undo_history_survives_compaction_and_branches_keep_their_own_changes() {
    let scratch = Scratch::new();
    let root = work(&scratch, &[("a.txt", b"v0\n")]);
    let store = scratch.store();
    let mut writer = store.create(&root.to_string_lossy()).unwrap();
    let id = writer.id().to_owned();

    let t1 = writer.prompt("Turn 1").unwrap();
    writer
        .file_change(&FileChange {
            call_id: "e1".into(),
            path: root.join("a.txt"),
            before: Some(files::digest(b"v0\n")),
            after: files::digest(b"v1\n"),
        })
        .unwrap();
    writer.commit().unwrap();

    let t2 = writer.prompt("Turn 2").unwrap();
    writer
        .file_change(&FileChange {
            call_id: "e2".into(),
            path: root.join("a.txt"),
            before: Some(files::digest(b"v1\n")),
            after: files::digest(b"v2\n"),
        })
        .unwrap();
    writer
        .compaction(&Checkpoint {
            boundary: t2,
            before: 100,
            after: 20,
            summary: "summary".into(),
        })
        .unwrap();
    writer.commit().unwrap();

    // Compaction does not drop earlier turns' undoable changes.
    let log = store.read(&id).unwrap();
    let branch = log.branch();
    assert_eq!(branch.changes.len(), 2);
    assert_eq!(branch.changes[0].turn, t1);
    assert_eq!(branch.changes[1].turn, t2);

    // Branching before Turn 2 keeps only Turn 1's changes.
    let fork = log.branch_from(branch.prompts[1].parent);
    assert_eq!(fork.changes.len(), 1);
    assert_eq!(fork.changes[0].turn, t1);
}

#[test]
fn partial_undo_keeps_unrestored_edits_on_resume() {
    let scratch = Scratch::new();
    let root = work(&scratch, &[("a.txt", b"new"), ("b.txt", b"new")]);
    let store = scratch.store();
    let mut writer = store.create(&root.to_string_lossy()).unwrap();
    let id = writer.id().to_owned();
    let turn = writer.prompt("Edit both").unwrap();
    for name in ["a.txt", "b.txt"] {
        writer
            .file_change(&FileChange {
                call_id: name.into(),
                path: root.join(name),
                before: Some(files::digest(b"old")),
                after: files::digest(b"new"),
            })
            .unwrap();
    }
    writer
        .undo(&UndoRecord {
            turn,
            restored: vec![root.join("a.txt")],
            kept: vec![root.join("b.txt")],
        })
        .unwrap();
    writer.commit().unwrap();
    drop(writer);
    let branch = store.read(&id).unwrap().branch();
    assert_eq!(branch.changes.len(), 1);
    assert_eq!(branch.changes[0].files.len(), 1);
    assert_eq!(branch.changes[0].files[0].path, root.join("b.txt"));
}

#[test]
fn undo_keeps_command_paths_and_incomplete_scans_on_resume() {
    let scratch = Scratch::new();
    let root = work(&scratch, &[("a.txt", b"old")]);
    let store = scratch.store();
    let mut writer = store.create(&root.to_string_lossy()).unwrap();
    let id = writer.id().to_owned();
    for incomplete in [false, true] {
        let turn = writer.prompt("Mixed edits").unwrap();
        writer
            .file_change(&FileChange {
                call_id: "edit".into(),
                path: root.join("a.txt"),
                before: Some(files::digest(b"old")),
                after: files::digest(b"new"),
            })
            .unwrap();
        writer
            .command_changes(&CommandChanges {
                call_id: "command".into(),
                paths: if incomplete {
                    vec![]
                } else {
                    vec![root.join("cmd.txt")]
                },
                incomplete,
            })
            .unwrap();
        writer
            .undo(&UndoRecord {
                turn,
                restored: vec![root.join("a.txt")],
                kept: vec![],
            })
            .unwrap();
    }
    writer.commit().unwrap();
    drop(writer);
    let changes = store.read(&id).unwrap().branch().changes;
    assert_eq!(changes.len(), 2);
    assert!(changes.iter().all(|set| set.files.is_empty()));
    assert_eq!(changes[0].command_paths, [root.join("cmd.txt")]);
    assert!(changes[1].command_incomplete);
}

/// Stores the bytes of a file call's change and records it on the turn, as
/// the host does.
fn record(store: &Store, writer: &mut Writer, done: files::Done) {
    let applied = done.change.unwrap();
    if let Some(prior) = &applied.prior {
        store
            .keep()
            .unwrap()
            .put(applied.before.unwrap(), prior)
            .unwrap();
    }
    store
        .keep()
        .unwrap()
        .put(applied.after, &applied.written)
        .unwrap();
    writer
        .file_change(&FileChange {
            call_id: "file".into(),
            path: applied.path,
            before: applied.before,
            after: applied.after,
        })
        .unwrap();
}

#[test]
fn undo_blocks_a_file_changed_outside_between_two_edits_of_a_turn() {
    // The last write leaves new content, or returns to the turn's first
    // bytes, which must not hide the outside edit as a net no-op.
    for last in ["D\n", "A\n"] {
        let scratch = Scratch::new();
        let root = work(&scratch, &[("a.txt", b"A\n"), ("b.txt", b"b0\n")]);
        let store = scratch.store();
        let mut writer = store.create(&root.to_string_lossy()).unwrap();
        let id = writer.id().to_owned();
        let mut files = Files::new(&root).unwrap();
        writer.prompt("Edit around the user").unwrap();

        call_file(&mut files, READ, json!({"path": "a.txt"}));
        call_file(&mut files, READ, json!({"path": "b.txt"}));
        for (path, content) in [("a.txt", "B\n"), ("b.txt", "b1\n")] {
            let done = call_file(&mut files, WRITE, json!({"path": path, "content": content}));
            record(&store, &mut writer, done);
        }
        fs::write(root.join("a.txt"), b"C\n").unwrap();
        call_file(&mut files, READ, json!({"path": "a.txt"}));
        // A later unbroken edit does not mend the chain.
        for content in ["between\n", last] {
            let done = call_file(
                &mut files,
                WRITE,
                json!({"path": "a.txt", "content": content}),
            );
            record(&store, &mut writer, done);
        }
        writer.commit().unwrap();
        drop(writer);

        let changes = store.read(&id).unwrap().branch().changes;
        let plan = files::inspect_undo(&store, &changes[0]);
        assert_eq!(plan.items.len(), 2, "{last:?}");
        assert_eq!(plan.items[0].path, root.join("a.txt"));
        assert!(
            matches!(plan.items[0].status, UndoStatus::Blocked(_)),
            "{last:?}: {:?}",
            plan.items[0].status
        );
        assert_eq!(plan.items[1].status, UndoStatus::Ready);

        assert!(files::apply_undo(&store, &plan, UndoChoice::All).is_err());
        assert_eq!(fs::read(root.join("b.txt")).unwrap(), b"b1\n");
        let outcome = files::apply_undo(&store, &plan, UndoChoice::RestoreClean).unwrap();
        assert_eq!(outcome.restored, [root.join("b.txt")]);
        assert_eq!(outcome.kept, [root.join("a.txt")]);
        assert_eq!(fs::read(root.join("a.txt")).unwrap(), last.as_bytes());
    }
}

#[test]
fn undo_blocks_a_file_a_command_changed_in_the_same_turn() {
    let scratch = Scratch::new();
    let root = work(&scratch, &[("a.txt", b"a0\n"), ("b.txt", b"b0\n")]);
    let store = scratch.store();
    let mut writer = store.create(&root.to_string_lossy()).unwrap();
    let id = writer.id().to_owned();
    let mut files = Files::new(&root).unwrap();
    writer.prompt("Run a command, then edit").unwrap();

    // The paths come from a real snapshot, so this also covers their format.
    let rules = Rules::default();
    let before = Snapshot::capture(&root, &rules, &[], &Cancel::new());
    fs::write(root.join("a.txt"), b"from shell\n").unwrap();
    let after = Snapshot::capture(&root, &rules, &[], &Cancel::new());
    let diff = before.diff(&after, &root, &rules);
    writer
        .command_changes(&CommandChanges {
            call_id: "command".into(),
            paths: diff.paths,
            incomplete: diff.incomplete,
        })
        .unwrap();
    for path in ["a.txt", "b.txt"] {
        call_file(&mut files, READ, json!({"path": path}));
        let done = call_file(
            &mut files,
            WRITE,
            json!({"path": path, "content": "edited\n"}),
        );
        record(&store, &mut writer, done);
    }
    writer.commit().unwrap();
    drop(writer);

    let changes = store.read(&id).unwrap().branch().changes;
    let plan = files::inspect_undo(&store, &changes[0]);
    assert!(
        matches!(plan.items[0].status, UndoStatus::Blocked(_)),
        "{:?}",
        plan.items[0].status
    );
    assert_eq!(plan.items[1].status, UndoStatus::Ready);
    let outcome = files::apply_undo(&store, &plan, UndoChoice::RestoreClean).unwrap();
    assert_eq!(outcome.restored, [root.join("b.txt")]);
    assert_eq!(fs::read(root.join("a.txt")).unwrap(), b"edited\n");
}

#[test]
#[cfg(unix)]
fn undo_rechecks_the_parent_after_preview() {
    let scratch = Scratch::new();
    let root = work(&scratch, &[("dir/created", b"mine")]);
    let store = scratch.store();
    let turn = TurnChanges {
        turn: 1,
        files: vec![FileEdit::new(
            root.join("dir/created"),
            None,
            files::digest(b"mine"),
        )],
        command_paths: vec![],
        command_incomplete: false,
    };
    let preview = files::inspect_undo(&store, &turn);
    assert!(!preview.has_conflicts());
    let outside = scratch.0.join("outside");
    fs::rename(root.join("dir"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("dir")).unwrap();
    let result = files::apply_undo(&store, &preview, UndoChoice::All);
    assert!(result.is_err());
    assert_eq!(fs::read(outside.join("created")).unwrap(), b"mine");
}
