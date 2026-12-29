//! Deleting a session: what goes, what stays, and what a process that died
//! on the way leaves behind.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axio_core::{Picture, PictureFormat};

use super::super::storage::{self, Access};
use super::super::{Error, FileChange, Store, UndoRecord};
use super::{Scratch, header, line, log_path};
use crate::files;

fn picture(bytes: &[u8]) -> Picture {
    Picture {
        key: files::digest(bytes).to_string(),
        format: PictureFormat::Png,
        width: 64,
        height: 9,
        bytes: Some(bytes.into()),
    }
}

/// A session that was sent these pictures and changed `tide.rs`.
fn session(store: &Store, id: &str, pictures: &[&[u8]], before: &[u8], after: &[u8]) {
    let mut writer = store.create_named(id, "/work/project").unwrap();
    let keep = store.keep().unwrap();
    for bytes in pictures.iter().chain([&before, &after]) {
        keep.put(files::digest(bytes), bytes).unwrap();
    }
    let sent: Vec<_> = pictures.iter().map(|bytes| picture(bytes)).collect();
    writer
        .prompt_with_pictures(&format!("Which bay is {id}?"), "", &[], None, &sent)
        .unwrap();
    writer
        .file_change(&FileChange {
            call_id: "c".into(),
            path: "/work/project/tide.rs".into(),
            before: Some(files::digest(before)),
            after: files::digest(after),
        })
        .unwrap();
    writer.commit().unwrap();
    let outputs = store.dir().join(format!("{id}.outputs"));
    fs::create_dir(&outputs).unwrap();
    fs::write(outputs.join("out-1"), format!("output of {id}")).unwrap();
}

/// Every file under `dir` by its path, with what it holds.
fn files_in(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut found = BTreeMap::new();
    let mut open = vec![dir.to_owned()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                found.insert(path.clone(), fs::read_to_string(path).unwrap());
            }
        }
    }
    found
}

/// The files that make up a store, without the lock that guards `blobs`.
fn kept(scratch: &Scratch) -> BTreeMap<PathBuf, String> {
    let mut found = files_in(&scratch.0);
    found.retain(|path, _| !path.ends_with(".blobs.lock"));
    found
}

fn version(store: &Store, id: &str) -> files::Digest {
    store.contents(id).unwrap().version
}

const FIRST: &[u8] = b"the first bay";
const SHARED: &[u8] = b"a bay both have";

/// The folder of a turn that Desktop has yet to show. Only the engine's first
/// line names the session of a turn that began one.
fn turn(scratch: &Scratch, name: &str, session: &str, began: bool) -> PathBuf {
    let dir = scratch.0.join("runs").join(name);
    storage::directory(&dir, true).unwrap();
    let continues = (!began).then_some(session);
    let about = serde_json::json!({"format":1,"prompt":"Which bay?","session":continues});
    let record = serde_json::json!({"type":"turn.started","session":session});
    fs::write(dir.join("about"), about.to_string()).unwrap();
    fs::write(dir.join("picture-1"), session).unwrap();
    fs::write(dir.join("record"), format!("{record}\n{{}}\n")).unwrap();
    fs::write(dir.join("lock"), "held\n").unwrap();
    dir
}

/// Two sessions with one picture and one file version in common, and what is
/// on disk once only `reef` is there.
fn two(scratch: &Scratch) -> (Store, BTreeMap<PathBuf, String>) {
    let store = scratch.store();
    session(&store, "reef", &[SHARED], b"high", b"low");
    turn(scratch, "turn-1", "reef", false);
    let alone = kept(scratch);
    session(&store, "bay", &[FIRST, SHARED], b"low", b"slack");
    turn(scratch, "turn-2", "bay", true);
    turn(scratch, "turn-3", "bay", false);
    (store, alone)
}

