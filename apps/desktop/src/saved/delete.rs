//! Deleting one saved chat for good. The bundled CLI first says what goes and
//! deletes nothing. It then deletes only the state it described.

use super::{base, run, selected, valid};
use crate::drafts::fingerprint;
use serde_json::Value;
use std::io::ErrorKind;
use std::path::Path;

const BYTES: usize = 256 * 1024;
/// The most files the CLI names before it only counts the rest.
const NAMED: usize = 20;
const SHOWN: usize = 5;
const BAD: &str = "Axio could not tell what this chat holds. Nothing was deleted.";

/// What goes with a chat.
#[derive(Debug, PartialEq)]
pub struct Contents {
    snapshot: String,
    turns: u64,
    pictures: u64,
    // Files in which Axio can still undo what this chat changed.
    files: Vec<String>,
    more: u64,
    outputs: bool,
    damaged: bool,
}

/// What Axio Desktop holds of a chat that was never sent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Unsent {
    pub draft: bool,
    pub queued: usize,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Whether all of its files are gone too. Axio removes the rest later.
    Deleted { all: bool },
    /// The chat is as it was, and why.
    Kept(&'static str),
}

/// Whether the file `sessions/ID.extension` is not there.
fn missing(data: &Path, id: &str, extension: &str) -> bool {
    let sessions = data.join(axio_protocol::folder::SESSIONS);
    let file = sessions.join(format!("{id}.{extension}"));
    let found = file.symlink_metadata();
    sessions.is_dir() && found.is_err_and(|e| e.kind() == ErrorKind::NotFound)
}

/// What the chat holds, or `None` if it was already deleted elsewhere.
pub fn contents(
    exe: &Path,
    data: &Path,
    root: &Path,
    id: &str,
) -> Result<Option<Contents>, &'static str> {
    if !valid(id) {
        return Err(BAD);
    }
    let answer = run(
        base(exe, root),
        &["sessions", "delete", id, "--json"],
        BYTES,
        None,
        None,
    );
    match answer {
        Ok(out) => serde_json::from_str(&out)
            .ok()
            .and_then(|doc| read(&doc, id))
            .map(Some)
            .ok_or(BAD),
        Err(_) if missing(data, id, "jsonl") => Ok(None),
        Err(_) => Err(state(exe, root, id).and_then(refused).unwrap_or(BAD)),
    }
}

fn read(doc: &Value, id: &str) -> Option<Contents> {
    let files = doc["files"].as_array().filter(|f| f.len() <= NAMED)?;
    let files = files.iter().map(|name| {
        let name = name.as_str()?;
        crate::agent::review_text::visible(name, false).then(|| name.to_owned())
    });
    let snapshot = doc["snapshot"].as_str()?;
    let digest = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    };
    (doc["id"] == id && digest(snapshot)).then_some(())?;
    Some(Contents {
        snapshot: snapshot.into(),
        turns: doc["turns"].as_u64()?,
        pictures: doc["pictures"].as_u64()?,
        files: files.collect::<Option<_>>()?,
        more: doc["more"].as_u64()?,
        outputs: doc["outputs"].as_bool()?,
        damaged: doc["damaged"].as_bool()?,
    })
}

/// The chat's state in the list of saved chats. The CLI says why it refused
/// only to a person.
fn state(exe: &Path, root: &Path, id: &str) -> Option<&'static str> {
    let rows = selected(exe, root, &[fingerprint(id.as_bytes())]).ok()?;
    rows.first().map(|row| row.state)
}

fn refused(state: &str) -> Option<&'static str> {
    match state {
        "in_use" => Some(
            "This chat is in use in another window or a terminal. Close it there first. Nothing was deleted.",
        ),
        "newer_format" => Some(
            "A newer version of Axio wrote this chat, so only that version can delete it. Nothing was deleted.",
        ),
        _ => None,
    }
}

