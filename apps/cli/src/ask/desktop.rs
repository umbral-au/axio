//! The questions of a single Desktop turn and their answers, which arrive in
//! the turn's own folder. Model text, tool output and the prompt are data,
//! never input to the decision reader.
use super::*;
use crate::redact::Redactor;
use axio_protocol::answer::{NATIVE_LIMIT as ANSWER_LIMIT, exact};
use axio_runtime::folders;
use std::path::Component;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{process, thread};

/// A stuck turn must end even when Desktop has gone. Only a turn already
/// ending its agent gets time for the last checks, the log and the result.
/// Both limits run from the same Stop.
const STOP_LIMIT: Duration = Duration::from_millis(if cfg!(test) { 1000 } else { 5000 });
const RESULT_LIMIT: Duration = Duration::from_millis(if cfg!(test) { 3000 } else { 6500 });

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

/// What a turn says when another one has the folder.
pub(crate) use axio_protocol::words::BUSY;

/// Takes the folder the turn works in, `alone` when the turn may change files
/// there, until this process and its commands have ended.
pub(super) fn claim(places: &Places, root: &Path, alone: bool) -> Result<(), String> {
    let data = places.data.as_deref().unwrap_or(Path::new(""));
    match folders::lock(data, root, alone) {
        Ok(Some(lock)) => {
            lock.keep();
            Ok(())
        }
        Ok(None) => Err(BUSY.into()),
        Err(error) => Err(format!("Could not lock the project folder: {error}.")),
    }
}

/// How late the thread that waits for a stop begins, so that a test can have
/// a stop that only the turn itself can find.
fn late() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(millis) = std::env::var("AXIO_DEV_WATCH_LATE_MS")
        .ok()
        .and_then(|value| value.parse().ok())
    {
        return Duration::from_millis(millis);
    }
    Duration::ZERO
}

pub(crate) struct Watch(Arc<AtomicBool>);

