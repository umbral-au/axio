#[cfg(feature = "voice-local")]
use super::{AnyWindowHandle, AsyncApp, Axio, Command, WindowHandle, interaction, list_key};
#[cfg(feature = "voice-local")]
use crate::{settings, voice};

#[cfg(feature = "voice-local")]
pub(super) async fn voice_settings(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    assert!(crate::speech::conversation_sample() && !crate::speech::microphone());
    handle
        .update(cx, |app, window, cx| {
            assert!(!app.voice_controls);
            app.act(Command::Voice(voice::Command::Toggle), window, cx);
            assert!(app.voice_controls && app.voice.active.is_none() && !app.recording);
            app.act(Command::Voice(voice::Command::Toggle), window, cx);
            assert!(!app.voice_controls && !app.recording && !app.replies.busy());
            app.act(Command::Voice(voice::Command::Toggle), window, cx);
            app.act(
                Command::Settings(settings::Command::SavePreferences),
                window,
                cx,
            );
            app.act(
                Command::Voice(voice::Command::ToggleShortReplies),
                window,
                cx,
            );
            assert!(app.replies.short);
            app.load_preferences();
            assert!(!app.replies.short && app.voice.active.is_none() && !app.recording);
            app.act(
                Command::Settings(settings::Command::ClearPreferences),
                window,
                cx,
            );

            // Another action ends a hold. It reports the loss once, and the
            // next action clears it.
            let here = crate::voice::Target {
                project: app.index,
                chat: 0,
                stamp: 1,
                turn: None,
                project_turn: None,
            };
            app.voice
                .begin(crate::voice::Mode::Dictate, here, false)
                .unwrap();
            app.act(Command::Sidebar, window, cx);
            assert!(app.voice.active.is_none() && !app.recording);
            assert!(matches!(
                &app.voice_message,
                Some(crate::VoiceMessage::Text(text)) if text.starts_with("Dictation cancelled.")
            ));
            app.act(Command::Sidebar, window, cx);
            assert!(app.voice_message.is_none());
            app.voice.start_conversation(here).unwrap();
            app.act(
                Command::Voice(voice::Command::Input(crate::voice::Input::Toggle(
                    crate::voice::Mode::Dictate,
                ))),
                window,
                cx,
            );
            assert!(app.notice.text.contains("End the conversation"));
            app.drop_voice();
            assert!(
                app.notice.text.is_empty(),
                "stale instructions after mic closed"
            );
        })
        .unwrap();
    assert!(
        crate::speech::has_echo_control(),
        "the fixture must exercise configured paths"
    );
    list_key(handle, cx, crate::keys::hint("cmd-,", "ctrl-,"));
    handle
        .update(cx, |app, w, cx| {
            let settings = app.settings_page().unwrap();
            assert!(app.settings_open() && settings.search.focused(w, cx));
            assert!(
                !app.setting_sections()
                    .into_iter()
                    .flat_map(|s| s.rows)
                    .any(|e| matches!(
                        e.command,
                        Command::Voice(voice::Command::ToggleInterruption)
                    )),
                "a generated conversation has no interruption input"
            );
        })
        .unwrap();
    type On = fn(&Axio) -> bool;
    let rows: [(_, _, _, On); 3] = [
        // They are on since the first step.
        ("Local voice controls", "Off", "On", |app| {
            !app.voice_controls
        }),
        ("Spoken reply length", "Short", "Standard", |app| {
            app.replies.short
        }),
        ("Spoken replies", "Muted", "On", |app| app.replies.muted),
    ];
    for (query, first, second, chosen) in rows {
        super::settings_page::search(handle, cx, query);
        for (on, expected) in [(true, first), (false, second)] {
            if !on {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(125))
                    .await;
            }
            list_key(handle, cx, "enter");
            handle
                .update(cx, |app, w, cx| {
                    assert!(
                        app.page
                            .as_ref()
                            .unwrap()
                            .list
                            .focused_index(w, cx)
                            .is_some()
                    );
                    assert_eq!(super::settings_page::value(app, query), expected);
                    assert_eq!(chosen(app), on);
                    assert!(!app.recording && !app.replies.busy() && app.voice.active.is_none());
                    assert!(app.voice.hands_free.is_none() && app.editor.text().is_empty());
                })
                .unwrap();
        }
    }
    list_key(handle, cx, "escape");
    handle
        .read_with(cx, |app, _| assert!(!app.covered()))
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Voice(voice::Command::Setup), w, cx);
            assert!(app.confirming && w.has_active_prompt());
            assert!(!app.may_close(w, cx));
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    list_key(handle, cx, "escape");
    interaction::wait_for_answer(handle, cx).await;
    handle
        .update(cx, |app, w, _| {
            assert!(!w.has_active_prompt() && !app.recording && app.voice.active.is_none());
        })
        .unwrap();
    eprintln!(
        "Voice settings passed. Playback preferences changed without starting input or a reply."
    );
}
