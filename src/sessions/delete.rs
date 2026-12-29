//! `axio sessions delete`: shows what goes, and deletes exactly what it
//! showed once the token from there comes back.

use std::path::Path;

use axio_runtime::files::Digest;
use axio_runtime::session::{Contents, Error, Store};
use serde_json::json;

use super::{Flags, one_line, output_redactor, turns, write_stdout};
use crate::redact::Redactor;
use crate::{report, session};

pub(super) const UNSUPPORTED: &str = "Unsupported arguments for axio sessions delete. Run axio \
                                      sessions delete --help for its options.";
/// The most files named before the rest is only counted.
const FILES: usize = 20;

pub(super) fn main(store: &Store, workspace: &str, flags: Flags) -> u8 {
    let Flags {
        search: None,
        search_in: None,
        search_stdin: false,
        select_stdin: false,
        page: None,
        snapshot,
        with_recall: false,
        limit: None,
        offset: None,
        json,
        id,
        latest: false,
        full: false,
        output: None,
    } = flags
    else {
        return report(2, &crate::launcher::hint(UNSUPPORTED));
    };
    let Some(id) = id else {
        return report(2, "Name the session to delete by its id.");
    };
    let redactor = match output_redactor() {
        Ok(redactor) => redactor,
        Err(message) => return report(1, &message),
    };
    // Only the whole id counts, as part of it could mean another session.
    if store.workspace(&id).is_none_or(|found| found != workspace) {
        let id = redactor.redact(&one_line(&id));
        return report(2, &format!("No session {id} in this folder."));
    }
    let Some(token) = snapshot else {
        return match store.contents(&id) {
            Ok(contents) => show(&id, workspace, &contents, json, &redactor),
            Err(error) => failed(error),
        };
    };
    let Some(version) = Digest::parse(&token) else {
        return report(2, "That is not a snapshot token of axio sessions delete.");
    };
    let left = match store.delete(&id, version) {
        Ok(()) => None,
        Err(Error::Unfinished(error)) => Some(error.to_string()),
        Err(error) => return failed(error),
    };
    if json {
        return write_stdout(&format!(
            "{}\n",
            json!({"id": id, "deleted": true, "left": left})
        ));
    }
    match left {
        None => write_stdout(&format!("Deleted {id}.\n")),
        Some(error) => report(
            1,
            &format!(
                "The session is deleted, but some of its files are still there: {error}. Axio \
                 tries again when you next use it."
            ),
        ),
    }
}

fn failed(error: Error) -> u8 {
    report(
        1,
        &match error {
            Error::Locked => {
                "The session is in use, so nothing was deleted. Close it or stop its turn first."
                    .into()
            }
            Error::Changed => "The session changed since you looked at it, so nothing was \
                               deleted. Look again without --snapshot."
                .into(),
            Error::ReadOnly { .. } => "A newer version of Axio wrote this session, so nothing \
                                       was deleted. Delete it with that version."
                .into(),
            error => format!("Could not delete the session: {error}."),
        },
    )
}

fn show(id: &str, workspace: &str, contents: &Contents, json: bool, redactor: &Redactor) -> u8 {
    let files: Vec<_> = contents
        .changed
        .iter()
        .take(FILES)
        .map(|path| redactor.redact(&session::display_path(Path::new(workspace), path)))
        .collect();
    let more = contents.changed.len() - files.len();
    let first = contents.first.as_deref().map(|text| redactor.redact(text));
    if json {
        return write_stdout(&format!(
            "{}\n",
            json!({
                "id": id,
                "snapshot": contents.version.to_string(),
                "first": first,
                "turns": contents.turns,
                "pictures": contents.pictures,
                "files": files,
                "more": more,
                "outputs": contents.outputs,
                "damaged": contents.damaged,
            })
        ));
    }
    let mut out = format!(
        "{id} · {} · {}\n",
        turns(contents.turns, contents.damaged),
        first.as_deref().map_or("(no prompt)".into(), one_line)
    );
    let mut also = Vec::new();
    match contents.pictures {
        0 => {}
        1 => also.push("1 picture".to_owned()),
        n => also.push(format!("{n} pictures")),
    }
    if contents.outputs {
        also.push("its saved command output".into());
    }
    if !also.is_empty() {
        out += &format!("This also deletes {}.\n", also.join(" and "));
    }
    if !files.is_empty() {
        out += "Your files stay as they are, but Axio can't undo its changes to these any more:\n";
        for file in &files {
            out += &format!("  {}\n", one_line(file));
        }
        if more > 0 {
            out += &format!("  and {more} more\n");
        }
    }
    out += &format!(
        "Nothing is deleted yet, and a deleted session can't be brought back. To go ahead, \
         run:\n  axio sessions delete {id} --snapshot {}\n",
        contents.version
    );
    write_stdout(&out)
}
