//! Hold the dictation key in a hidden window. The sound, the words and the
//! speech model are made up, and no microphone or connection is opened.
use super::list_key;
use super::navigation::clicks::drawn;
use crate::speech_model::Status;
use crate::voice::{Effect, Mode};
use crate::{Axio, Command, VoiceMessage, chats, files, prompt, turns, voice};
use dictation::Ended;
use gpui::{AnyWindowHandle, AsyncApp, Context, Keystroke, Window, WindowHandle, px};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

async fn until(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    what: &str,
    ready: impl Fn(&Axio) -> bool,
) {
    for _ in 0..500 {
        if handle.read_with(cx, |app, _| ready(app)).unwrap() {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    panic!("no {what}");
}

// A keyboard sends Ctrl on its own before Space.
fn key(handle: WindowHandle<Axio>, cx: &mut AsyncApp, name: &'static str, down: bool) {
    if down && name == "ctrl-space" {
        control(handle, cx, true);
    }
    alone(handle, cx, name, down);
}

fn alone(handle: WindowHandle<Axio>, cx: &mut AsyncApp, name: &'static str, down: bool) {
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

fn control(handle: WindowHandle<Axio>, cx: &mut AsyncApp, down: bool) {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            let modifiers = gpui::Modifiers {
                control: down,
                ..Default::default()
            };
            w.dispatch_event(
                gpui::PlatformInput::ModifiersChanged(gpui::ModifiersChangedEvent {
                    modifiers,
                    capslock: Default::default(),
                }),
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
            app.act(Command::Voice(voice::Command::Words), w, cx);
            app.field.set(
                "tide tables = TideTables",
                (31, "Dictation words"),
                24,
                "",
                cx,
            );
            app.choose(w, cx);
            let list = app.picker.as_ref().unwrap();
            assert!(list.shown::<voice::dictionary::Words>().is_some());
            assert!(app.writing.words.len() == 1 && app.field.text().is_empty());
            app.act(Command::CancelField, w, cx);
            assert!(app.picker.is_none());
            app.editor
                .set("fix the", (3, "Agent prompt"), 7, "hold", cx);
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
            app.apply_voice(effect, false, Ended::Released, w, cx);
            assert_eq!(app.editor.text(), "fix the TideTables.");
            app.editor.set("", (3, "Agent prompt"), 0, "hold", cx);
        })
        .unwrap();
}

// The first hold offers the speech model. Nothing arrives before the click.
async fn first_time(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    key(handle, cx, "ctrl-space", true);
    until(handle, cx, "offer", |app| app.voice.active.is_none()).await;
    key(handle, cx, "ctrl-space", false);
    handle
        .read_with(cx, |app, _| {
            assert!(matches!(app.voice_message, Some(VoiceMessage::Model)));
            assert_eq!(app.speech.model.status(), Status::Missing(None));
            assert_eq!(app.model_action(), (Some("Download"), true));
        })
        .unwrap();
    // What it says starts under the text of the draft.
    let left = |cx: &mut AsyncApp, id: &'static str| drawn(handle, cx, &id.into()).unwrap().left();
    let text = left(cx, "draft") + px(crate::editor::TEXT_LEFT);
    assert_eq!(left(cx, "voice-feedback"), text);
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Voice(voice::Command::FetchModel(true)), w, cx);
        })
        .unwrap();
    until(handle, cx, "speech model", |app| {
        app.speech.model.status() == Status::Ready
    })
    .await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.model_message().starts_with("Ready."));
            assert_eq!(app.model_action().0, None);
            assert_eq!(app.editor.text(), "a draft");
            app.act(Command::Sidebar, w, cx);
            app.act(Command::Sidebar, w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
}

// Hold, speak, release: the words follow the draft.
async fn speak(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let expected = handle
        .read_with(cx, |app, _| {
            let words = app.writing.write("um, tide tables", "a draft", 7..7);
            format!("a draft{words}")
        })
        .unwrap();
    assert!(expected.contains(" tide tables") && !expected.contains("um"));
    say(handle, cx).await;
    handle
        .update(cx, |app, _, cx| {
            assert!(!app.recording && app.kept_words.is_none());
            assert_eq!(app.editor.text(), expected);
            app.editor
                .set("a draft", (3, "Agent prompt"), 7, "hold", cx);
        })
        .unwrap();
}

