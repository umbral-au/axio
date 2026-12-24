//! The questions of a single Desktop turn and their answers, on a private
//! pipe or in the turn's own folder. Model text, tool output and the prompt
//! are data, never input to the decision reader.
use super::*;
use crate::redact::Redactor;
use std::io::{BufRead, Read};
use std::path::Component;
use std::{process, thread};

/// How long a turn asked to stop may take before its process ends anyway.
/// It is longer than commands and the result may take together, since
/// nothing else ends the engine once Desktop has gone.
const STOP_LIMIT: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 5000 });

/// The longest answer. Escaping can double its note.
const ANSWER_LIMIT: usize = 2 * NOTE_LIMIT + 128;

/// Takes over the folder of the turn `id` and treats the end of the user's
/// session as a request to stop.
pub(super) fn open(places: &Places, id: &str) -> io::Result<Arc<Folder>> {
    let data = places
        .data
        .as_deref()
        .ok_or_else(|| io::Error::other("there is no data folder"))?;
    let folder = Folder::open(data, id)?;
    #[cfg(unix)]
    crate::end_as_interrupt()?;
    Ok(Arc::new(folder))
}

/// Stops the turn once its folder asks for that.
pub(super) fn watch(folder: &Arc<Folder>, stop: axio_core::Cancel) -> io::Result<()> {
    let folder = folder.clone();
    thread::Builder::new()
        .name("axio-stop".into())
        .spawn(move || {
            while !folder.stopping() {
                thread::sleep(runs::POLL);
            }
            stop.request();
            thread::sleep(STOP_LIMIT);
            process::exit(130);
        })
        .map(drop)
}

/// Waits for the answer to `request`, however long it takes. Only the
/// answer itself or the end of the turn ends the wait.
fn answered(folder: &Folder, token: &StopToken, request: u64, limit: usize) -> Option<Vec<u8>> {
    loop {
        // A turn that has stopped admits no answer.
        drop(token.register(|| {}).ok()?);
        match folder.answer(request, limit) {
            Ok(None) => thread::sleep(runs::POLL),
            Ok(answer) => return answer,
            Err(_) => return None,
        }
    }
}

fn line(token: &StopToken, limit: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    stdio::input(token)
        .take(limit as u64 + 1)
        .read_until(b'\n', &mut bytes)
        .ok()?;
    Some(bytes)
}

fn frame(bytes: Vec<u8>, limit: usize) -> Option<(Value, Vec<u8>)> {
    if bytes.len() > limit || !bytes.ends_with(b"\n") {
        return None;
    }
    Some((serde_json::from_slice(&bytes).ok()?, bytes))
}

// Parsing keeps only the last of two equal keys. A repeated key or an escaped
// spelling makes the frame longer than its value written out again.
fn exact(value: &Value, bytes: &[u8]) -> bool {
    let (mut quoted, mut escaped) = (false, false);
    let size = bytes
        .iter()
        .filter(|&&byte| {
            let inside = quoted;
            if escaped {
                escaped = false;
            } else if byte == b'"' {
                quoted = !quoted;
            } else {
                escaped = quoted && byte == b'\\';
            }
            inside || !byte.is_ascii_whitespace()
        })
        .count();
    size == value.to_string().len()
}

/// Reads the answer to `request`: an approval, or a decline as the reason
/// for it. Anything else, such as a note with an approval, is no answer.
fn decision(host: &Host<'_>, request: u64) -> Option<Result<(), String>> {
    let bytes = match &host.folder {
        Some(folder) => answered(folder, host.out.token, request, ANSWER_LIMIT),
        None => line(host.out.token, ANSWER_LIMIT),
    }?;
    let (reply, bytes) = frame(bytes, ANSWER_LIMIT)?;
    if !exact(&reply, &bytes) {
        return None;
    }
    if reply == json!({"request":request,"allow":true}) {
        return Some(Ok(()));
    }
    if reply == json!({"request":request,"allow":false}) {
        return Some(Err(DECLINED.into()));
    }
    let text = reply["note"].as_str()?;
    (reply == json!({"request":request,"allow":false,"note":text})
        && note(text)
        && Redactor::new(None).redact(text) == text)
        .then(|| Err(format!("{NOTED}{}", reply["note"])))
}

pub(super) fn prompt(token: &StopToken) -> Result<String, (u8, &'static str)> {
    let limit = crate::MAX_PROMPT * 6 + 3;
    match line(token, limit).and_then(|bytes| frame(bytes, limit)) {
        Some((Value::String(prompt), _)) => check_prompt(prompt),
        _ => Err((2, "Expected a Desktop prompt.")),
    }
}

fn deny(reason: &str) -> Verdict {
    Verdict {
        decision: Decision::Deny,
        reason: reason.into(),
    }
}

pub(super) use crate::review_text::{DECLINED, NOTED};
use crate::review_text::{NOTE_LIMIT, note, visible};

pub(super) fn local(files: &Files, raw: &str) -> bool {
    let path = Path::new(raw);
    visible(raw,false) && raw.len() <= 512 &&
    path.components().all(|part| matches!(part, Component::Normal(name) if !name.to_string_lossy().starts_with('.')))
        && files.locate(raw).is_ok_and(|resolved| files.root().join(path) == resolved)
}

