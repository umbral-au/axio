//! Questions that the system shows itself, such as a file panel. macOS puts a
//! hidden window on the screen for one, so a trial never asks them.
use gpui::{App, PromptButton, PromptLevel, Window};
use std::ffi::OsString;

pub fn trial(mut args: impl Iterator<Item = OsString>) -> bool {
    cfg!(feature = "navigation-trial") && args.nth(1).is_some_and(|arg| arg == "--window-trial")
}

pub fn allowed() -> bool {
    !trial(std::env::args_os())
}

// Linux has no native question, and a trial must not use the one of macOS.
pub fn draw_questions(cx: &mut App) {
    #[cfg(any(target_os = "linux", feature = "navigation-trial"))]
    if cfg!(target_os = "linux") || !allowed() {
        cx.set_prompt_builder(crate::decision::prompt);
    }
    #[cfg(not(any(target_os = "linux", feature = "navigation-trial")))]
    let _ = cx;
}

/// A button and what pressing it means. The one that changes nothing is `None`.
pub type Offer<T> = (Option<T>, &'static str);

/// Asks, and gives what the pressed button stands for.
pub fn choose<T: Copy + 'static>(
    level: PromptLevel,
    title: &str,
    detail: &str,
    offers: Vec<Offer<T>>,
    window: &mut Window,
    cx: &mut App,
) -> impl Future<Output = Option<T>> + use<T> {
    let buttons: Vec<_> = offers
        .iter()
        .map(|(means, label)| match means {
            None => PromptButton::cancel(*label),
            Some(_) => PromptButton::new(*label),
        })
        .collect();
    let answer = window.prompt(level, title, Some(detail), &buttons, cx);
    async move { meant(&offers, answer.await.ok()) }
}

// The buttons vary with what a question can offer, so a number alone would
// mean one thing here and another there.
fn meant<T: Copy>(offers: &[Offer<T>], pressed: Option<usize>) -> Option<T> {
    offers.get(pressed?)?.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_what_its_button_says_and_nothing_else() {
        let offers = [(None, "Cancel"), (Some('a'), "Close"), (Some('b'), "Keep")];
        assert_eq!(meant(&offers, Some(1)), Some('a'));
        assert_eq!(meant(&offers, Some(2)), Some('b'));
        // The same number, once the question had one button less.
        let fewer = [(None, "Cancel"), (Some('b'), "Keep")];
        assert_eq!(meant(&fewer, Some(1)), Some('b'));
        for nothing in [None, Some(0), Some(2)] {
            assert_eq!(meant(&fewer, nothing), None);
        }
    }

    #[test]
    fn only_a_trial_build_started_as_a_trial_is_one() {
        let started = |args: &[&str]| trial(args.iter().map(OsString::from));
        let build = cfg!(feature = "navigation-trial");
        assert_eq!(started(&["axio", "--window-trial", "-"]), build);
        assert!(!started(&["axio"]) && !started(&["axio", "project"]));
        assert!(!started(&["axio", "project", "--window-trial"]));
    }

    // Each one would bring a trial's window on the screen.
    #[test]
    fn nothing_asks_through_the_system_without_checking_for_a_trial() {
        let calls = [
            ".prompt_for_paths(",
            ".prompt_for_new_path(",
            "axio_microphone_ask() }",
        ];
        let native = [
            "NSAlert",
            "NSOpenPanel",
            "NSSavePanel",
            "beginSheet",
            "runModal",
        ];
        let mut folders = vec![std::path::PathBuf::from("src")];
        let mut found = 0;
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                if path.ends_with("ask.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                let asks: usize = calls.iter().map(|call| text.matches(call).count()).sum();
                assert_eq!(text.matches("ask::allowed()").count(), asks, "{path:?}");
                found += asks;
                assert!(!native.iter().any(|name| text.contains(name)), "{path:?}");
            }
        }
        assert_eq!(found, calls.len() + 2);
    }
}