// Sends in each way there is, and nothing may go out, stop the recording or
// lose a word.
fn send_waits(handle: WindowHandle<Axio>, cx: &mut AsyncApp, why: &str, name: &'static str) {
    let held = |app: &Axio| {
        assert_eq!(app.notice.text, why);
        assert!(app.voice.active.is_some(), "what was said is gone");
        assert!(app.checking.is_none(), "the draft went out");
        assert_eq!(app.editor.text(), "a draft");
    };
    handle
        .update(cx, |app, w, cx| {
            for cmd in [
                Command::Turns(turns::Command::Ask),
                Command::Prompt(prompt::Command::QueueFollowUp),
                Command::Prompt(prompt::Command::ReusePrompt(1, true)),
            ] {
                app.notice.settle();
                app.act(cmd, w, cx);
                held(app);
            }
            app.notice.settle();
        })
        .unwrap();
    key(handle, cx, name, true);
    key(handle, cx, name, false);
    handle
        .update(cx, |app, _, _| {
            held(app);
            app.notice.settle();
        })
        .unwrap();
}

// The draft goes out with what is being said, not before. Each way to send has
// a recording of its own, because the words come as soon as anything waits.
async fn send_while_speaking(handle: WindowHandle<Axio>, name: &'static str, cx: &mut AsyncApp) {
    let always = crate::keys::hint("cmd-enter", "ctrl-enter");
    key(handle, cx, "ctrl-space", true);
    handle
        .update(cx, |app, w, cx| {
            let id = app.voice.active.unwrap().id;
            app.start_dictation(id, w, cx);
        })
        .unwrap();
    until(handle, cx, "recording", |app| app.recording).await;
    // The box has had the keyboard for long enough by then.
    cx.background_executor()
        .timer(Duration::from_millis(800))
        .await;
    send_waits(handle, cx, "Still recording what you say.", always);
    // A second Return that comes sooner passes for a repeat.
    cx.background_executor()
        .timer(Duration::from_millis(150))
        .await;
    handle
        .read_with(cx, |app, _| assert!(app.recording, "the recording stopped"))
        .unwrap();
    // Control ends a hold at once, so the words can't be there yet.
    control(handle, cx, true);
    control(handle, cx, false);
    let writing = "Still writing down what you said.";
    send_waits(handle, cx, writing, name);
    key(handle, cx, "ctrl-space", false);
    until(handle, cx, "words", |app| app.voice.active.is_none()).await;
    handle
        .update(cx, |app, _, cx| {
            let text = app.editor.text();
            assert!(text.starts_with("a draft") && text.contains("tide tables"));
            cx.notify();
        })
        .unwrap();
    // Nobody has read them yet.
    let sent = |handle: WindowHandle<Axio>, cx: &mut AsyncApp| {
        key(handle, cx, "enter", true);
        key(handle, cx, "enter", false);
        handle
            .update(cx, |app, _, _| app.checking.take().is_some())
            .unwrap()
    };
    assert!(!sent(handle, cx), "words that just came were sent");
    cx.background_executor()
        .timer(Duration::from_millis(800))
        .await;
    assert!(sent(handle, cx), "Return did not send the words");
    handle
        .update(cx, |app, _, cx| {
            app.editor
                .set("a draft", (3, "Agent prompt"), 7, "hold", cx);
            app.voice_message = None;
            app.notice.settle();
        })
        .unwrap();
    until(handle, cx, "release", |app| !app.space.down()).await;
}

async fn say(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    key(handle, cx, "ctrl-space", true);
    handle
        .update(cx, |app, w, cx| {
            let id = app.voice.active.unwrap().id;
            app.start_dictation(id, w, cx);
        })
        .unwrap();
    until(handle, cx, "recording", |app| app.recording).await;
    // A shorter hold is a tap, which writes nothing.
    cx.background_executor()
        .timer(Duration::from_millis(250))
        .await;
    key(handle, cx, "ctrl-space", false);
    until(handle, cx, "words", |app| app.voice.active.is_none()).await;
}

