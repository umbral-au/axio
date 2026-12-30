//! Signing in to ChatGPT from the window. The bundled command line tool opens
//! the browser, checks what comes back and keeps the sign-in, as
//! `axio auth login chatgpt` always has. Desktop starts it after a click,
//! says how it ended and can call it off.
use super::*;
use std::{
    io::{self, Write},
    process::{ChildStdin, Command as Process, Output, Stdio},
    thread::{self, JoinHandle},
    time::Duration,
};

pub const WAITING: &str = "Finish signing in to ChatGPT in your browser.";
const DIFFERENT: &str = "The ChatGPT account changed, so nothing was saved. For a second account, choose “Use another account”.";
const UNFINISHED: &str = "ChatGPT sign-in did not finish. Nothing was changed. Try again.";

#[cfg(not(feature = "navigation-trial"))]
use api_key::tool as login;
// A trial opens no browser. The check script names what stands in for the tool.
#[cfg(feature = "navigation-trial")]
fn login(args: &[&str]) -> io::Result<Process> {
    let tool = std::env::var_os("AXIO_TRIAL_SIGN_IN").ok_or(io::ErrorKind::NotFound)?;
    let mut tool = Process::new(tool);
    tool.args(args);
    Ok(tool)
}

/// A sign-in that waits for the browser.
pub struct Attempt {
    // The tool gives up once this closes, also when Axio ends unexpectedly.
    pipe: Option<ChildStdin>,
    tool: Option<JoinHandle<io::Result<Output>>>,
}

impl Attempt {
    fn start(tool: &mut Process) -> io::Result<Self> {
        let mut child = tool
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut pipe = child.stdin.take();
        if let Some(pipe) = &mut pipe {
            // A tool that has already ended says why in its output.
            let _ = pipe.write_all(b"open\n");
        }
        let wait = thread::Builder::new().name("sign-in".into());
        let tool = Some(wait.spawn(move || child.wait_with_output())?);
        Ok(Self { pipe, tool })
    }

    pub fn cancel(&mut self) {
        self.pipe = None;
    }

    /// Whether it still waits for the browser.
    pub fn waiting(&self) -> bool {
        self.pipe.is_some()
    }

    // How it ended, once it has.
    fn result(&mut self) -> Option<Result<(), String>> {
        let tool = self.tool.take_if(|tool| tool.is_finished())?;
        let failed = |said: &[u8]| Err(reason(&String::from_utf8_lossy(said)));
        Some(match tool.join() {
            Ok(Ok(out)) if out.status.success() => Ok(()),
            Ok(Ok(out)) => failed(&out.stderr),
            _ => failed(b""),
        })
    }
}

// The tool's last words, unless they name a command to type.
fn reason(said: &str) -> String {
    let said = said.lines().rev().map(str::trim).find(|l| !l.is_empty());
    match said {
        Some(said) if said.contains("account changed") => DIFFERENT,
        Some(said) if !said.contains("axio ") && said.len() <= 300 => said,
        _ => UNFINISHED,
    }
    .into()
}

/// What `axio auth list` says about ChatGPT.
#[derive(Debug, Default, PartialEq)]
pub struct Account {
    /// The one in use, or else the first that has been in use.
    number: Option<String>,
    pub signed_in: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Cancel,
    SignIn,
    Another,
    SignOut,
}

impl Account {
    pub fn read(list: &str) -> Self {
        let mut found = Self::default();
        for line in list.lines() {
            let mut words = line.split_whitespace();
            if words.next() != Some(axio_protocol::provider::CHATGPT)
                || words.next() != Some("account")
            {
                continue;
            }
            let number = words.next().map(str::to_owned);
            let active = words.next() == Some("active");
            if active || found.number.is_none() {
                found = Self {
                    number,
                    signed_in: active,
                };
            }
        }
        found
    }