/// Deletes the chat if it is still as `contents` describes it.
pub fn delete(exe: &Path, data: &Path, root: &Path, id: &str, contents: &Contents) -> Outcome {
    let args = [
        "sessions",
        "delete",
        id,
        "--json",
        "--snapshot",
        &contents.snapshot,
    ];
    let answer = run(base(exe, root), &args, BYTES, None, None).ok();
    if let Some(doc) = answer.and_then(|out| serde_json::from_str::<Value>(&out).ok())
        && doc["id"] == id
        && doc["deleted"] == true
    {
        return Outcome::Deleted {
            all: doc["left"].is_null(),
        };
    }
    // An answer can get lost, but a deletion begins by renaming this file.
    if missing(data, id, "jsonl") {
        return Outcome::Deleted {
            all: missing(data, id, "deleting"),
        };
    }
    Outcome::Kept(match state(exe, root, id) {
        Some("ready") => "This chat changed after you were asked. Nothing was deleted.",
        state => state
            .and_then(refused)
            .unwrap_or("Axio could not delete this chat. Nothing was deleted."),
    })
}

/// Has the CLI remove what is left of deletions that were cut off, if there
/// are any. It does that before every command on sessions.
pub fn finish(exe: &Path, data: &Path) {
    let left = std::fs::read_dir(data.join(axio_protocol::folder::SESSIONS));
    let mut names = left.into_iter().flatten().flatten().map(|e| e.file_name());
    if names.any(|name| Path::new(&name).extension() == Some("deleting".as_ref())) {
        let _ = selected(exe, data, &[fingerprint(b"")]);
    }
}