/// Makes the window narrow, and does this in the same event. The frame on screen
/// still shows the file beside the chat then, and takes clicks.
async fn before_a_frame<T: 'static>(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    does: impl FnOnce(&mut Axio, &mut Window, &mut Context<Axio>) -> T + 'static,
) -> T {
    let mut does = Some(does);
    let done = Rc::new(Cell::new(None));
    let mark = done.clone();
    let (watch, size) = handle
        .update(cx, |_, w, cx| {
            let watch = cx.observe_window_bounds(w, move |app, w, cx| {
                if app.compact(w)
                    && let Some(does) = does.take()
                {
                    mark.set(Some(does(app, w, cx)));
                }
            });
            (watch, gpui::size(px(800.), w.viewport_size().height))
        })
        .unwrap();
    super::prepare_viewport(handle.into(), size, cx).await;
    drop(watch);
    done.take().expect("the window did not tell its new size")
}

// The dictation looks on a timer of its own, which can come before the next
// frame. It must not change what a click there gets. Words that arrive so early
// belong in the draft they were spoken for, and never in the file. Somebody who
// left that draft meanwhile can copy them.
async fn before_the_chat_is_drawn(
    handle: WindowHandle<Axio>,
    then: &'static str,
    cx: &mut AsyncApp,
) -> bool {
    // Without a draft "Save copy…" says so, unless it takes the file.
    let (index, chat) = handle
        .update(cx, |app, w, cx| {
            app.editor.set("", (3, "Agent prompt"), 0, "hold", cx);
            app.layout.sidebar = false;
            let open = files::Command::Open("tide.txt".into());
            app.act(Command::Files(open), w, cx);
            app.focus_editor(w, cx);
            (app.index, app.project().selected)
        })
        .unwrap();
    key(handle, cx, "ctrl-space", true);
    handle
        .update(cx, |app, w, cx| {
            let id = app.voice.active.unwrap().id;
            app.start_dictation(id, w, cx);
        })
        .unwrap();
    until(handle, cx, "recording", |app| app.recording).await;
    cx.background_executor()
        .timer(Duration::from_millis(250))
        .await;
    let file = before_a_frame(handle, cx, move |app, w, cx| {
        let id = app.voice.active.unwrap().id;
        app.dictation_step(id, w, cx);
        let up = voice::Command::Input(voice::Input::KeyUp);
        app.act(Command::Voice(up), w, cx);
        match then {
            "another chat" => app.act(Command::Chats(chats::Command::New), w, cx),
            "another project" => app.act(Command::Chats(chats::Command::Project(0)), w, cx),
            _ => {}
        }
        let end = Instant::now() + Duration::from_secs(5);
        while app.dictation_step(id, w, cx) && then != "a click" && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        if then == "a click" {
            app.act(Command::Files(files::Command::CopyTo), w, cx);
        } else {
            assert!(app.voice.active.is_none(), "the words did not come");
        }
        app.project().editing() && app.notice.problem.take().is_none()
    })
    .await;
    let left = then.starts_with("another");
    key(handle, cx, "ctrl-space", false);
    until(handle, cx, "words", |app| app.voice.active.is_none()).await;
    until(handle, cx, "release", |app| !app.space.down()).await;
    handle
        .update(cx, |app, w, cx| {
            // They start a sentence here.
            let words = app.editor.text().to_lowercase();
            let kept = app.kept_words.take().unwrap_or_default().to_lowercase();
            if left {
                assert!(app.index != index || app.project().selected != chat);
                assert!(kept.contains("tide tables") && !words.contains("tide"));
                let show = chats::Command::Show(index, chat);
                app.act(Command::Chats(show), w, cx);
                assert!(app.editor.text().is_empty(), "{then}");
            } else {
                assert_eq!(words.matches("tide tables").count(), 1, "{words:?}");
                assert!(kept.is_empty() && app.has_chat(w));
                assert!(app.project().dock.is_none(), "{then}");
            }
            assert_eq!(app.project().buffers["tide.txt"].text, "low\n", "{then}");
            app.voice_message = None;
        })
        .unwrap();
    file || left
}

