//! Private Desktop pipe. The UI supplies a version, never a path to restore.
use super::{Files, Store, Value, desktop, files, io, json};
use crate::review_text::visible;
use axio_runtime::session::{Log, TurnChanges, UndoRecord};
use std::io::{IsTerminal, Read, Write};
use std::path::Path;

const LIMIT: usize = 32 * 1024;

fn latest(log: &Log) -> Option<TurnChanges> {
    let branch = log.branch();
    let turn = branch.prompts.last()?.seq;
    let edits = branch.changes.into_iter().find(|t| t.turn == turn)?;
    (branch.unknown == 0 && !edits.files.is_empty()).then_some(edits)
}

pub(super) fn receipt(store: &Store, id: &str, seq: u64) -> Option<String> {
    let (log, version) = store.snapshot(id).ok()?;
    (latest(&log)?.turn == seq).then(|| version.to_string())
}

fn relative<'a>(project: &Files, path: &'a Path) -> Option<&'a str> {
    let name = path.strip_prefix(project.root()).ok()?.to_str()?;
    if !desktop::local(project, name) || path.as_os_str() != project.root().join(name).as_os_str() {
        return None;
    }
    Some(name)
}

fn text(store: &Store, key: files::Digest) -> Option<String> {
    String::from_utf8(store.get_blob(key).ok()??).ok()
}

fn review(
    store: &Store,
    project: &Files,
    log: &Log,
    version: &str,
) -> Option<(Value, files::UndoPlan)> {
    if Path::new(&log.header.workspace) != project.root() {
        return None;
    }
    let changes = latest(log)?;
    if changes.files.len() > 32 {
        return None;
    }
    // Check every parent before the undo inspector reads any recorded path.
    for file in &changes.files {
        relative(project, &file.path)?;
    }
    let plan = files::inspect_undo(store, &changes);
    let mut files = Vec::new();
    let mut left = LIMIT;
    for item in &plan.items {
        let path = relative(project, &item.path)?;
        let before = match item.before {
            Some(key) => text(store, key)?,
            None => String::new(),
        };
        let after = text(store, item.after)?;
        let bom = '\u{feff}';
        if before.starts_with(bom) != after.starts_with(bom) {
            return None;
        }
        let diff = if item.before.is_none() && after.is_empty() {
            "Create empty file".into()
        } else {
            desktop::hunk(files::ReviewDiff::between(
                path,
                before.strip_prefix(bom).unwrap_or(&before),
                after.strip_prefix(bom).unwrap_or(&after),
            ))
        };
        left = left.checked_sub(path.len() + diff.len())?;
        if !visible(&diff, true) {
            return None;
        }
        files.push(
            json!({"path":path,"created":item.before.is_none(),"diff":diff,
            "ready":item.status == files::UndoStatus::Ready}),
        );
    }
    let confirm = (!plan.has_conflicts() && !plan.command_incomplete).then(|| {
        files::digest(json!(["restore", version, files]).to_string().as_bytes()).to_string()
    });
    Some((json!({"files":files, "confirm":confirm}), plan))
}

fn request(args: &[String]) -> Option<Value> {
    let (id, receipt, answer) = match args {
        [op, id, receipt] if op == "review" => (id, receipt, None),
        [op, id, receipt, yes] if op == "restore" => (id, receipt, Some(yes)),
        _ => return None,
    };
    let store = Store::locate().ok()?;
    let project = Files::new(".").ok()?;
    if store.locked(id) {
        return None;
    }
    let (log, version) = store.snapshot(id).ok()?;
    if version.to_string() != *receipt {
        return None;
    }
    let Some(answer) = answer else {
        return Some(review(&store, &project, &log, receipt)?.0);
    };
    // Rebuild the entire preview under the writer lock, including on-disk checks.
    let (locked, mut writer) = store.open_snapshot(id, version).ok()?;
    let (preview, plan) = review(&store, &project, &locked, receipt)?;
    if preview["confirm"].as_str()? != answer {
        return None;
    }
    let outcome = files::apply_undo(&store, &plan, files::UndoChoice::All).ok()?;
    let count = outcome.restored.len();
    let kept = outcome.kept.len();
    let failed = outcome.errors.len();
    let recorded = count > 0
        && writer
            .undo(&UndoRecord {
                turn: plan.turn,
                restored: outcome.restored,
                kept: outcome.kept,
            })
            .and_then(|_| writer.commit())
            .is_ok();
    if recorded && count == plan.items.len() {
        Some(json!({"restored":count}))
    } else {
        Some(json!({"restored":count,"kept":kept,"failed":failed,"recorded":recorded}))
    }
}

pub(crate) fn main() -> u8 {
    let mut input = Vec::new();
    if io::stdin().is_terminal()
        || io::stdout().is_terminal()
        || io::stdin().take(513).read_to_end(&mut input).is_err()
        || input.len() > 512
    {
        return 2;
    }
    let Ok(args) = serde_json::from_slice::<Vec<String>>(&input) else {
        return 2;
    };
    let Some(reply) = request(&args) else {
        return 1;
    };
    if writeln!(io::stdout().lock(), "{reply}").is_err() || reply.get("recorded").is_some() {
        return 1;
    }
    0
}