fn count(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub(crate) fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// The text of the question, below its title.
pub fn question(contents: Option<&Contents>, unsent: Unsent) -> String {
    let mut parts = Vec::new();
    if let Some(contents) = contents {
        let mut goes = vec![count(contents.turns, "turn", "turns")];
        if contents.pictures > 0 {
            goes.push(count(contents.pictures, "picture", "pictures"));
        }
        if contents.outputs {
            goes.push("saved command output".into());
        }
        parts.push(format!(
            "This deletes {} from this computer. This can’t be undone.",
            list(&goes)
        ));
        if contents.damaged {
            parts.push("The chat is damaged, so it may hold more than this.".into());
        }
    } else {
        parts.push(
            "This chat was already deleted outside this window. This also removes what is left of it here. This can’t be undone."
                .into(),
        );
    }
    let queued = count(
        unsent.queued as u64,
        "queued follow-up",
        "queued follow-ups",
    );
    match (unsent.draft, unsent.queued) {
        (false, 0) => {}
        (true, 0) => parts.push("Your unsent message goes too.".into()),
        (true, _) => parts.push(format!("Your unsent message and {queued} go too.")),
        (false, 1) => parts.push(format!("{queued} goes too.")),
        (false, _) => parts.push(format!("{queued} go too.")),
    }
    let (named, more) = contents.map_or((&[][..], 0), |c| (&c.files[..], c.more));
    let mut files: Vec<_> = named.iter().take(SHOWN).cloned().collect();
    let more = more + (named.len() - files.len()) as u64;
    if more > 0 {
        files.push(count(more, "more file", "more files"));
    }
    parts.push(if files.is_empty() {
        "Your project files stay as they are.".into()
    } else {
        format!(
            "Your project files stay as they are, but Axio can no longer undo what this chat changed in {}.",
            list(&files)
        )
    });
    parts.push("The AI provider may still have a copy of this chat.".into());
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reef() -> Contents {
        Contents {
            snapshot: "a".repeat(64),
            turns: 3,
            pictures: 2,
            files: vec!["src/tide.rs".into(), "notes.md".into()],
            more: 0,
            outputs: true,
            damaged: false,
        }
    }

    #[test]
    fn the_question_names_all_that_is_lost_and_what_stays() {
        assert_eq!(
            question(
                Some(&reef()),
                Unsent {
                    draft: true,
                    queued: 2
                }
            ),
            "This deletes 3 turns, 2 pictures and saved command output from this computer. \
             This can’t be undone.\n\n\
             Your unsent message and 2 queued follow-ups go too.\n\n\
             Your project files stay as they are, but Axio can no longer undo what this chat \
             changed in src/tide.rs and notes.md.\n\n\
             The AI provider may still have a copy of this chat."
        );
        let plain = Contents {
            turns: 1,
            pictures: 0,
            files: vec![],
            outputs: false,
            ..reef()
        };
        assert_eq!(
            question(Some(&plain), Unsent::default()),
            "This deletes 1 turn from this computer. This can’t be undone.\n\n\
             Your project files stay as they are.\n\n\
             The AI provider may still have a copy of this chat."
        );
        let queued = Unsent {
            draft: false,
            queued: 1,
        };
        assert!(question(Some(&plain), queued).contains("\n\n1 queued follow-up goes too.\n\n"));
        assert_eq!(
            question(None, queued),
            "This chat was already deleted outside this window. This also removes what is left \
             of it here. This can’t be undone.\n\n1 queued follow-up goes too.\n\n\
             Your project files stay as they are.\n\n\
             The AI provider may still have a copy of this chat."
        );
        let one = Contents {
            pictures: 1,
            damaged: true,
            ..plain
        };
        let text = question(Some(&one), Unsent::default());
        assert!(text.contains("deletes 1 turn and 1 picture from"));
        assert!(text.contains("The chat is damaged, so it may hold more than this."));
    }

    #[test]
    fn a_long_list_of_files_is_counted() {
        let many = Contents {
            files: (0..20).map(|n| format!("{n}.rs")).collect(),
            more: 4,
            ..reef()
        };
        let text = question(Some(&many), Unsent::default());
        assert!(text.contains("changed in 0.rs, 1.rs, 2.rs, 3.rs, 4.rs and 19 more files."));
        let next = Contents {
            files: (0..6).map(|n| format!("{n}.rs")).collect(),
            ..reef()
        };
        let text = question(Some(&next), Unsent::default());
        assert!(text.contains("4.rs and 1 more file."), "{text}");
    }

    #[cfg(unix)]
    mod scripts {
        use super::*;
        use crate::project::fixture;
        use std::os::unix::fs::PermissionsExt;

        const ID: &str = "0199-reef";

        /// A stand-in CLI. It answers with the files `show`, `delete` and
        /// `list`, and fails without the one it needs.
        fn fake(dir: &Path) -> std::path::PathBuf {
            let exe = dir.join("fake-axio");
            let script = format!(
                "#!/bin/sh\ncd '{}'\necho \"$*\" >> args.log\n\
                 case \"$*\" in *--snapshot*) exec cat delete;; *delete*) exec cat show;; esac\n\
                 cat >/dev/null\nexec cat list\n",
                dir.display()
            );
            std::fs::write(&exe, script).unwrap();
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
            exe
        }

        fn shown() -> Value {
            serde_json::json!({
                "id": ID, "snapshot": "a".repeat(64), "first": "Fix the tide", "turns": 3,
                "pictures": 2, "files": ["src/tide.rs", "notes.md"], "more": 0,
                "outputs": true, "damaged": false,
            })
        }

        /// The session's file in the data folder, which the stand-in leaves alone.
        fn log(dir: &Path) -> std::path::PathBuf {
            std::fs::create_dir_all(dir.join("sessions")).unwrap();
            let log = dir.join(format!("sessions/{ID}.jsonl"));
            std::fs::write(&log, "").unwrap();
            log
        }

        fn listed(state: &str) -> String {
            format!(r#"{{"first":"Fix the tide","id":"{ID}","state":"{state}","turns":3}}"#)
        }

        #[test]
        fn a_chat_goes_only_as_it_was_described() {
            let dir = fixture();
            let exe = fake(&dir);
            std::fs::write(dir.join("show"), shown().to_string()).unwrap();
            let contents = contents(&exe, &dir, &dir, ID).unwrap().unwrap();
            assert_eq!(contents, reef());
            for (left, all) in [("null", true), ("\"no space\"", false)] {
                let answer = format!(r#"{{"id":"{ID}","deleted":true,"left":{left}}}"#);
                std::fs::write(dir.join("delete"), answer).unwrap();
                let outcome = delete(&exe, &dir, &dir, ID, &contents);
                assert_eq!(outcome, Outcome::Deleted { all });
            }
            let show = format!("sessions delete {ID} --json");
            let go = format!("{show} --snapshot {}", contents.snapshot);
            let said = std::fs::read_to_string(dir.join("args.log")).unwrap();
            assert_eq!(said.lines().collect::<Vec<_>>(), [&show, &go, &go]);
        }

        #[test]
        fn an_answer_that_is_not_understood_deletes_nothing() {
            let dir = fixture();
            let exe = fake(&dir);
            std::fs::write(dir.join("list"), listed("ready")).unwrap();
            for (field, value) in [
                ("id", "other".into()),
                ("snapshot", "a".repeat(63).into()),
                ("snapshot", "A".repeat(64).into()),
                ("turns", "3".into()),
                ("pictures", (-1).into()),
                ("files", "src/tide.rs".into()),
                ("files", vec!["x"; NAMED + 1].into()),
                ("files", vec!["two\nlines"].into()),
                ("more", Value::Null),
                ("outputs", 1.into()),
                ("damaged", Value::Null),
            ] {
                let mut doc = shown();
                doc[field] = value;
                std::fs::write(dir.join("show"), doc.to_string()).unwrap();
                assert_eq!(contents(&exe, &dir, &dir, ID), Err(BAD), "{doc}");
            }
            assert!(contents(&exe, &dir, &dir, "--latest").is_err());
            let said = std::fs::read_to_string(dir.join("args.log")).unwrap();
            assert!(!said.contains("--latest") && !said.contains("--snapshot"));
        }

        #[test]
        fn a_deletion_that_was_cut_off_is_finished_without_opening_a_project() {
            let dir = fixture();
            let exe = fake(&dir);
            std::fs::write(dir.join("list"), "").unwrap();
            finish(&exe, &dir);
            std::fs::create_dir(dir.join("sessions")).unwrap();
            std::fs::write(dir.join("sessions/reef.jsonl"), "").unwrap();
            finish(&exe, &dir);
            assert!(!dir.join("args.log").exists(), "asked for nothing");
            std::fs::write(dir.join("sessions/bay.deleting"), "").unwrap();
            finish(&exe, &dir);
            let said = std::fs::read_to_string(dir.join("args.log")).unwrap();
            assert!(said.starts_with("sessions ") && !said.contains("delete"));
        }

        /// The CLI says why only to a person, so the list of chats does.
        #[test]
        fn a_refusal_says_why_the_chat_is_still_there() {
            let dir = fixture();
            let exe = fake(&dir);
            log(&dir);
            for (state, words) in [
                ("ready", "changed"),
                ("in_use", "in use"),
                ("newer_format", "newer version"),
                ("unreadable", "could not delete"),
            ] {
                std::fs::write(dir.join("list"), listed(state)).unwrap();
                let Outcome::Kept(why) = delete(&exe, &dir, &dir, ID, &reef()) else {
                    panic!("{state} counts as deleted");
                };
                assert!(
                    why.contains(words) && why.ends_with("othing was deleted."),
                    "{why}"
                );
            }
            for (state, words) in [("in_use", "in use"), ("ready", "could not tell")] {
                std::fs::write(dir.join("list"), listed(state)).unwrap();
                let why = contents(&exe, &dir, &dir, ID).unwrap_err();
                assert!(why.contains(words), "{why}");
            }
        }

        /// The process can be cut off after the chat went, or its answer lost.
        /// Its file settles that, even if no list can be read.
        #[test]
        fn a_lost_answer_is_settled_by_the_file_of_the_chat() {
            let dir = fixture();
            let exe = fake(&dir);
            let log = log(&dir);
            for answer in [None, Some("{"), Some("{}")] {
                if let Some(answer) = answer {
                    std::fs::write(dir.join("delete"), answer).unwrap();
                }
                let Outcome::Kept(why) = delete(&exe, &dir, &dir, ID, &reef()) else {
                    panic!("{answer:?}: deleted with its file still there");
                };
                assert!(why.ends_with("Nothing was deleted."), "{why}");
            }
            let left = log.with_extension("deleting");
            std::fs::rename(&log, &left).unwrap();
            let outcome = || delete(&exe, &dir, &dir, ID, &reef());
            assert_eq!(outcome(), Outcome::Deleted { all: false });
            std::fs::remove_file(left).unwrap();
            assert_eq!(outcome(), Outcome::Deleted { all: true });
            // Without the folder, as on a disk that is gone, nothing is known.
            std::fs::remove_dir(dir.join("sessions")).unwrap();
            assert!(matches!(outcome(), Outcome::Kept(_)));
            assert!(contents(&exe, &dir, &dir, ID).is_err());
        }

        #[test]
        fn a_chat_that_was_deleted_elsewhere_holds_nothing_any_more() {
            let dir = fixture();
            let exe = fake(&dir);
            std::fs::remove_file(log(&dir)).unwrap();
            assert_eq!(contents(&exe, &dir, &dir, ID), Ok(None));
        }
    }
}