impl Watch {
    /// The agent has exited or was never started, or its group has been told to stop.
    pub(crate) fn finishing(self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Stops the turn once its folder asks for that.
pub(crate) fn watch(folder: &Arc<Folder>, stop: axio_core::Cancel) -> io::Result<Watch> {
    let folder = folder.clone();
    let finishing = Arc::new(AtomicBool::new(false));
    let watch = Watch(finishing.clone());
    thread::Builder::new()
        .name("axio-stop".into())
        .spawn(move || {
            thread::sleep(late());
            while !folder.stopping() {
                thread::sleep(runs::POLL);
            }
            let stopped = Instant::now();
            stop.request();
            thread::sleep(STOP_LIMIT.saturating_sub(stopped.elapsed()));
            if finishing.load(Ordering::Acquire) {
                thread::sleep(RESULT_LIMIT.saturating_sub(stopped.elapsed()));
            }
            process::exit(i32::from(exit::INTERRUPTED));
        })?;
    Ok(watch)
}

/// How a turn asks before it changes anything.
pub(super) struct Review {
    pub(super) folder: Arc<Folder>,
    /// The last question asked.
    pub(super) asked: u64,
}

/// What was decided about an action.
enum Reply {
    Approved,
    /// The turn decided for itself, as the user chose when they quit.
    Alone,
    Declined(String),
}

/// Waits for a decision on `request`, however long it takes. Only an
/// answer, the user's choice to let the turn work on or the end of the turn
/// ends the wait. Anything that is not exactly an answer is none.
fn decision(folder: &Folder, token: &StopToken, request: u64) -> Result<Reply, Stop> {
    loop {
        // A turn that has stopped admits no answer.
        drop(token.register(|| {})?);
        let answer = folder.answer(request, ANSWER_LIMIT);
        if let Some(bytes) = answer.map_err(|_| Stop::Input)? {
            return reply(&bytes, request).ok_or(Stop::Input);
        }
        if folder.allow(request).map_err(|_| Stop::Input)? {
            return Ok(Reply::Alone);
        }
        // The thread that waits for a stop may not have come to it yet.
        if folder.stopping() {
            return Err(Stop::Cancelled);
        }
        thread::sleep(runs::POLL);
    }
}

/// The one line of JSON that `bytes` hold, if it says nothing twice.
pub(crate) fn line(bytes: &[u8]) -> Option<Value> {
    let line: Value = serde_json::from_slice(bytes).ok()?;
    exact(bytes, &line.to_string()).then_some(line)
}

/// A yes to an action, or a no with the user's words if they gave any.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Said {
    Yes,
    No(Option<String>),
}

/// Reads the answer to `request`. Anything that is not exactly one, such as
/// a note with an approval, is no answer.
pub(crate) fn said(bytes: &[u8], request: u64) -> Option<Said> {
    let reply = line(bytes)?;
    if reply == json!({"request":request,"allow":true}) {
        return Some(Said::Yes);
    }
    if reply == json!({"request":request,"allow":false}) {
        return Some(Said::No(None));
    }
    let text = reply["note"].as_str()?;
    (reply == json!({"request":request,"allow":false,"note":text})
        && note(text)
        && Redactor::new(None).redact(text) == text)
        .then(|| Said::No(Some(text.into())))
}

/// The same as the model hears it, with the reason for a decline.
fn reply(bytes: &[u8], request: u64) -> Option<Reply> {
    Some(match said(bytes, request)? {
        Said::Yes => Reply::Approved,
        Said::No(None) => Reply::Declined(DECLINED.into()),
        Said::No(Some(note)) => Reply::Declined(format!("{NOTED}{}", Value::from(note))),
    })
}

fn deny(reason: &str) -> Verdict {
    Verdict {
        decision: Decision::Deny,
        reason: reason.into(),
    }
}

pub(super) use crate::review_text::{DECLINED, NOTED};
use crate::review_text::{INVISIBLE, PREVIEW_LIMIT, TOO_LONG, note, visible};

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

/// As many whole lines of a hunk as fit in `limit` bytes, and how many lines
/// that leaves out. A line stays together with the marks on its ending.
fn shorten(hunk: &str, limit: usize) -> (&str, usize) {
    let (mut read, mut end, mut omitted) = (0, 0, 0);
    let mut rows = hunk.split_inclusive('\n').peekable();
    while let Some(row) = rows.next() {
        read += row.len();
        while let Some(mark) = rows.next_if(|row| row.starts_with('\\')) {
            read += mark.len();
        }
        if read <= limit {
            end = read;
        } else {
            omitted += 1;
        }
    }
    (&hunk[..end], omitted)
}

pub(super) fn review(
    host: &mut Host<'_>,
    files: &Files,
    name: &str,
    arguments: &str,
    call_id: &str,
    verdict: Verdict,
) -> Result<Verdict, Stop> {
    let Some(review) = &mut host.review else {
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
            if !visible(&text, true) {
                return Ok(deny(INVISIBLE));
            }
            // A person approves only what they can read in full. A turn that
            // works without asking was allowed changes that nobody reads.
            if text.len() > PREVIEW_LIMIT && review.folder.mode() != runs::Mode::Alone {
                return Ok(deny(TOO_LONG));
            }
            (path, text, Some(preview))
        }
        _ => return Ok(verdict),
    };
    review.asked += 1;
    let (folder, request) = (review.folder.clone(), review.asked);
    host.replied().map_err(|_| Stop::Output)?;
    if !matches!(folder.answer(request, ANSWER_LIMIT), Ok(None)) {
        // Nobody can have answered a question that was not asked.
        return Err(Stop::Input);
    }
    let mut event = json!({"type":EventName::DesktopReview.name(), "request":request, "call_id":call_id,
        "tool":name,"path":target});
    match shorten(&text, PREVIEW_LIMIT) {
        (_, 0) => event["preview"] = text.into(),
        // An older Desktop looks for `preview`. Without one it says that it
        // cannot read the turn, and never shows a part as the whole.
        (part, omitted) => {
            event["part"] = part.into();
            event["omitted"] = omitted.into();
        }
    }
    host.out.line(&event).map_err(|_| Stop::Output)?;
    let alone = match decision(&folder, host.out.token, request)? {
        Reply::Declined(reason) => return Ok(deny(&reason)),
        Reply::Approved => false,
        Reply::Alone => true,
    };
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
    fn a_shortened_hunk_has_whole_lines_with_their_marks_and_counts_the_rest() {
        let hunk = "@@\n-a\n+b\n\\ CRLF\n+c\n\\ No newline at end of file\n";
        assert_eq!(shorten(hunk, hunk.len()), (hunk, 0));
        assert_eq!(shorten(hunk, hunk.len() - 1), ("@@\n-a\n+b\n\\ CRLF\n", 1));
        assert_eq!(shorten(hunk, 16), ("@@\n-a\n+b\n\\ CRLF\n", 1));
        assert_eq!(shorten(hunk, 15), ("@@\n-a\n", 2));
        assert_eq!(shorten(hunk, 5), ("@@\n", 3));
        assert_eq!(shorten("Create empty file", 32), ("Create empty file", 0));
    }