#[test]
fn deleting_a_session_takes_what_only_it_uses() {
    let scratch = Scratch::new();
    let (store, alone) = two(&scratch);
    assert!(kept(&scratch).len() > alone.len());

    let contents = store.contents("bay").unwrap();
    assert_eq!((contents.turns, contents.pictures), (1, 2));
    assert_eq!(contents.changed, [Path::new("/work/project/tide.rs")]);
    assert!(contents.outputs);
    store.delete("bay", contents.version).unwrap();

    // What is left is what was there before, byte for byte.
    assert_eq!(kept(&scratch), alone);
    assert_eq!(store.contents("reef").unwrap().pictures, 1);
    // The id is free again.
    store.create_named("bay", "/work/project").unwrap();
}

/// Its engine writes there until it ends, and has the session open.
#[test]
fn a_turn_that_lives_keeps_its_folder() {
    let scratch = Scratch::new();
    let (store, _) = two(&scratch);
    let dir = turn(&scratch, "turn-4", "bay", false);
    let lock = storage::open(&dir.join("lock"), Access::Lock).unwrap();
    lock.lock().unwrap();
    store.delete("bay", version(&store, "bay")).unwrap();
    assert!(dir.join("record").is_file());
    assert!(!scratch.0.join("runs/turn-3").exists());
}

