//! Explicit ChatGPT commands. Neither setup nor a model selection can
//! open the browser or authorize an account. It takes the command in a
//! terminal, or a button in Axio Desktop, which runs it with `--app`.
use std::io::{self, BufRead, IsTerminal, Read};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::{print, report};
use axio_providers::provider::chatgpt::Store;
use axio_runtime::{Cancel, Config, Runtime};

#[cfg(not(target_os = "macos"))]
pub(super) fn storage(_: &[&str]) -> u8 {
    report(
        2,
        "Choosing between Keychain and file storage is available on macOS.",
    )
}

#[cfg(target_os = "macos")]
pub(super) fn storage(args: &[&str]) -> u8 {
    use axio_providers::provider::chatgpt::Storage;
    use std::io::Read;
    let store = match crate::saved::chatgpt() {
        Ok(store) => store,
        Err(e) => return report(1, &e),
    };
    let (target, word) = match args {
        [] => {
            return match store.storage() {
                Ok(Storage::System) => print("keychain"),
                Ok(Storage::File) => print("file"),
                Err(e) => report(1, e),
            };
        }
        ["file"] => (Storage::File, "file"),
        ["keychain"] => (Storage::System, "keychain"),
        _ => {
            return report(
                2,
                &crate::launcher::hint("Usage: axio auth storage chatgpt [file | keychain]"),
            );
        }
    };
    if !(io::stdin().is_terminal() && io::stdout().is_terminal()) {
        return report(2, "Changing ChatGPT storage requires a terminal.");
    }
    let detail = match target {
        Storage::File => {
            "Programs running as you can read both the local key and the encrypted accounts. Keychain may ask for access during the switch."
        }
        Storage::System => {
            "Axio will use Keychain for ChatGPT. Switching from file storage removes the old file key."
        }
    };
    if print(&format!(
        "Change storage for all ChatGPT accounts in this data folder.\n{detail}\nType {word} to confirm or press Enter to cancel."
    )) != 0
    {
        return 1;
    }
    let mut input = [0; 16];
    let confirmed = io::stdin()
        .lock()
        .read(&mut input)
        .is_ok_and(|n| input[..n].strip_suffix(b"\n") == Some(word.as_bytes()));
    if !confirmed {
        return report(1, "Cancelled. ChatGPT storage is unchanged.");
    }
    match store.set_storage(target, &Cancel::new()) {
        Ok(()) => print(&format!("ChatGPT storage: {word}. API keys are unchanged.")),
        Err(e) => report(1, e),
    }
}

/// What a window that runs this command writes first.
const OPEN: &str = "open\n";

// Only a user's click may open the browser, so the window has to say so.
fn told_to_open(input: impl BufRead) -> bool {
    let mut line = String::new();
    let read = input.take(OPEN.len() as u64).read_line(&mut line);
    read.is_ok() && line == OPEN
}

// The window holds the pipe open while it waits. A window that closes or
// crashes lets go of it, and the sign-in must not outlive it.
fn cancel_at_end(mut input: impl Read, cancel: &Cancel) {
    let _ = io::copy(&mut input, &mut io::sink());
    cancel.cancel();
}

#[test]
fn a_window_starts_the_sign_in_with_one_word_and_ends_it_by_letting_go() {
    for (input, open) in [
        ("open\n", true),
        ("open\nmore", true),
        ("open", false),
        ("opened\n", false),
        ("\nopen\n", false),
        ("", false),
    ] {
        assert_eq!(told_to_open(input.as_bytes()), open, "{input:?}");
    }
    let (read, write) = io::pipe().unwrap();
    let cancel = Cancel::new();
    let seen = cancel.clone();
    let waits = std::thread::spawn(move || cancel_at_end(read, &seen));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!cancel.is_cancelled(), "cancelled while the pipe was open");
    drop(write);
    waits.join().unwrap();
    assert!(cancel.is_cancelled());
}