    /// Nothing sets the signal here, as when the thread that waits for the
    /// stop has not come to it yet.
    #[test]
    fn a_stop_in_the_folder_wins_over_every_yes_before_anything_notices_it() {
        let yes = "{\"request\":1,\"allow\":true}\n";
        for (name, mode, text) in [
            ("person", "review", yes),
            ("window", "alone", yes),
            ("itself", "alone", "{\"seen\":0}\n"),
        ] {
            let data = std::env::temp_dir().join(format!("axio-yes-{name}-{}", process::id()));
            let dir = data.join("runs/one");
            let mut folders = fs::DirBuilder::new();
            folders.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
            folders.create(&dir).unwrap();
            let put = |name: &str, text: &str| {
                let path = dir.join(name);
                fs::write(&path, text).unwrap();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
                }
            };
            let about = json!({"format":1, "mode":mode, "prompt":"go"});
            put("about", &about.to_string());
            put("stop", "");
            put(if name == "itself" { "keep" } else { "answer-1" }, text);
            let folder = Folder::open(&data, "one").unwrap();
            let (turn, _cancel) = axio_core::turn();
            let decided = decision(&folder, &turn.stop_token(), 1);
            let noted = dir.join("answer-1").exists();
            drop(folder);
            fs::remove_dir_all(&data).unwrap();
            assert!(matches!(decided, Err(Stop::Cancelled)), "{name}");
            // Nobody allowed what the turn did not get to allow.
            assert_eq!(noted, name != "itself", "{name}");
        }
    }

    #[test]
    fn a_turn_that_cannot_stop_still_ends_soon_after_its_stop_file() {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args([
            "--exact",
            "ask::desktop::tests::a_turn_that_cannot_stop_still_ends_soon_after_its_stop_file",
        ]);
        stuck(child, false);
    }

    #[test]
    fn a_turn_stuck_writing_its_result_still_ends() {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args([
            "--exact",
            "ask::desktop::tests::a_turn_stuck_writing_its_result_still_ends",
        ]);
        stuck(child, true);
    }

    fn stuck(mut child: Command, finishing: bool) {
        if let Some(data) = std::env::var_os(CHILD) {
            let folder = Arc::new(Folder::open(Path::new(&data), "one").unwrap());
            let (turn, cancel) = axio_core::turn();
            let (seen, wait) = std::sync::mpsc::channel();
            let _wake = turn
                .stop_token()
                .register(move || {
                    let _ = seen.send(());
                })
                .unwrap();
            let watch = watch(&folder, cancel).unwrap();
            if finishing {
                watch.finishing();
            }
            // Measure from the moment the watcher requests cancellation.
            // Only a finishing turn should reach the midpoint between the limits.
            wait.recv_timeout(Duration::from_secs(10)).unwrap();
            thread::sleep(Duration::from_secs(2));
            fs::write(Path::new(&data).join("still-running"), "").unwrap();
            // A turn that never notices Stop, or one that cannot write.
            thread::sleep(Duration::from_secs(20));
            process::exit(0);
        }
        let data = std::env::temp_dir().join(format!("axio-stop-{finishing}-{}", process::id()));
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
        let ended = child.env(CHILD, &data).output();
        let stayed = data.join("still-running").try_exists();
        fs::remove_dir_all(&data).unwrap();
        assert_eq!(ended.unwrap().status.code(), Some(130));
        assert_eq!(stayed.unwrap(), finishing);
    }
}