    fn answers(&self) -> Vec<(&'static str, Answer)> {
        let mut answers = vec![("Cancel", Answer::Cancel)];
        if self.signed_in {
            answers.push(("Sign in again", Answer::SignIn));
        } else {
            answers.push(("Open browser", Answer::SignIn));
        }
        if self.number.is_some() {
            answers.push(("Use another account", Answer::Another));
        }
        if self.signed_in {
            answers.push(("Sign out", Answer::SignOut));
        }
        answers
    }

    fn detail(&self, why: Option<&str>, system: bool) -> String {
        let mut detail = why.map_or(String::new(), |why| format!("{why}\n\n"));
        detail.push_str(if self.signed_in {
            "You are signed in."
        } else {
            "You are not signed in."
        });
        detail.push_str("\n\nAxio opens OpenAI’s page in your browser. You approve access there, and Axio never sees your password. Models that start with chatgpt: then use your ChatGPT plan or credits. Signing in sends nothing to a model.\n\n");
        detail.push_str(match (system, cfg!(windows)) {
            (true, false) => "Axio keeps the sign-in encrypted in its data folder, and the key to it in the macOS Keychain.",
            (true, true) => "Axio keeps the sign-in encrypted in its data folder, and the key to it in Windows Credential Manager.",
            (false, _) => "Axio keeps the sign-in in private files in its data folder. Programs running as you could read them.",
        });
        detail
    }
}

// Whether the key to the sign-in is in the system's own store.
fn in_system_store() -> bool {
    if !cfg!(target_os = "macos") {
        return cfg!(windows);
    }
    let kept = api_key::tool(&["auth", "storage", axio_protocol::provider::CHATGPT])
        .and_then(|mut tool| tool.stdin(Stdio::null()).output());
    kept.is_ok_and(|out| out.stdout.starts_with(b"keychain"))
}

impl Axio {
    /// Asks before the browser opens. `why` says what needs the sign-in.
    pub fn sign_in(
        &mut self,
        why: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) {
            return;
        }
        if self.signing_in.is_some() {
            return self.ask_to_stop_sign_in(window, cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            let look = async { (Account::read(&api_key::list()), in_system_store()) };
            let (account, system) = cx.background_executor().spawn(look).await;
            let answers = account.answers();
            let asked = this.update_in(cx, |app, window, cx| {
                // Another question can have come first.
                if app.decision_pending(window) || app.signing_in.is_some() {
                    return None;
                }
                app.confirming = true;
                let buttons: Vec<_> = answers
                    .iter()
                    .map(|(label, answer)| match answer {
                        Answer::Cancel => PromptButton::cancel(*label),
                        _ => PromptButton::new(*label),
                    })
                    .collect();
                Some(window.prompt(
                    PromptLevel::Info,
                    "Sign in with ChatGPT",
                    Some(&account.detail(why, system)),
                    &buttons,
                    cx,
                ))
            });
            let Ok(Some(asked)) = asked else { return };
            let answer = asked.await.unwrap_or(0);
            let _ = this.update_in(cx, |app, window, cx| {
                app.confirming = false;
                match answers.get(answer).map(|(_, answer)| *answer) {
                    Some(Answer::SignIn) => app.open_browser(account.number, window, cx),
                    Some(Answer::Another) => app.open_browser(Some("--new".into()), window, cx),
                    Some(Answer::SignOut) => app.sign_out(account.number, window, cx),
                    Some(Answer::Cancel) | None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Reached only from a button that says so.
    fn open_browser(
        &mut self,
        account: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut args = vec!["auth", "login", axio_protocol::provider::CHATGPT, "--app"];
        args.extend(account.as_deref());
        match login(&args).and_then(|mut tool| Attempt::start(&mut tool)) {
            Ok(attempt) => {
                // This try answers the error of the last one, and no other.
                if self.notice.problem == self.sign_in_problem {
                    self.notice.problem = None;
                }
                self.follow_sign_in(attempt, window, cx);
            }
            Err(_) => self.fail("Could not find the bundled engine."),
        }
    }

    fn follow_sign_in(&mut self, attempt: Attempt, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(axio_appkit)]
        transcript::announce(WAITING);
        self.signing_in = Some(attempt);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let more = this.update_in(cx, |app, window, cx| {
                    let attempt = app.signing_in.as_mut()?;
                    let Some(result) = attempt.result() else {
                        return Some(());
                    };
                    let cancelled = !attempt.waiting();
                    app.signing_in = None;
                    match result {
                        Ok(()) => app.signed_in(window, cx),
                        Err(_) if cancelled => {
                            app.tell("ChatGPT sign-in cancelled. Nothing was changed.");
                        }
                        Err(why) => {
                            app.sign_in_problem = Some(why.clone());
                            app.fail(why);
                        }
                    }
                    cx.notify();
                    None
                });
                if !matches!(more, Ok(Some(()))) {
                    break;
                }
            }
        })
        .detach();
    }

    // Goes on to the choice of a model, unless this chat already has one of
    // the plan or the user is in the middle of something else.
    fn signed_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let agent = &self.project().chat().agent;
        if agent.choice.model.as_deref().is_some_and(choice::on_plan) {
            self.tell("Signed in to ChatGPT. Send your message when you are ready.");
        } else if self.index == 0
            || agent.running()
            || self.decision_pending(window)
            || self.covered()
            || self.input.is_some()
        {
            self.tell(
                "Signed in to ChatGPT. Choose a model that uses your ChatGPT plan for a chat.",
            );
        } else {
            let said = "Signed in to ChatGPT. Choose a model for this chat.";
            self.choose_model(Some(said), window, cx);
        }
    }