// Before the next frame too, the voice may go on only if the chat stays.
async fn allowed_before_a_frame(
    handle: WindowHandle<Axio>,
    in_chat: bool,
    cx: &mut AsyncApp,
) -> bool {
    handle
        .update(cx, |app, w, cx| {
            let open = files::Command::Open("tide.txt".into());
            app.act(Command::Files(open), w, cx);
            if in_chat {
                app.focus_editor(w, cx);
            } else {
                app.focus_surface(w, cx);
            }
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    handle
        .update(cx, |app, w, _| {
            assert!(app.project().editing() && app.has_chat(w))
        })
        .unwrap();
    let allowed = before_a_frame(handle, cx, |app, w, cx| {
        let by_key = app.can_dictate(w, cx);
        // A button asks for more. Nothing listens here.
        #[cfg(feature = "voice-local")]
        {
            app.voice_controls = true;
            let now = app.target();
            if now.stamp != 0 {
                app.voice.begin(Mode::Dictate, now, false).unwrap();
            }
            assert_eq!(app.voice_allowed(w, cx), by_key, "with a button");
            app.voice.cancel();
            app.voice_controls = false;
        }
        by_key
    })
    .await;
    allowed == in_chat
}

// The window gets too narrow for the chat and the file beside it. The chat stays
// in front, so what is being said goes on into the message box.
async fn window_shrinks(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let window = AnyWindowHandle::from(handle);
    let before = window.update(cx, |_, w, _| w.viewport_size()).unwrap();
    // On Windows the first new size makes even a hidden window the active one,
    // and GPUI then tells that no Control is down. That would end the hold.
    for width in [px(800.), before.width] {
        super::prepare_viewport(window, gpui::size(width, before.height), cx).await;
    }
    let root = handle
        .update(cx, |app, w, cx| {
            let root = app.project().root.clone();
            std::fs::write(root.join("tide.txt"), "low\n").unwrap();
            app.layout.sidebar = false;
            let open = files::Command::Open("tide.txt".into());
            app.act(Command::Files(open), w, cx);
            app.focus_editor(w, cx);
            assert!(app.project().editing() && app.has_chat(w));
            root
        })
        .unwrap();
    key(handle, cx, "ctrl-space", true);
    handle
        .update(cx, |app, w, cx| {
            let id = app.voice.active.unwrap().id;
            app.start_dictation(id, w, cx);
        })
        .unwrap();
    until(handle, cx, "recording", |app| app.recording).await;
    super::prepare_viewport(window, gpui::size(px(800.), before.height), cx).await;
    // It looks every few milliseconds whether it may go on.
    cx.background_executor()
        .timer(Duration::from_millis(250))
        .await;
    handle
        .update(cx, |app, w, _| {
            assert!(app.recording, "the narrow window ended the dictation");
            assert!(app.has_chat(w), "the file covers the chat");
        })
        .unwrap();
    key(handle, cx, "ctrl-space", false);
    until(handle, cx, "words", |app| app.voice.active.is_none()).await;
    super::prepare_viewport(window, before, cx).await;
    handle
        .update(cx, |app, w, cx| {
            let text = app.editor.text();
            assert!(text.starts_with("a draft") && text.contains("tide tables"));
            assert_eq!(app.document.text(), "low\n");
            assert!(app.project().editing() && app.editor.focused(w, cx));
        })
        .unwrap();
    let mut wrong = Vec::new();
    for then in ["a click", "words", "another chat", "another project"] {
        let kept = before_the_chat_is_drawn(handle, then, cx).await;
        eprintln!("The frame on screen keeps its file, {then}: {kept}");
        wrong.extend((!kept).then_some(then));
        super::prepare_viewport(window, before, cx).await;
    }
    for in_chat in [true, false] {
        let right = allowed_before_a_frame(handle, in_chat, cx).await;
        eprintln!("The voice before the next frame, in the chat {in_chat}: {right}");
        wrong.extend((!right).then_some("the voice"));
        super::prepare_viewport(window, before, cx).await;
    }
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.project_mut().dock = None;
            app.layout.sidebar = true;
            app.editor
                .set("a draft", (3, "Agent prompt"), 7, "hold", cx);
            app.voice_message = None;
        })
        .unwrap();
    assert!(wrong.is_empty(), "wrong before the next frame: {wrong:?}");
    std::fs::remove_file(root.join("tide.txt")).unwrap();
}

