//! Private duplex protocol for a single Desktop turn. Model text, tool
//! output and the prompt are data, never input to the decision reader.
use super::*;
use crate::redact::Redactor;
use std::io::{BufRead, Read};
use std::path::Component;

fn frame(token: &StopToken, limit: usize) -> Option<(Value, Vec<u8>)> {
    let mut bytes = Vec::new();
    stdio::input(token)
        .take(limit as u64 + 1)
        .read_until(b'\n', &mut bytes)
        .ok()?;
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
fn decision(token: &StopToken, request: u64) -> Option<Result<(), String>> {
    // Escaping can double a note.
    let (reply, bytes) = frame(token, 2 * NOTE_LIMIT + 128)?;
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
    match frame(token, crate::MAX_PROMPT * 6 + 3) {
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
    host.out
        .line(
            &json!({"type":"desktop.review", "request":request, "call_id":call_id,
        "tool":name,"path":target,"preview":text}),
        )
        .map_err(|_| Stop::Output)?;
    if let Err(reason) = decision(host.out.token, request).ok_or(Stop::Input)? {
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
        reason: "Approved once in Desktop".into(),
    })
}
