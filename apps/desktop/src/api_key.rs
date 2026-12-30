//! A provider's API key on its way from the clipboard to the bundled command
//! line tool, which keeps it where `axio auth set` always has. Desktop never
//! shows it, writes it down or puts it in a message.
use super::*;
use std::{
    io::{self, Write},
    process::{Command as Process, Stdio},
};

/// Shorter text on the clipboard is not a key.
const SHORTEST: usize = 20;
const LONGEST: usize = 4096;

const STORE: &str = if cfg!(target_os = "macos") {
    "the macOS Keychain"
} else if cfg!(windows) {
    "Windows Credential Manager"
} else {
    "a private, unencrypted file in its data folder"
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub variable: &'static str,
}

/// The providers whose key the command line tool can save.
pub const PROVIDERS: [Provider; 3] = [
    Provider {
        id: "openai",
        name: "OpenAI",
        variable: "OPENAI_API_KEY",
    },
    Provider {
        id: "anthropic",
        name: "Anthropic",
        variable: "ANTHROPIC_API_KEY",
    },
    Provider {
        id: "opencode-go",
        name: "OpenCode Go",
        variable: "OPENCODE_GO_API_KEY",
    },
];

pub fn provider(id: &str) -> Option<Provider> {
    PROVIDERS.into_iter().find(|p| p.id == id)
}

/// Where a provider's key comes from now.
#[derive(Debug, Default, PartialEq)]
struct Found {
    /// Absent when the tool could not tell.
    saved: Option<bool>,
    variable: bool,
}

impl Provider {
    // Reads the line of `axio auth list` that names this provider.
    fn found(self, list: &str) -> Found {
        let state = list.lines().find_map(|line| {
            let (id, state) = line.split_once(' ')?;
            (id == self.id).then(|| state.trim())
        });
        let Some(state) = state else {
            return Found::default();
        };
        let from = state.strip_prefix("available").unwrap_or_default().trim();
        let variable = from.split(", ").any(|part| part == self.variable);
        let saved = if from.split(", ").any(|part| part == "saved") {
            Some(true)
        } else {
            (variable || state == "not set").then_some(false)
        };
        Found { saved, variable }
    }

    fn detail(self, found: &Found, why: Option<&str>) -> String {
        let now = match found.saved {
            Some(true) => "A key is saved.",
            Some(false) => "No key is saved.",
            None => "Axio could not tell whether a key is saved.",
        };
        let mut detail = why.map_or(String::new(), |why| format!("{why}\n\n"));
        detail.push_str(now);
        if found.variable {
            detail.push_str(&format!(
                " {} is set and comes before a saved key.",
                self.variable
            ));
        }
        detail.push_str(&format!(
            "\n\nTo save one, copy it from the provider’s page and choose “Save from clipboard”. Axio keeps it in {STORE} and never shows it. This contacts nobody."
        ));
        if self.has_plan() {
            detail.push_str("\n\nIf you pay for ChatGPT, you can use that plan instead of a key. Choose “Use ChatGPT plan…”.");
        }
        detail
    }

    // OpenAI's models also come with a ChatGPT plan.
    fn has_plan(self) -> bool {
        self.id == "openai"
    }
}

#[derive(Clone, Copy)]
enum Answer {
    Cancel,
    Save,
    Remove,
    Plan,
}

/// The key in what was copied, if that can be one.
fn key(copied: &str) -> Option<&str> {
    let key = copied.trim();
    ((SHORTEST..=LONGEST).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()))
        .then_some(key)
}

pub fn tool(args: &[&str]) -> io::Result<Process> {
    let mut tool = Process::new(work::executable()?);
    #[cfg(windows)]
    work::default_interrupt(&mut tool);
    tool.args(args).stderr(Stdio::null());
    Ok(tool)
}