pub(super) fn run(login: bool, args: &[&str]) -> u8 {
    let (window, args) = match args {
        ["--app", rest @ ..] if login => (true, rest),
        _ => (false, args),
    };
    let number = match args {
        [] => None,
        ["--new"] if login => Some(0),
        [id] if id.parse::<usize>().is_ok_and(|n| n > 0) => id.parse().ok(),
        _ => {
            return report(
                2,
                "Choose an account number from axio auth list. Use --new only for login.",
            );
        }
    };
    if window && (io::stdin().is_terminal() || !told_to_open(io::stdin().lock())) {
        return report(
            2,
            &crate::launcher::hint(
                "Nothing was opened. Axio Desktop uses --app. In a terminal, run axio auth login chatgpt.",
            ),
        );
    }
    if login && !window && !(io::stdin().is_terminal() && io::stdout().is_terminal()) {
        return report(
            2,
            &crate::launcher::hint(
                "ChatGPT sign-in needs a terminal. Run axio auth login chatgpt there.",
            ),
        );
    }
    let store = match crate::saved::chatgpt() {
        Ok(store) => store,
        Err(e) => return report(1, &e),
    };
    let cancel = Cancel::new();
    let interrupt = cancel.clone();
    if let Err(code) = crate::on_interrupt(move || interrupt.cancel()) {
        return code;
    }
    let Ok(runtime) = Runtime::start(Config::default()) else {
        return report(1, "Could not start the network runtime.");
    };
    if window {
        let cancel = cancel.clone();
        std::thread::spawn(move || cancel_at_end(io::stdin().lock(), &cancel));
    }
    let result = if login {
        sign_in(&store, &runtime, &cancel, number, window)
    } else {
        store.logout(&runtime, &cancel, number).map(|confirmed| {
            if confirmed {
                print("Signed out of ChatGPT. The registration is kept for your next sign-in.")
            } else {
                report(1, "Signed out locally. Remote revocation was not confirmed. Disconnect Axio in ChatGPT settings.")
            }
        })
    };
    let _ = runtime.shutdown(Duration::from_secs(1));
    match result {
        Ok(status) => status,
        Err(_) if cancel.is_cancelled() => report(130, "ChatGPT account operation interrupted."),
        Err(message) => report(1, &crate::launcher::hint(message)),
    }
}

fn sign_in(
    store: &Store,
    runtime: &Runtime,
    cancel: &Cancel,
    number: Option<usize>,
    window: bool,
) -> Result<u8, &'static str> {
    let first = store.accounts()?.is_empty();
    let account = store.login(runtime, cancel, number, |url| {
        // The window has said all of this before the click.
        if window {
            return browser(url, cancel);
        }
        #[cfg(target_os = "macos")]
        let first_file_login =
            first && store.storage()? == axio_providers::provider::chatgpt::Storage::File;
        #[cfg(not(target_os = "macos"))]
        let first_file_login = false;
        if print(&browser_prompt(first_file_login)) != 0 {
            return Err("Could not show sign-in instructions.");
        }
        browser(url, cancel)
    })?;
    let mut message = format!("ChatGPT account {account} is active.");
    if window {
        return Ok(print(&message));
    }
    if first {
        message.push_str("\nModels beginning with chatgpt: use your ChatGPT plan or credits.\nManage usage at https://chatgpt.com/settings/usage");
    }
    message.push_str(&crate::launcher::hint("\nChoose a model with axio models --provider chatgpt or /model. Your default is unchanged."));
    Ok(print(&message))
}

fn browser_prompt(first_file_login: bool) -> String {
    let mut prompt = String::new();
    if first_file_login {
        prompt.push_str(&crate::launcher::hint(
            "ChatGPT uses file storage. Programs running as you can read the key and account file.\n\
             To use Keychain, cancel and run axio auth storage chatgpt keychain.\n",
        ));
    }
    prompt.push_str(
        "Continue with ChatGPT in your browser. Return here when finished. Ctrl+C cancels.",
    );
    prompt
}

#[test]
fn chatgpt_first_file_login_explains_local_access_before_browser_approval() {
    let first = browser_prompt(true);
    assert!(first.contains("Programs running as you"));
    assert!(first.contains("axio auth storage chatgpt keychain"));
    for message in [first, browser_prompt(false)] {
        assert!(message.contains("Continue with ChatGPT"));
        assert!(message.contains("Ctrl+C"));
    }
    assert!(!browser_prompt(false).contains("file storage"));
}

fn browser(url: &str, cancel: &Cancel) -> Result<(), &'static str> {
    const FAILED: &str =
        "Could not open the system browser. Check your default browser and try again.";
    #[cfg(target_os = "macos")]
    let mut command = Command::new("/usr/bin/open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = Command::new("/usr/bin/xdg-open");
    #[cfg(windows)]
    let mut command = {
        let system = std::env::var_os("SystemRoot").ok_or(FAILED)?;
        let mut cmd = Command::new(std::path::PathBuf::from(system).join("System32/rundll32.exe"));
        cmd.arg("url.dll,FileProtocolHandler");
        cmd
    };
    for key in axio_protocol::provider::CLOUD_KEYS {
        command.env_remove(key);
    }
    let mut child = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    Ok(())
                } else {
                    Err(FAILED)
                };
            }
            Ok(None) if !cancel.is_cancelled() && std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(FAILED);
            }
        }
    }
}
