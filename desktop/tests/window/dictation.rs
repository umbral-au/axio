//! Hold the dictation key in a hidden window. No microphone is opened.
use super::list_key;
use crate::voice::{Effect, Mode};
use crate::{Axio, Command};
use gpui::{AnyWindowHandle, AsyncApp, Keystroke, WindowHandle};

fn key(handle: WindowHandle<Axio>, cx: &mut AsyncApp, name: &'static str, down: bool) {
    let keystroke = Keystroke::parse(name).unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                if down {
                    gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                        keystroke,
                        is_held: false,
                        prefer_character_input: false,
                    })
                } else {
                    gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke })
                },
                cx,
            );
            w.draw(cx).clear(cx);
        })
        .unwrap();
}

// The user's own words are added in one field and written into the draft.
fn own_words(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::DictationWords, w, cx);
            app.field.set("tide tables = TideTables", 31, 24, "", cx);
            app.choose(w, cx);
            assert!(app.picker.as_ref().is_some_and(|p| p.is_dictionary()));
            assert!(app.writing.words.len() == 1 && app.field.text().is_empty());
            app.act(Command::CancelField, w, cx);
            assert!(app.picker.is_none());
            app.editor.set("fix the", 3, 7, "hold", cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            let now = app.target();
            let id = app.voice.begin(Mode::Dictate, now, false).unwrap();
            app.voice.release(Mode::Dictate, now, false).unwrap();
            let effect = app.voice.event(id, 1, true, now, "Um, tide tables.");
            app.apply_voice(effect, false, false, w, cx);
            assert_eq!(app.editor.text(), "fix the TideTables.");
            app.editor.set("", 3, 0, "hold", cx);
        })
        .unwrap();
}

// The key works in the ordinary prompt, without choosing voice first.
pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let project = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap()).join("hold");
    std::fs::create_dir_all(&project).unwrap();
    handle
        .update(cx, |app, w, cx| {
            if app.voice_controls {
                app.act(Command::ToggleVoice, w, cx);
            }
            assert!(app.open(&project, w, cx) && app.index != 0);
            app.space_key = true;
            app.editor.set("a draft", 3, 7, "hold", cx);
            app.focus_editor(w, cx);
            cx.notify();
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    let idle = |app: &Axio| app.voice.active.is_none() && app.voice_message.is_none();

    // A tap leaves nothing behind. Neither do its repeats once it came up.
    key(handle, cx, "ctrl-space", true);
    key(handle, cx, "ctrl-space", true);
    handle
        .read_with(cx, |app, _| {
            assert!(app.voice.by_key() && app.voice.holding(Mode::Dictate) && app.key_down);
        })
        .unwrap();
    key(handle, cx, "ctrl-space", false);
    handle
        .read_with(cx, |app, _| {
            assert!(idle(app) && !app.key_down && app.editor.text() == "a draft");
        })
        .unwrap();

    // Another key makes it a shortcut, which ends the hold without a word.
    key(handle, cx, "ctrl-space", true);
    key(handle, cx, "ctrl-a", true);
    handle.read_with(cx, |app, _| assert!(idle(app))).unwrap();
    key(handle, cx, "ctrl-space", true);
    handle
        .read_with(cx, |app, _| assert!(idle(app), "a repeat began a new hold"))
        .unwrap();
    key(handle, cx, "ctrl-space", false);

    key(handle, cx, "ctrl-space", true);
    let id = handle
        .read_with(cx, |app, _| app.voice.active.unwrap().id)
        .unwrap();
    cx.background_executor()
        .timer(std::time::Duration::from_millis(250))
        .await;
    key(handle, cx, "ctrl-space", false);
    handle
        .update(cx, |app, w, cx| {
            assert!(app.voice.transcribing());
            // The window can go on. The words then have no place to go.
            app.act(Command::Sidebar, w, cx);
            assert!(app.voice.transcribing() && app.voice_message.is_none());
            let mut now = app.target();
            now.stamp += 1;
            let effect = app.voice.event(id, 1, true, now, "tide tables");
            assert_eq!(effect, Effect::Keep("tide tables"));
            app.apply_voice(effect, false, false, w, cx);
            app.act(Command::Sidebar, w, cx);
            assert!(matches!(app.voice_message, Some(crate::VoiceMessage::Kept)));
            assert_eq!(app.kept_words.as_deref(), Some("Tide tables."));
            assert_eq!(app.editor.text(), "a draft");
            app.act(Command::Commands, w, cx);
            let offered = |app: &Axio| {
                let entries = &app.picker.as_ref().unwrap().entries;
                entries
                    .iter()
                    .any(|e| matches!(e.command, Command::KeptWords(true)))
            };
            assert!(offered(app));
            app.act(Command::KeptWords(false), w, cx);
            assert!(idle(app) && app.kept_words.is_none());
            app.act(Command::Commands, w, cx);
            assert!(!offered(app));
            app.editor.set("", 3, 0, "hold", cx);
        })
        .unwrap();
    list_key(handle, cx, "escape");
    own_words(handle, cx);
    // The scratchpad takes words too.
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Project(0), w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    key(handle, cx, "ctrl-space", true);
    handle
        .read_with(cx, |app, _| assert!(app.index == 0 && app.voice.by_key()))
        .unwrap();
    key(handle, cx, "ctrl-space", false);
    eprintln!("Dictation key passed.");
}
