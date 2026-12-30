use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(super) const TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) fn base(exe: &Path, root: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(root);
    crate::work::default_interrupt(&mut cmd);
    cmd
}

/// The optional phrase travels on a pipe, out of the process arguments. `Err(None)` means it
/// exited unsuccessfully; `Err(Some(_))` says why it could not be used.
pub(crate) fn run(
    cmd: Command,
    args: &[&str],
    limit: usize,
    phrase: Option<&str>,
    cancel: Option<&AtomicBool>,
) -> Result<String, Option<&'static str>> {
    run_for(cmd, args, limit, phrase, cancel, TIMEOUT)
}

pub(crate) fn run_for(
    cmd: Command,
    args: &[&str],
    limit: usize,
    phrase: Option<&str>,
    cancel: Option<&AtomicBool>,
    timeout: Duration,
) -> Result<String, Option<&'static str>> {
    read_output(cmd, args, phrase, cancel, timeout, move |out| {
        let mut buf = Vec::new();
        out.take(limit as u64 + 1)
            .read_to_end(&mut buf)
            .map_err(|_| "Could not read Axio's answer.")?;
        if buf.len() > limit {
            return Err("Axio's answer was too long.");
        }
        String::from_utf8(buf).map_err(|_| "Axio's answer was not text.")
    })
}

pub(super) fn read_output<T: Send + 'static>(
    mut cmd: Command,
    args: &[&str],
    phrase: Option<&str>,
    cancel: Option<&AtomicBool>,
    timeout: Duration,
    read: impl FnOnce(std::process::ChildStdout) -> Result<T, &'static str> + Send + 'static,
) -> Result<T, Option<&'static str>> {
    let cancelled = || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));
    if cancelled() {
        return Err(None);
    }
    let mut child = cmd
        .args(args)
        .stdin(if phrase.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Some("Could not start Axio."))?;
    let out = child.stdout.take().unwrap();
    let input = child.stdin.take().zip(phrase.map(str::to_owned));
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        if let Some((mut pipe, phrase)) = input
            && pipe.write_all(phrase.as_bytes()).is_err()
        {
            let _ = tx.send(Err("Could not send the search phrase."));
            return;
        }
        let _ = tx.send(read(out));
    });
    let deadline = Instant::now() + timeout;
    let value = loop {
        if cancelled() {
            return Err(stop(child, None));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        let wait = if cancel.is_some() {
            left.min(Duration::from_millis(50))
        } else {
            left
        };
        match rx.recv_timeout(wait) {
            Ok(Ok(value)) => break value,
            Ok(Err(message)) => return Err(stop(child, Some(message))),
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => continue,
            Err(_) => return Err(stop(child, Some("Axio took too long to answer."))),
        }
    };
    // Closing stdout does not guarantee that the process has exited.
    loop {
        if cancelled() {
            return Err(stop(child, None));
        }
        match child.try_wait() {
            Ok(Some(status)) => return status.success().then_some(value).ok_or(None),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => return Err(stop(child, Some("Axio took too long to answer."))),
        }
    }
}

fn stop(mut child: Child, why: Option<&'static str>) -> Option<&'static str> {
    let _ = child.kill();
    let _ = child.wait();
    why
}