// X11 can report a repeat as a release and then a press. It can also lose
// the release of Space when Control comes up with it.
async fn repeats_come_apart(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let hold = |app: &Axio| app.voice.active.map(|h| h.id);
    key(handle, cx, "ctrl-space", true);
    let first = handle.read_with(cx, |app, _| hold(app)).unwrap();
    key(handle, cx, "ctrl-space", false);
    key(handle, cx, "ctrl-space", true);
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    let same = handle.read_with(cx, |app, _| hold(app)).unwrap();
    assert!(first.is_some() && first == same, "a repeat ended the hold");
    control(handle, cx, true);
    control(handle, cx, false);
    until(handle, cx, "end", |app| !app.voice.holding(Mode::Dictate)).await;
    // A hold is a tap only below 180 ms. A busy computer takes longer for this
    // one, and no other begins until its words are there. Only the keys matter.
    handle.update(cx, |app, _, _| app.cancel_voice()).unwrap();
    control(handle, cx, true);
    key(handle, cx, "ctrl-space", true);
    let next = handle.read_with(cx, |app, _| hold(app)).unwrap();
    assert!(
        next.is_some() && next != first,
        "a hold was ignored: {first:?}, then {next:?}"
    );
    key(handle, cx, "ctrl-space", false);
    control(handle, cx, false);
    until(handle, cx, "release", |app| !app.space.down()).await;
    handle
        .update(cx, |app, _, _| {
            app.drop_voice();
            app.voice_message = None;
            assert_eq!(app.editor.text(), "a draft");
        })
        .unwrap();
}

// X11 can lose the release that ends a hold. If Ctrl was down before the prompt
// had the keyboard, nothing else would end it, so none begins and Axio says so.
async fn control_from_before(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let refused = |cx: &mut AsyncApp, when: &str| {
        for repeat in 0..3 {
            alone(handle, cx, "ctrl-space", true);
            handle
                .read_with(cx, |app, _| {
                    let idle = app.voice.active.is_none();
                    assert!(idle, "a hold began {when}, repeat {repeat}");
                    // Its repeats would land in the draft once Ctrl is up.
                    assert!(app.space.down(), "Space can type {when}");
                    assert_eq!(app.notice.text, "Let go and press Ctrl+Space again.");
                })
                .unwrap();
        }
        handle.update(cx, |app, _, _| app.notice.settle()).unwrap();
    };
    let begins = |cx: &mut AsyncApp, when: &str| {
        key(handle, cx, "ctrl-space", true);
        handle
            .update(cx, |app, _, _| {
                assert!(app.voice.holding(Mode::Dictate), "no hold began {when}");
                assert!(app.notice.text.is_empty());
                app.drop_voice();
                app.space.reset();
            })
            .unwrap();
    };
    let leaves = |cx: &mut AsyncApp| handle.update(cx, |app, _, _| app.leave_keys()).unwrap();

    control(handle, cx, false);
    leaves(cx);
    refused(cx, "with Ctrl from before");
    begins(cx, "after Ctrl went down");
    // Ctrl stays down between two holds.
    begins(cx, "with the same Ctrl");
    // It is still down when the keyboard comes back.
    leaves(cx);
    refused(cx, "after the keyboard came back");
    // Shift tells that Ctrl is down, not that it went down.
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| {
            let modifiers = gpui::Modifiers {
                control: true,
                shift: true,
                ..Default::default()
            };
            w.dispatch_event(
                gpui::PlatformInput::ModifiersChanged(gpui::ModifiersChangedEvent {
                    modifiers,
                    capslock: Default::default(),
                }),
                cx,
            );
        })
        .unwrap();
    control(handle, cx, true);
    refused(cx, "after Shift");
    control(handle, cx, false);
    begins(cx, "after both were let go");
    control(handle, cx, false);
}

// A click elsewhere takes the keyboard from the prompt during a hold, and the
// keys come up where nothing hears of it. On macOS and Windows the hold asks
// whether they are down.
async fn click_during_a_hold(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    for attempt in 0..3 {
        key(handle, cx, "ctrl-space", true);
        handle
            .update(cx, |app, _, cx| {
                assert!(app.voice.holding(Mode::Dictate), "hold {attempt} was lost");
                app.leave_prompt(cx);
                assert!(app.voice.active.is_none(), "the hold goes on");
                assert!(!app.space.down(), "Space still counts as held");
                assert_eq!(app.editor.text(), "a draft");
                app.voice_message = None;
                app.notice.settle();
            })
            .unwrap();
    }
    control(handle, cx, false);
}

