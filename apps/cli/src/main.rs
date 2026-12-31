use std::ffi::OsString;
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::process::ExitCode;

use axio_core::Turn;
use axio_engine::{
    MAX_PROMPT, compaction, context, provider, reasoning, redact, saved, session, turn, usage,
};
use axio_protocol::review_text;
use axio_settings::{self as settings, launcher};

mod agent;
mod agents;
mod ask;
mod auth;
mod config;
mod doctor;
mod flags;
mod help;
mod json;
mod models;
mod runs;
mod sessions;
mod speech_model;
mod stdio;

/// The saved chats. A unit test has to name a folder of its own for them, or
/// it would reach those of whoever runs it.
fn chats() -> io::Result<axio_runtime::session::Store> {
    #[cfg(test)]
    assert!(
        std::env::var_os(axio_protocol::folder::DIR_VARIABLE).is_some_and(|dir| !dir.is_empty()),
        "a test reached for the real chats"
    );
    axio_runtime::session::Store::locate()
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let command = first.as_deref().and_then(|arg| arg.to_str());
    match command {
        Some("--desktop-turn") => {
            return if args.next().is_none() {
                ask::turn_files::main().into()
            } else {
                2.into()
            };
        }
        Some("--desktop-speech-model") if args.len() == 0 => return speech_model::main().into(),
        Some("ask") => return ask::main(args, false).into(),
        Some("-p" | "--print") => return ask::main(args, true).into(),
        Some("agent") => return agent::main(args).into(),
        Some("agents") => return agents::main(args).into(),
        Some("auth") => {
            let args: Vec<OsString> = args.collect();
            let words: Vec<_> = args.iter().map(|arg| arg.to_str()).collect();
            return match help::asked("auth", &words) {
                Some(text) => print_help(text),
                None => auth::main(args.into_iter()),
            }
            .into();
        }
        Some("models") => return models::main(args).into(),
        Some("providers") => return models::providers_main(args).into(),
        Some("help") => {
            let args: Vec<OsString> = args.collect();
            let words: Option<Vec<&str>> = args.iter().map(|arg| arg.to_str()).collect();
            return match words.as_deref().and_then(help::topic) {
                Some(text) => print_help(text),
                None => report(
                    2,
                    &crate::launcher::hint(
                        "No help for that command. Run axio help to list the commands.",
                    ),
                ),
            }
            .into();
        }
        Some("doctor") => return doctor::main(args).into(),
        Some("config") => return config::main(args).into(),
        Some("sessions") => {
            let args: Vec<OsString> = args.collect();
            let words: Vec<_> = args.iter().map(|arg| arg.to_str()).collect();
            return match help::asked("sessions", &words) {
                Some(text) => print_help(text),
                None => sessions::main(args.into_iter()),
            }
            .into();
        }
        Some("runs") => return runs::main(args).into(),
        _ => {}
    }
    let terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    if first.as_ref().is_some_and(|flag| {
        flag.to_str()
            .and_then(|flag| flag.split('=').next())
            .is_some_and(|flag| {
                ["--continue", "--session", "--new-session", "--model"].contains(&flag)
            })
    }) {
        let (choice, model) = match flags::parse(first.into_iter().chain(args)) {
            Ok(parsed) => parsed,
            Err(message) => return report(2, &message).into(),
        };
        if !terminal {
            return report(
                2,
                &crate::launcher::hint(
                    "An interactive session needs a terminal. To continue a session without one, \
                 use the same flag with axio ask and a prompt.",
                ),
            )
            .into();
        }
        return axio_tui::main(choice, model, report, stdio::diagnostic).into();
    }
    let text = match (first, args.next()) {
        (None, None) if terminal => {
            return axio_tui::main(session::Choice::New, None, report, stdio::diagnostic).into();
        }
        (None, None) => help::HELP,
        (Some(flag), None) if flag == "--help" || flag == "-h" => help::HELP,
        (Some(flag), None) if flag == "--version" || flag == "-V" => {
            return print(&version(option_env!("AXIO_REVISION"))).into();
        }
        (first, _) => {
            let option = first.as_ref().and_then(|arg| arg.to_str());
            let message = option
                .and_then(|arg| flags::unknown("", arg))
                .unwrap_or_else(|| {
                    crate::launcher::hint(
                        "Unsupported arguments. Run axio --help for the commands, axio help \
                         COMMAND for one, or axio ask PROMPT to run one task.",
                    )
                    .into_owned()
                });
            return report(2, &message).into();
        }
    };
    print_help(text).into()
}