// The hunk normalizes line breaks for display. Retain changes a reader
// otherwise could not distinguish, including the last trailing newline.
pub(super) fn hunk(diff: files::ReviewDiff) -> String {
    use files::LineEnding::*;
    let mut rows = diff.text.split_inclusive('\n');
    let mut shown: String = rows.by_ref().take(3).collect();
    for (row, ending) in rows.zip(diff.endings) {
        shown.push_str(row);
        match ending {
            Lf => {}
            Crlf => shown.push_str("\\ CRLF\n"),
            Cr => shown.push_str("\\ CR\n"),
            Missing => shown.push_str("\\ No newline at end of file\n"),
        }
    }
    shown
}

pub(super) fn review(
    host: &mut Host<'_>,
    files: &Files,
    name: &str,
    arguments: &str,
    call_id: &str,
    verdict: Verdict,
) -> Result<Verdict, Stop> {
    let Some(last) = host.review else {
        return Ok(verdict);
    };
    if verdict.decision == Decision::Deny
        || !matches!(
            name,
            shell::NAME | files::WRITE | files::EDIT | background::NAME
        )
    {
        return Ok(verdict);
    }
    let args: Value = serde_json::from_str(arguments).unwrap_or_default();
    let path = args["path"].as_str().unwrap_or_default();
    let (target, text, before) = match name {
        background::NAME => return Ok(deny("Desktop does not control background processes")),
        shell::NAME => {
            let line = args["command"].as_str().unwrap_or_default();
            if !visible(line, false)
                || line.len() > 4096
                || !(args["background"].is_null() || args["background"] == false)
            {
                return Ok(deny(
                    "Desktop requires a visible, single-line foreground command",
                ));
            }
            ("", line.to_owned(), None)
        }
        files::WRITE | files::EDIT => {
            if !local(files, path) {
                return Ok(deny(
                    "Desktop requires a visible project-relative file path",
                ));
            }
            let Some(Ok((preview, diff))) = files.review_preview(name, arguments) else {
                return Ok(deny(
                    "Cannot preview this file change. Read the current file before editing it",
                ));
            };
            let text = diff.map_or_else(
                || {
                    if preview.before.is_none() {
                        "Create empty file".into()
                    } else {
                        "No content change".into()
                    }
                },
                hunk,
            );
            if text.len() > 32768 || !visible(&text, true) {
                return Ok(deny("This diff cannot be reviewed in full in Desktop"));
            }
            (path, text, Some(preview))
        }
        _ => return Ok(verdict),
    };
    let request = last + 1;
    host.review = Some(request);
    host.replied().map_err(|_| Stop::Output)?;
    let mut event = json!({"type":"desktop.review", "request":request, "call_id":call_id,
        "tool":name,"path":target,"preview":text});
    // Settled before the question is asked. One that Desktop could have put
    // to the user waits for its answer, even if Desktop then goes away.
    let alone = host
        .folder
        .as_ref()
        .is_some_and(|folder| folder.mode() == runs::Mode::Alone && !folder.attended());
    if alone {
        event["allowed"] = true.into();
    } else if let Some(folder) = &host.folder
        && !matches!(folder.answer(request, ANSWER_LIMIT), Ok(None))
    {
        // Nobody can have answered a question that was not asked.
        return Err(Stop::Input);
    }
    host.out.line(&event).map_err(|_| Stop::Output)?;
    if !alone && let Err(reason) = decision(host, request).ok_or(Stop::Input)? {
        return Ok(deny(&reason));
    }
    if let Some(expected) = before
        && (!local(files, path)
            || !matches!(files.preview(name, arguments), Some(Ok(current)) if current == expected))
    {
        return Ok(deny(
            "The file changed during review. Read it again before editing",
        ));
    }
    Ok(Verdict {
        decision: Decision::Allow,
        reason: if alone {
            "Allowed without asking"
        } else {
            "Approved once in Desktop"
        }
        .into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    const CHILD: &str = "AXIO_STOP_TEST_DATA";

    #[test]
    fn a_turn_that_cannot_stop_still_ends_soon_after_its_stop_file() {
        if let Some(data) = std::env::var_os(CHILD) {
            let folder = Arc::new(Folder::open(Path::new(&data), "one").unwrap());
            let (_turn, cancel) = axio_core::turn();
            watch(&folder, cancel).unwrap();
            // Stands for a turn that never notices the request.
            thread::sleep(Duration::from_secs(20));
            process::exit(0);
        }
        let data = std::env::temp_dir().join(format!("axio-stop-{}", process::id()));
        let dir = data.join("runs/one");
        let mut folders = fs::DirBuilder::new();
        folders.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
        folders.create(&dir).unwrap();
        fs::write(
            dir.join("about"),
            r#"{"format":1,"mode":"read","prompt":"go"}"#,
        )
        .unwrap();
        fs::write(dir.join("stop"), "").unwrap();
        let ended = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "ask::desktop::tests::a_turn_that_cannot_stop_still_ends_soon_after_its_stop_file",
            ])
            .env(CHILD, &data)
            .output();
        fs::remove_dir_all(&data).unwrap();
        assert_eq!(ended.unwrap().status.code(), Some(130));
    }
}