    pub fn stop_sign_in(&mut self) {
        if let Some(attempt) = &mut self.signing_in {
            attempt.cancel();
        }
    }

    fn ask_to_stop_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirming = true;
        let asked = window.prompt(
            PromptLevel::Info,
            "Waiting for your browser",
            Some("Finish signing in to ChatGPT on the page that Axio opened. If you closed it, stop here and sign in again."),
            &[PromptButton::cancel("Keep waiting"), PromptButton::new("Cancel sign-in")],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await.unwrap_or(0);
            let _ = this.update_in(cx, |app, _, cx| {
                app.confirming = false;
                if answer == 1 {
                    app.stop_sign_in();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sign_out(&mut self, account: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.tell("Signing out of ChatGPT…");
        let work = cx.background_executor().spawn(async move {
            let mut args = vec!["auth", "logout", axio_protocol::provider::CHATGPT];
            args.extend(account.as_deref());
            let mut tool = api_key::tool(&args)?;
            tool.stdin(Stdio::null()).stderr(Stdio::piped()).output()
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |app, _, cx| {
                match result {
                    Ok(out) if out.status.success() => app.tell("Signed out of ChatGPT."),
                    Ok(out) => app.fail(match reason(&String::from_utf8_lossy(&out.stderr)) {
                        said if said == UNFINISHED => "Could not sign out of ChatGPT.".into(),
                        said => said,
                    }),
                    Err(_) => app.fail("Could not find the bundled engine."),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_offers_what_fits_the_account_in_use() {
        let keys = "openai     not set\nanthropic  available  saved\n";
        let read = |accounts: &str| Account::read(&format!("{keys}{accounts}"));
        let labels = |account: &Account| {
            let labels = account.answers().into_iter().map(|(label, _)| label);
            labels.collect::<Vec<_>>()
        };
        for none in ["", "chatgpt    unknown    could not read accounts"] {
            let none = read(none);
            assert_eq!(none, Account::default());
            assert_eq!(labels(&none), ["Cancel", "Open browser"]);
            assert!(
                none.detail(None, false)
                    .starts_with("You are not signed in.")
            );
        }
        let two = read("chatgpt    account 1  signed in\nchatgpt    account 2  active");
        assert_eq!((two.number.as_deref(), two.signed_in), (Some("2"), true));
        assert_eq!(
            labels(&two),
            ["Cancel", "Sign in again", "Use another account", "Sign out"]
        );
        let out = read("chatgpt    account 1  signed out\nchatgpt    account 2  signed out");
        assert_eq!((out.number.as_deref(), out.signed_in), (Some("1"), false));
        assert_eq!(
            labels(&out),
            ["Cancel", "Open browser", "Use another account"]
        );
    }

    #[test]
    fn the_dialog_says_who_can_read_the_sign_in() {
        let detail = |system| Account::default().detail(Some("This needs one."), system);
        assert!(detail(false).starts_with("This needs one.\n\nYou are not signed in."));
        assert!(detail(false).contains("Programs running as you could read them"));
        assert!(!detail(true).contains("Programs running as you"));
        for text in [detail(false), detail(true)] {
            assert!(text.contains("never sees your password"));
            assert!(text.contains("your ChatGPT plan or credits"));
        }
    }

    #[test]
    fn a_failure_is_told_in_the_tools_words_unless_they_name_a_command() {
        let engine = include_str!("../../../../crates/axio-providers/src/provider/chatgpt/mod.rs");
        for (said, shared, producer, shown) in [
            (
                "ChatGPT plan access was not granted. Check your account and workspace permissions.",
                axio_protocol::words::GRANT,
                "Err(GRANT)",
                "ChatGPT plan access was not granted. Check your account and workspace permissions.",
            ),
            (
                "The ChatGPT account changed. Select the model again before sending.",
                axio_protocol::words::CHANGED,
                "Err(CHANGED)",
                "The ChatGPT account changed, so nothing was saved. For a second account, choose “Use another account”.",
            ),
            (
                "That ChatGPT account is unavailable. Check axio auth list.",
                axio_protocol::words::MISSING,
                "Err(MISSING)",
                "ChatGPT sign-in did not finish. Nothing was changed. Try again.",
            ),
        ] {
            assert_eq!(said, shared);
            assert!(engine.contains(producer), "{said}");
            assert_eq!(reason(&format!("An earlier notice.\n{said}\n\n")), shown);
        }
        assert_eq!(reason(""), UNFINISHED);
        assert_eq!(reason(&"a".repeat(301)), UNFINISHED);
    }

    #[cfg(unix)]
    #[test]
    fn a_sign_in_waits_until_the_tool_ends_or_is_told_to_stop() {
        let dir = crate::project::fixture();
        let run = |script: &str| {
            let mut tool = Process::new("/bin/sh");
            tool.args(["-c", script]).current_dir(&*dir);
            Attempt::start(&mut tool).unwrap()
        };
        let end = |attempt: &mut Attempt| {
            let limit = std::time::Instant::now() + Duration::from_secs(20);
            loop {
                if let Some(result) = attempt.result() {
                    return result;
                }
                assert!(std::time::Instant::now() < limit, "the tool did not end");
                thread::sleep(Duration::from_millis(2));
            }
        };
        assert_eq!(end(&mut run("read word; test \"$word\" = open")), Ok(()));
        let refused = &mut run("read word; echo 'ChatGPT sign-in was declined.' >&2; exit 1");
        assert_eq!(end(refused), Err("ChatGPT sign-in was declined.".into()));
        assert!(refused.waiting());
        // The rest of the input ends only when the window lets go.
        let mut open = run("read word; echo started > started; cat; exit 130");
        while !dir.join("started").exists() {
            thread::sleep(Duration::from_millis(2));
        }
        assert!(open.waiting() && open.result().is_none());
        open.cancel();
        assert!(!open.waiting());
        assert_eq!(end(&mut open), Err(UNFINISHED.into()));
        assert_eq!(open.result(), None);
        let missing = Attempt::start(&mut Process::new(dir.join("missing")));
        assert!(missing.is_err());
    }
}
