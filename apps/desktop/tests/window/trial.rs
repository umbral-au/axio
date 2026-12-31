pub mod access;
pub mod agent_choice;
pub mod agents;
mod aim;
pub mod changes;
mod chat_names;
mod choices;
mod covered;
pub mod deletion;
pub mod editor;
pub mod empty_chat;
pub mod history;
pub mod interaction;
mod keyboard;
pub mod launch;
mod lists;
mod lost;
mod message_box;
mod names;
mod narrow;
pub mod notify;
pub mod other_agents;
pub mod pictures;
pub mod place;
#[cfg(not(axio_appkit))]
mod presses;
pub mod pull_requests;
mod quit;
mod reopen;
mod restarts;
mod resume;
mod settings_page;
mod shell_keys;
pub mod sign_in;
pub mod stay;
mod stopping;
pub mod tables;
pub mod traces;
mod typing;
#[cfg(unix)]
mod unheard;
mod voice_settings;
pub mod worktree_removal;
pub mod worktree_setup;
pub mod worktree_trash;
use crate::runner::{checked, list_key, prepare_viewport};
// Dispatch only to the fixture window. No desktop input injection, clipboard
// access, live provider or microphone is needed.
use super::{Axio, Command};
use gpui::{AnyWindowHandle, AsyncApp, EntityInputHandler, Pixels, Size, WindowHandle, px};
#[cfg(feature = "voice-local")]
use voice_settings::voice_settings;

pub async fn run(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) -> bool {
    checked(async {
        prepare_viewport(handle.into(), target, cx).await;
        let option = std::env::args_os().nth(3).unwrap();
        let option = option.to_str().unwrap_or_default();
        match option {
            "--test-traces" => traces::run(handle, cx).await,
            "--test-interaction" => quit::interact(handle, target, cx).await,
            "--test-keyboard" | "--test-keyboard-presses" => {
                keyboard::run(handle, option, target, cx).await
            }
            "--test-other-agent" => {
                message_box::run(handle, target, cx).await;
                other_agents::run(handle, target, cx).await;
                notify::run(handle, cx).await;
            }
            #[cfg(feature = "voice-local")]
            "--test-voice-settings" => voice_settings(handle, cx).await,
            "--test-quit" | "--test-after-quit" => quit::run(handle, option, cx).await,
            "--test-tables" => tables::run(handle, cx).await,
            "--test-resume-all" => history::resume_all(handle, cx).await,
            "--test-resume" | "--test-resume-chat" => resume::run(handle, option, cx).await,
            "--test-history" => history::run(handle, cx).await,
            #[cfg(not(axio_appkit))]
            "--test-presses" => presses::run(handle, cx).await,
            "--test-access" => access::run(handle, cx).await,
            "--test-changes" => changes::run(handle, cx).await,
            "--test-chat-names" => chat_names::run(handle, cx),
            "--test-agent-choice" => agent_choice::run(handle, cx).await,
            "--test-agents" => agents::run(handle, cx).await,
            "--test-place" => place::run(handle, cx).await,
            "--test-choices" => choices::run(handle, cx).await,
            "--test-launch" => launch::run(handle, cx).await,
            "--test-lists" => lists::run(handle, cx).await,
            "--test-aim" => aim::run(handle, cx).await,
            "--test-lost" => lost::run(handle, cx).await,
            "--test-typing" => typing::run(handle, target, cx).await,
            "--test-names" => names::run(handle, cx).await,
            "--test-pictures" => pictures::run(handle, cx).await,
            "--test-empty-chat" => empty_chat::run(handle, cx).await,
            "--test-deletion" => deletion::run(handle, cx).await,
            "--test-shell-keys" => shell_keys::run(handle, target, cx).await,
            "--test-stopping" => stopping::run(handle, target, cx).await,
            "--test-sign-in" => sign_in::run(handle, cx).await,
            "--test-pull-requests" => pull_requests::run(handle, cx).await,
            "--test-worktree-removal" => worktree_removal::run(handle, cx).await,
            "--test-worktree-trash" => worktree_trash::run(handle, cx).await,
            "--test-worktree-setup" => worktree_setup::run(handle, cx).await,
            _ => reopen::run(handle, option, cx).await,
        }
        eprintln!("Window script completed.");
    })
    .await
}

fn scripted_review(project: &mut super::Project, fixture: &str) -> (u64, u64) {
    let engine =
        std::path::PathBuf::from(std::env::var_os("AXIO_TEST_ENGINE").expect("test engine"));
    let data = std::env::var_os("AXIO_DIR").unwrap();
    let script = std::path::Path::new(&data).join(fixture);
    assert!(script.is_file());
    let mut cmd = super::agent::command(&engine, &project.root, None, super::agent::Mode::Review);
    cmd.env_clear()
        .env("HOME", &data)
        .env("AXIO_DIR", &data)
        .env("AXIO_DEV_SCRIPT", script)
        .env("PATH", "/usr/bin:/bin");
    let a = &mut project.chat_mut().agent;
    let mode = super::agent::Mode::Review;
    a.start(cmd, mode, String::new(), "Check the proposed edit")
        .unwrap();
    pump_until(a, |a| a.pending_review().is_some());
    let (run, r) = a.pending_review().unwrap();
    (run, r.request)
}

fn pump_until(a: &mut super::agent::Agent, done: impl Fn(&super::agent::Agent) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !done(a) {
        assert!(
            a.running() && std::time::Instant::now() < end,
            "{}",
            a.activity()
        );
        a.pump();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Asks for the tree that a screen reader gets. Without this there is none, and
/// [`accessible`] has nothing to read.
#[cfg(target_os = "macos")]
fn request_tree() {
    unsafe extern "C" {
        fn axio_trial_request_tree();
    }
    // The trial runs on the main thread after the window opens.
    unsafe { axio_trial_request_tree() };
}

#[cfg(target_os = "macos")]
fn accessible(handle: WindowHandle<Axio>, cx: &mut AsyncApp, label: &str) -> serde_json::Value {
    let json = AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.debug_a11y_tree_json()
                .expect("active fixture accessibility tree")
        })
        .unwrap();
    let tree: serde_json::Value = serde_json::from_str(&json).unwrap();
    tree["nodes"]
        .as_object()
        .unwrap()
        .values()
        .map(|node| &node["aria"])
        .find(|node| node["label"].as_str().is_some_and(|s| s.starts_with(label)))
        .unwrap_or_else(|| panic!("missing accessible label {label}"))
        .clone()
}