// Removing the model brings the offer back.
async fn remove_model(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Voice(voice::Command::Model), w, cx);
            assert!(app.confirming && w.has_active_prompt());
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    list_key(handle, cx, "escape");
    until(handle, cx, "answer", |app| !app.confirming).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.speech.model.status(), Status::Ready);
            app.remove_model(w, cx);
        })
        .unwrap();
    until(handle, cx, "removal", |app| {
        app.speech.model.status() == Status::Missing(None)
    })
    .await;
}

// Settings asks what is outside the app when it opens, when the window comes
// back and when a download ends. Drawing it asks nobody.
async fn settings_look_once(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use crate::settings;
    let file = crate::drafts::speech::path(&crate::drafts::data_dir().unwrap())
        .join(crate::speech_model::MODEL.file);
    let shown = |app: &Axio| {
        let sections = app.setting_sections();
        let mut rows = sections.into_iter().flat_map(|s| s.rows);
        rows.find(|row| row.label == "Speech model…").unwrap().value
    };
    let open = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Settings(settings::Command::Open), w, cx);
            })
            .unwrap();
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
    };
    let typed = |cx: &mut AsyncApp| {
        list_key(handle, cx, "q");
        handle.read_with(cx, |app, _| shown(app)).unwrap()
    };
    let (none, here) = ("Not downloaded", "On this device");
    open(cx);
    assert_eq!(typed(cx), none);
    std::fs::write(&file, "tide").unwrap();
    assert_eq!(typed(cx), none, "typing looked for the model");
    let back = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, w, cx| app.switched_window(w, cx))
            .unwrap();
    };
    back(cx);
    assert_eq!(typed(cx), here);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(typed(cx), here, "typing looked for the model");
    list_key(handle, cx, "escape");
    open(cx);
    assert_eq!(typed(cx), none);
    // The page opens again while the model arrives, and while it goes.
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Voice(voice::Command::FetchModel(true)), w, cx);
            assert!(app.page.is_none());
        })
        .unwrap();
    open(cx);
    until(handle, cx, "arrival in Settings", |app| shown(app) == here).await;
    handle
        .update(cx, |app, w, cx| app.remove_model(w, cx))
        .unwrap();
    until(handle, cx, "removal in Settings", |app| shown(app) == none).await;
    // Its own row leads back to the page and shows the download at once.
    let draw = |cx: &mut AsyncApp| {
        AnyWindowHandle::from(handle)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
    };
    handle
        .update(cx, |app, w, cx| {
            let visit = settings::Command::Visit("Speech model…".into());
            app.act(Command::Settings(visit), w, cx);
        })
        .unwrap();
    draw(cx);
    cx.background_executor().timer(crate::question::READ).await;
    list_key(handle, cx, "enter");
    handle
        .update(cx, |app, w, _| {
            assert!(app.settings_page().is_some(), "Settings closed");
            assert!(app.confirming && w.has_active_prompt());
        })
        .unwrap();
    draw(cx);
    list_key(handle, cx, "tab");
    list_key(handle, cx, "enter");
    until(handle, cx, "the answer", |app| !app.confirming).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.settings_open());
            assert_ne!(shown(app), none, "the row misses the download");
        })
        .unwrap();
    until(handle, cx, "a download from Settings", |app| {
        shown(app) == here
    })
    .await;
    handle
        .update(cx, |app, w, cx| app.remove_model(w, cx))
        .unwrap();
    until(handle, cx, "removal in Settings", |app| shown(app) == none).await;
    list_key(handle, cx, "escape");
    handle
        .update(cx, |app, _, _| app.voice_message = None)
        .unwrap();
}