pub fn list() -> String {
    // It ends with a failure when one of the keys cannot be read, and still
    // says what it knows about the others.
    tool(&["auth", "list"])
        .and_then(|mut tool| tool.stdin(Stdio::null()).output())
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

// The key goes through a pipe. Other programs can see arguments and variables.
fn hand_over(mut tool: Process, key: &str) -> io::Result<()> {
    let mut tool = tool.stdin(Stdio::piped()).stdout(Stdio::null()).spawn()?;
    let sent = match tool.stdin.take() {
        Some(mut pipe) => pipe.write_all(key.as_bytes()),
        None => Err(io::ErrorKind::BrokenPipe.into()),
    };
    if tool.wait()?.success() {
        sent
    } else {
        Err(io::ErrorKind::Other.into())
    }
}

impl Axio {
    /// Asks what to do with a provider's key. `why` says what needs it.
    pub fn api_key(
        &mut self,
        provider: Provider,
        why: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let list = cx.background_executor().spawn(async { list() }).await;
            let found = provider.found(&list);
            let mut answers = vec![
                ("Cancel", Answer::Cancel),
                ("Save from clipboard", Answer::Save),
            ];
            if found.saved == Some(true) {
                answers.push(("Remove saved key", Answer::Remove));
            }
            if provider.has_plan() {
                answers.push(("Use ChatGPT plan…", Answer::Plan));
            }
            let asked = this.update_in(cx, |app, window, cx| {
                // Another question can have come first.
                if app.decision_pending(window) {
                    return None;
                }
                app.confirming = true;
                let choices: Vec<_> = answers
                    .iter()
                    .map(|(label, answer)| match answer {
                        Answer::Cancel => PromptButton::cancel(*label),
                        _ => PromptButton::new(*label),
                    })
                    .collect();
                Some(window.prompt(
                    PromptLevel::Info,
                    &format!("{} API key", provider.name),
                    Some(&provider.detail(&found, why.as_deref())),
                    &choices,
                    cx,
                ))
            });
            let Ok(Some(asked)) = asked else { return };
            let answer = asked.await.unwrap_or(0);
            let _ = this.update_in(cx, |app, window, cx| {
                app.confirming = false;
                match answers.get(answer).map(|(_, answer)| *answer) {
                    Some(Answer::Save) => app.save_key(provider, window, cx),
                    Some(Answer::Remove) => app.change_key(provider, None, window, cx),
                    Some(Answer::Plan) if sign_in::Account::read(&list).signed_in => {
                        let said = "Choose a model that uses your ChatGPT plan.";
                        app.choose_model(Some(said), window, cx);
                    }
                    Some(Answer::Plan) => app.sign_in(None, window, cx),
                    Some(Answer::Cancel) | None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for the key that the latest turn of this chat lacked.
    pub fn missing_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let agreed = self.project().chat().agent.consent.as_deref();
        if let Some(provider) = agreed.and_then(provider) {
            self.api_key(provider, None, window, cx);
        }
    }

    fn save_key(&mut self, provider: Provider, window: &mut Window, cx: &mut Context<Self>) {
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        match copied.as_deref().and_then(key) {
            Some(key) => self.change_key(provider, Some(key.to_owned()), window, cx),
            None => self.fail("The clipboard holds no key. Copy the whole key and try again."),
        }
    }

    /// Saves `key`, or removes the saved one.
    pub fn change_key(
        &mut self,
        provider: Provider,
        key: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Provider { id, name, .. } = provider;
        let done = if key.is_some() {
            format!("{name} key saved. It is still on your clipboard.")
        } else {
            format!("Saved {name} key removed.")
        };
        let work = cx.background_executor().spawn(async move {
            match key {
                Some(key) => hand_over(tool(&["auth", "set", id, "--stdin"])?, &key),
                None => hand_over(tool(&["auth", "remove", id])?, ""),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |app, _, cx| {
                match result {
                    Ok(()) => app.tell(done),
                    Err(_) => app.fail(format!(
                        "The {name} key was not changed. Axio could not write to {STORE}."
                    )),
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
    fn only_text_that_can_be_a_key_leaves_the_clipboard() {
        let made_up = "test-0123456789-abcdef";
        assert_eq!(key(&format!(" {made_up}\r\n")), Some(made_up));
        assert!(key(&"k".repeat(LONGEST)).is_some());
        for wrong in [
            "",
            "too-short",
            "a whole sentence from another page",
            "test-0123456789\nabcdef-0123456789",
            "test-0123456789-abcdéf",
            &"k".repeat(LONGEST + 1),
        ] {
            assert_eq!(key(wrong), None, "{}", wrong.len());
        }
    }

    #[test]
    fn the_dialog_says_where_a_key_comes_from() {
        let list = "openai     available  OPENAI_API_KEY, saved\nanthropic  available  saved\nopencode-go not set\nchatgpt    account 1  active";
        let [openai, anthropic, opencode] = PROVIDERS;
        let found = |saved, variable| Found { saved, variable };
        assert_eq!(openai.found(list), found(Some(true), true));
        assert_eq!(anthropic.found(list), found(Some(true), false));
        assert_eq!(opencode.found(list), found(Some(false), false));
        let one = |state: &str| openai.found(&format!("openai     {state}"));
        assert_eq!(one("available  OPENAI_API_KEY"), found(Some(false), true));
        let unknown = one("unknown    could not read the saved key");
        assert_eq!(unknown, found(None, false));
        assert_eq!(openai.found(""), found(None, false));
        let detail = openai.detail(&openai.found(list), Some("This needs a key."));
        assert!(detail.starts_with("This needs a key.\n\nA key is saved. OPENAI_API_KEY is set"));
        assert!(
            !anthropic
                .detail(&anthropic.found(list), None)
                .contains("comes before")
        );
    }

    #[test]
    fn the_command_line_tool_knows_the_same_providers() {
        let auth = include_str!("../../cli/src/auth.rs");
        let expected = [
            ("openai", "OpenAI", "OPENAI_API_KEY"),
            ("anthropic", "Anthropic", "ANTHROPIC_API_KEY"),
            ("opencode-go", "OpenCode Go", "OPENCODE_GO_API_KEY"),
        ];
        assert_eq!(PROVIDERS.map(|p| (p.id, p.name, p.variable)), expected);
        for (id, _, variable) in expected {
            let line = format!("{id:<10} available  {variable}");
            assert_eq!(
                provider(id).unwrap().found(&line),
                Found {
                    saved: Some(false),
                    variable: true
                }
            );
        }
        for p in PROVIDERS {
            for text in [p.id, p.name, p.variable] {
                assert!(auth.contains(&format!("\"{text}\"")), "{text}");
            }
            assert_eq!(provider(p.id), Some(p));
        }
        assert_eq!(provider("chatgpt"), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_key_goes_through_a_pipe_and_a_refusal_is_noticed() {
        let dir = crate::project::fixture();
        let made_up = "test-0123456789-abcdef";
        let run = |script: &str| {
            let mut tool = Process::new("/bin/sh");
            tool.args(["-c", script]).current_dir(&*dir);
            hand_over(tool, made_up)
        };
        run("cat > arrived").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("arrived")).unwrap(),
            made_up
        );
        assert!(run("cat > /dev/null; exit 1").is_err());
    }

    // Elsewhere this would reach the user's own key store.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires locally built engine"]
    fn the_command_line_tool_keeps_and_removes_a_key() {
        let data = crate::project::fixture();
        let tool = |args: &[&str]| {
            let mut tool = Process::new(std::env::var_os("AXIO_TEST_ENGINE").unwrap());
            tool.args(args)
                .env_clear()
                .env("HOME", &*data)
                .env("AXIO_DIR", &*data);
            tool
        };
        let saved = || {
            let out = tool(&["auth", "list"]).output().unwrap();
            let list = String::from_utf8(out.stdout).unwrap();
            assert!(!list.contains("0123456789"));
            PROVIDERS.map(|p| p.found(&list).saved.unwrap())
        };
        assert_eq!(saved(), [false; 3]);
        let set = tool(&["auth", "set", "anthropic", "--stdin"]);
        hand_over(set, "test-0123456789-abcdef").unwrap();
        assert_eq!(saved(), [false, true, false]);
        hand_over(tool(&["auth", "remove", "anthropic"]), "").unwrap();
        assert_eq!(saved(), [false; 3]);
    }
}