/// The version line, naming the commit when the build was stamped with
/// one, as `just build` does, so a report can say exactly what ran.
fn version(revision: Option<&str>) -> String {
    let plain = concat!("axio ", env!("CARGO_PKG_VERSION"));
    match revision.filter(|revision| !revision.is_empty()) {
        Some(revision) => format!("{plain} ({revision})"),
        None => plain.to_owned(),
    }
}

fn print_help(text: &'static str) -> u8 {
    print(&launcher::hint(text))
}

fn print(text: &str) -> u8 {
    match writeln!(io::stdout().lock(), "{text}") {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

fn start_turn() -> Result<(Turn, axio_core::Cancel), u8> {
    let (turn, cancel) = axio_core::turn();
    let interrupt = cancel.clone();
    on_interrupt(move || interrupt.request())?;
    Ok((turn, cancel))
}

/// Calls `stop` when the user interrupts Axio, unless it started with
/// interrupts ignored. A shell does that to a script's background jobs, so
/// that Ctrl+C leaves them running.
fn on_interrupt(stop: impl FnMut() + Send + 'static) -> Result<(), u8> {
    #[cfg(unix)]
    if interrupts_ignored() {
        return Ok(());
    }
    ctrlc::try_set_handler(stop).map_err(|_| report(1, "Could not register the interrupt handler."))
}

#[cfg(unix)]
fn interrupts_ignored() -> bool {
    // SAFETY: a null action only reads the current one into the local
    // record, for which all zeros is a valid value.
    unsafe {
        let mut action = std::mem::zeroed::<libc::sigaction>();
        libc::sigaction(libc::SIGINT, std::ptr::null(), &mut action) == 0
            && action.sa_sigaction == libc::SIG_IGN
    }
}

/// Makes a log-out, or a request to end this process, interrupt the turn as
/// Ctrl+C does, so that it ends its commands and writes its result. A turn
/// without a terminal takes interrupts even if it was started ignoring them.
#[cfg(unix)]
fn end_as_interrupt() -> io::Result<()> {
    extern "C" fn interrupt(_: libc::c_int) {
        // SAFETY: raise is async-signal-safe.
        unsafe { libc::raise(libc::SIGINT) };
    }
    let set = |signal, handler| {
        // SAFETY: the record is local and valid when zeroed, and the handler
        // calls only async-signal-safe functions.
        let done = unsafe {
            let mut action = std::mem::zeroed::<libc::sigaction>();
            action.sa_sigaction = handler;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(signal, &action, std::ptr::null_mut())
        };
        match done {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    };
    set(libc::SIGINT, libc::SIG_DFL)?;
    set(libc::SIGTERM, interrupt as *const () as libc::sighandler_t)?;
    set(libc::SIGHUP, interrupt as *const () as libc::sighandler_t)
}

fn report(code: u8, message: &str) -> u8 {
    stdio::diagnostic(message);
    code
}

fn read_prompt(input: impl BufRead) -> Result<String, (u8, &'static str)> {
    let mut input = Read::take(input, MAX_PROMPT as u64 + 1);
    let mut bytes = Vec::new();
    let read_error = |_| (1, "Could not read stdin.");
    input.read_until(b'\n', &mut bytes).map_err(read_error)?;

    // Only a possible CRLF at the limit needs one more byte.
    if bytes.len() == MAX_PROMPT + 1 && bytes.ends_with(b"\r") {
        input.set_limit(1);
        input.read_until(b'\n', &mut bytes).map_err(read_error)?;
    }
    decode_prompt(bytes)
}

fn read_print_prompt(input: impl Read) -> Result<String, (u8, &'static str)> {
    // Allow a final CRLF and one extra byte to detect an oversized prompt.
    let mut bytes = Vec::new();
    input
        .take(MAX_PROMPT as u64 + 3)
        .read_to_end(&mut bytes)
        .map_err(|_| (1, "Could not read stdin."))?;
    decode_prompt(bytes)
}

fn decode_prompt(mut bytes: Vec<u8>) -> Result<String, (u8, &'static str)> {
    if bytes.ends_with(b"\n") {
        bytes.pop();
        if bytes.ends_with(b"\r") {
            bytes.pop();
        }
    }
    if bytes.len() > MAX_PROMPT {
        return Err((2, "Prompt exceeds 65536 bytes."));
    }
    let prompt = String::from_utf8(bytes).map_err(|_| (2, "Expected a UTF-8 prompt."))?;
    if prompt.trim().is_empty() {
        return Err((2, "Expected a non-empty prompt on stdin."));
    }
    Ok(prompt)
}

#[cfg(test)]
mod interrupt;
#[cfg(test)]
mod tests;