// The key works in the ordinary prompt, without choosing voice first.
pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let project = std::path::PathBuf::from(std::env::var_os("AXIO_DIR").unwrap()).join("hold");
    std::fs::create_dir_all(&project).unwrap();
    handle
        .update(cx, |app, w, cx| {
            #[cfg(feature = "voice-local")]
            if app.voice_controls {
                app.act(Command::Voice(voice::Command::Toggle), w, cx);
            }
            assert!(app.open(&project, w, cx) && app.index != 0);
            app.space_key = true;
            app.editor
                .set("a draft", (3, "Agent prompt"), 7, "hold", cx);
            app.focus_editor(w, cx);
            cx.notify();
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    first_time(handle, cx).await;
    speak(handle, cx).await;
    window_shrinks(handle, cx).await;
    for name in ["enter", crate::keys::hint("cmd-enter", "ctrl-enter")] {
        send_while_speaking(handle, name, cx).await;
    }
    handle
        .update(cx, |app, _, _| app.voice_message = None)
        .unwrap();
    let idle = |app: &Axio| app.voice.active.is_none() && app.voice_message.is_none();

    // A tap leaves nothing behind. Neither do its repeats once it came up.
    key(handle, cx, "ctrl-space", true);
    key(handle, cx, "ctrl-space", true);
    handle
        .read_with(cx, |app, _| {
            assert!(app.voice.by_key() && app.voice.holding(Mode::Dictate) && app.space.down());
        })
        .unwrap();
    key(handle, cx, "ctrl-space", false);
    until(handle, cx, "release", |app| !app.space.down()).await;
    handle
        .read_with(cx, |app, _| {
            assert!(idle(app) && app.editor.text() == "a draft");
        })
        .unwrap();
    if cfg!(target_os = "linux") {
        repeats_come_apart(handle, cx).await;
        click_during_a_hold(handle, cx).await;
        eprintln!("A click during a hold passed.");
    }
    if cx.update(|cx| cx.compositor_name()) == "X11" {
        control_from_before(handle, cx).await;
        eprintln!("Ctrl from before passed.");
    }

    // Another key makes it a shortcut, which ends the hold without a word.
    key(handle, cx, "ctrl-space", true);
    key(handle, cx, "ctrl-a", true);
    handle
        .read_with(cx, |app, _| {
            assert!(idle(app), "a shortcut left the hold on")
        })
        .unwrap();
    key(handle, cx, "ctrl-space", true);
    handle
        .read_with(cx, |app, _| assert!(idle(app), "a repeat began a new hold"))
        .unwrap();
    key(handle, cx, "ctrl-space", false);
    until(handle, cx, "release", |app| !app.space.down()).await;

    key(handle, cx, "ctrl-space", true);
    let id = handle
        .read_with(cx, |app, _| app.voice.active.unwrap().id)
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(250))
        .await;
    // Control ends a hold at once, so the words can't be there yet.
    control(handle, cx, true);
    control(handle, cx, false);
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
            app.apply_voice(effect, false, Ended::Released, w, cx);
            app.act(Command::Sidebar, w, cx);
            assert!(matches!(app.voice_message, Some(VoiceMessage::Kept)));
            assert_eq!(app.kept_words.as_deref(), Some("Tide tables."));
            assert_eq!(app.editor.text(), "a draft");
            app.act(Command::Commands, w, cx);
            let offered = |app: &Axio| {
                let entries = &app.picker.as_ref().unwrap().entries;
                entries
                    .iter()
                    .any(|e| matches!(e.command, Command::Voice(voice::Command::KeptWords(true))))
            };
            assert!(offered(app));
            app.act(Command::Voice(voice::Command::KeptWords(false)), w, cx);
            assert!(idle(app) && app.kept_words.is_none());
            app.act(Command::Commands, w, cx);
            assert!(!offered(app));
            app.editor.set("", (3, "Agent prompt"), 0, "hold", cx);
        })
        .unwrap();
    list_key(handle, cx, "escape");
    own_words(handle, cx);
    // The scratchpad takes words too.
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::Project(0)), w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    say(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            let written = &app.project().chat().note;
            assert!(app.index == 0 && *written == app.editor.text());
            // The made-up engine repeats the user's own words after its own.
            assert_eq!(written, "TideTables TideTables.");
        })
        .unwrap();
    remove_model(handle, cx).await;
    settings_look_once(handle, cx).await;
    eprintln!("Dictation key passed.");
}