/// Its engine may still write there, and its folder has the chat's prompts.
#[test]
fn a_turn_that_cannot_be_checked_keeps_its_folder_until_a_later_run() {
    let scratch = Scratch::new();
    let (store, alone) = two(&scratch);
    let dir = turn(&scratch, "turn-4", "bay", false);
    let lock = dir.join("lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    let left = store.delete("bay", version(&store, "bay")).unwrap_err();
    assert!(matches!(left, Error::Unfinished(_)), "{left}");
    assert!(dir.join("record").is_file());

    fs::remove_dir(&lock).unwrap();
    fs::write(&lock, "held\n").unwrap();
    store.finish_deletions().unwrap();
    assert_eq!(kept(&scratch), alone);
}

/// Between the look at the log and its lock, all of a deletion can happen.
#[test]
fn a_session_that_goes_before_it_is_locked_is_not_opened() {
    let scratch = Scratch::new();
    let (store, alone) = two(&scratch);
    let shown = version(&store, "bay");
    let open = store.open_after("bay", || store.delete("bay", shown).unwrap());
    assert!(matches!(open, Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound));
    assert_eq!(kept(&scratch), alone, "a lock file stays");
}

#[test]
fn two_processes_can_finish_the_same_deletion() {
    let scratch = Scratch::new();
    let (store, alone) = two(&scratch);
    let gone = store.dir().join("bay.deleting");
    // The other one comes when only the log is left, and nothing locks it.
    store
        .delete_step_by_step("bay", version(&store, "bay"), &mut || {
            if gone.exists() && !store.dir().join("bay.lock").exists() {
                store.finish_deletions().unwrap();
                assert!(!gone.exists());
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(kept(&scratch), alone);
    // Or it saw the log, and has the lock only after all was done.
    drop(storage::open(&store.dir().join("bay.lock"), Access::Lock).unwrap());
    store.finish("bay", &mut || Ok(())).unwrap();
    assert_eq!(kept(&scratch), alone);
}

/// A new session would lose its output to the end of that deletion.
#[test]
fn an_id_is_taken_until_its_deletion_is_finished() {
    let scratch = Scratch::new();
    let (store, _) = two(&scratch);
    let mut steps = 0;
    let died = store.delete_step_by_step("bay", version(&store, "bay"), &mut || {
        steps += 1;
        let killed = || Err(std::io::Error::other("killed"));
        if steps > 1 { killed() } else { Ok(()) }
    });
    assert!(matches!(died, Err(Error::Unfinished(_))));
    assert!(matches!(
        store.create_named("bay", "/work/project"),
        Err(Error::Exists)
    ));
    store.finish_deletions().unwrap();
    store.create_named("bay", "/work/project").unwrap();
}

#[test]
fn an_undone_change_is_not_counted_as_one_that_could_be_undone() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let mut writer = store.create_named("bay", "/work/project").unwrap();
    let turn = writer.prompt("Change both.").unwrap();
    for name in ["high.rs", "low.rs"] {
        writer
            .file_change(&FileChange {
                call_id: name.into(),
                path: name.into(),
                before: None,
                after: files::digest(name.as_bytes()),
            })
            .unwrap();
    }
    writer
        .undo(&UndoRecord {
            turn,
            restored: vec!["high.rs".into()],
            kept: Vec::new(),
        })
        .unwrap();
    writer.commit().unwrap();
    drop(writer);
    assert_eq!(
        store.contents("bay").unwrap().changed,
        [Path::new("low.rs")]
    );
}

#[test]
fn only_the_version_that_was_shown_is_deleted() {
    let scratch = Scratch::new();
    let (store, _) = two(&scratch);
    let shown = version(&store, "bay");
    let (_, mut writer) = store.open("bay").unwrap();
    assert!(matches!(store.delete("bay", shown), Err(Error::Locked)));
    writer.prompt("One more thing.").unwrap();
    writer.commit().unwrap();
    drop(writer);

    let before = kept(&scratch);
    assert!(matches!(store.delete("bay", shown), Err(Error::Changed)));
    assert!(matches!(store.delete("none", shown), Err(Error::Io(_))));
    assert!(matches!(
        store.delete("../bay", shown),
        Err(Error::InvalidId)
    ));
    assert_eq!(kept(&scratch), before);
    store.delete("bay", version(&store, "bay")).unwrap();
}

#[test]
fn a_damaged_session_can_go_and_one_from_a_newer_axio_stays() {
    let scratch = Scratch::new();
    let (store, alone) = two(&scratch);
    let path = log_path(&store, "bay");
    let mut text = fs::read_to_string(&path).unwrap();
    // The pictures are named after the damage as well.
    text = text.replacen("Which", "What!", 1);
    fs::write(&path, &text).unwrap();
    assert!(store.contents("bay").unwrap().damaged);
    store.delete("bay", version(&store, "bay")).unwrap();
    assert_eq!(kept(&scratch), alone);

    let newer = header(99, "later") + &line(1, Some(0), "prompt", r#"{"text":"Hello."}"#);
    fs::write(log_path(&store, "later"), &newer).unwrap();
    assert!(matches!(
        store.contents("later"),
        Err(Error::ReadOnly { format: 99 })
    ));
    let digest = files::digest(newer.as_bytes());
    assert!(matches!(
        store.delete("later", digest),
        Err(Error::ReadOnly { format: 99 })
    ));
    assert_eq!(
        fs::read_to_string(log_path(&store, "later")).unwrap(),
        newer
    );
}

#[test]
fn a_file_that_a_damaged_or_newer_session_names_stays() {
    let scratch = Scratch::new();
    let (store, _) = two(&scratch);
    let named = files::digest(FIRST).to_string();
    let other = log_path(&store, "other");
    for text in [
        format!("not a log at all \"{named}\""),
        header(99, "other") + &line(1, Some(0), "view", &format!(r#"{{"of":"{named}"}}"#)),
    ] {
        fs::write(&other, text).unwrap();
        let shown = version(&store, "bay");
        store.delete("bay", shown).unwrap();
        assert!(store.blobs_dir().join(&named).is_file());
        session(&store, "bay", &[FIRST, SHARED], b"low", b"slack");
    }
    // The name inside a longer run of digits is no name.
    fs::write(&other, format!("\"{named}0\"")).unwrap();
    store.delete("bay", version(&store, "bay")).unwrap();
    assert!(!store.blobs_dir().join(&named).exists());
}

/// Stops before each change on disk in turn, as a process that is killed
/// there. The session is then whole or gone, and the next call to
/// `finish_deletions` clears the rest.
#[test]
fn a_deletion_that_dies_on_the_way_is_whole_or_finished_later() {
    let (mut whole, mut gone) = (0, 0);
    for stop in 0.. {
        let scratch = Scratch::new();
        let (store, alone) = two(&scratch);
        let both = kept(&scratch);
        let mut step = 0;
        let died = store
            .delete_step_by_step("bay", version(&store, "bay"), &mut || {
                step += 1;
                (step <= stop)
                    .then_some(())
                    .ok_or_else(|| std::io::Error::other("killed"))
            })
            .is_err_and(|error| error.to_string().ends_with("killed"));
        let listed = store.sessions("/work/project", 9).unwrap().sessions;
        let after = kept(&scratch);
        for (path, bytes) in &alone {
            assert_eq!(after.get(path), Some(bytes), "{stop}: {path:?}");
        }
        if listed.len() == 2 {
            whole += 1;
            for (path, bytes) in &both {
                assert_eq!(after.get(path), Some(bytes), "{stop}: {path:?}");
            }
            store.finish_deletions().unwrap();
            assert_eq!(kept(&scratch), both, "{stop}");
        } else {
            gone += 1;
            assert_eq!(listed[0].id, "reef");
            store.finish_deletions().unwrap();
            assert_eq!(kept(&scratch), alone, "{stop}");
        }
        if !died {
            break;
        }
    }
    assert!(whole == 1 && gone >= 5, "{whole} whole, {gone} gone");
}

#[test]
fn a_deletion_waits_for_a_file_that_is_being_kept() {
    let scratch = Scratch::new();
    let (store, _) = two(&scratch);
    let (_, mut reef) = store.open("reef").unwrap();
    let shown = version(&store, "bay");
    let digest = files::digest(FIRST);
    let keep = store.keep().unwrap();
    // It is there already, so nothing is written.
    keep.put(digest, FIRST).unwrap();
    let deleting = std::thread::spawn({
        let store = store.clone();
        move || store.delete("bay", shown)
    });
    std::thread::sleep(Duration::from_millis(50));
    assert!(store.blobs_dir().join(digest.to_string()).is_file());
    reef.prompt_with_pictures("And this?", "", &[], None, &[picture(FIRST)])
        .unwrap();
    drop(keep);
    deleting.join().unwrap().unwrap();
    assert_eq!(store.get_blob(digest).unwrap(), Some(FIRST.to_vec()));
}

#[cfg(unix)]
#[test]
fn a_link_is_never_followed_out_of_the_store() {
    let scratch = Scratch::new();
    let (store, _) = two(&scratch);
    let project = scratch.0.join("project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("out-1"), "mine").unwrap();
    let outputs = store.dir().join("bay.outputs");
    fs::remove_dir_all(&outputs).unwrap();
    std::os::unix::fs::symlink(&project, &outputs).unwrap();
    let left = store.delete("bay", version(&store, "bay")).unwrap_err();
    assert!(matches!(left, Error::Unfinished(_)), "{left}");
    assert_eq!(fs::read(project.join("out-1")).unwrap(), b"mine");
    assert!(!log_path(&store, "bay").exists());

    // Once the link is gone, the next deletion clears up.
    fs::remove_file(&outputs).unwrap();
    store.finish_deletions().unwrap();
    let names = |path: &PathBuf| path.to_string_lossy().contains("bay.");
    assert!(!files_in(store.dir()).keys().any(names));

    // The folder of kept files could be a link as well.
    session(&store, "bay", &[FIRST], b"low", b"slack");
    let moved = scratch.0.join("moved");
    fs::rename(store.blobs_dir(), &moved).unwrap();
    std::os::unix::fs::symlink(&moved, store.blobs_dir()).unwrap();
    let count = files_in(&moved).len();
    let left = store.delete("bay", version(&store, "bay")).unwrap_err();
    assert!(matches!(left, Error::Unfinished(_)), "{left}");
    assert_eq!(files_in(&moved).len(), count);
}
