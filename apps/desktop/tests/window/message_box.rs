//! The row below the draft: the model, the reasoning and what stands beside
//! Send. Nothing is sent and no program starts.
use super::interaction::draw;
use super::{AsyncApp, Axio, Command, WindowHandle};
use crate::agent::Answer;
use crate::runner::stand_in::Turn;
use crate::runner::{drawn, drawn_controls, drawn_each, list_key, prepare_viewport, press};
use crate::theme::TextSize;
use crate::{files, keys::hint};
use gpui::{
    AnyWindowHandle, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point, Size, point, px,
    size,
};
use std::time::{Duration, Instant};

const LONG: &str = "coast:tide-large-experimental-2026-10-01-high";
/// What its button shows of it.
const SHOWN: &str = "tide-large-exp…26-10-01-high";

/// How wide each part of the row is. A turn that runs shows one name.
#[derive(Clone, Copy, Debug)]
struct Row {
    names: [Option<Pixels>; 2],
    last: Option<Pixels>,
    hint: Option<Pixels>,
}

fn row(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Row {
    let ids = ["model-name", "reasoning-name", "last-turn", "send-hint"];
    let [model, reasoning, last, hint] =
        drawn_each(handle, cx, ids.map(Into::into)).map(|at| at.map(|at| at.size.width));
    assert!(model.is_some(), "the model is not drawn");
    Row {
        names: [model, reasoning],
        last,
        hint,
    }
}

fn text(handle: WindowHandle<Axio>, cx: &mut AsyncApp, text: &'static str) -> Pixels {
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, _| {
            let run = w.text_style().to_run(text.len());
            let system = w.text_system();
            system.shape_line(text.into(), px(13.), &[run], None).width
        })
        .unwrap()
}

fn set(handle: WindowHandle<Axio>, cx: &mut AsyncApp, change: impl FnOnce(&mut Axio)) {
    handle
        .update(cx, |app, _, cx| {
            change(app);
            cx.notify();
        })
        .unwrap();
}

fn answered() -> Answer {
    let mut answer = Answer::default();
    answer.prompt = "Look at the tide".into();
    answer.status = "Complete";
    answer.used = "local:tide".into();
    answer
}

fn mouse(handle: WindowHandle<Axio>, cx: &mut AsyncApp, position: Point<Pixels>, down: bool) {
    let event = if down {
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            click_count: 1,
            ..Default::default()
        })
    } else {
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            click_count: 1,
            ..Default::default()
        })
    };
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
    draw(handle, cx);
}

/// Settings opens while the mouse holds a button of the row, and it is let go
/// there. Back in the chat a press beside the button ends on it. Neither of the
/// two is a click on the button.
pub(super) fn held_until_settings(handle: WindowHandle<Axio>, cx: &mut AsyncApp, id: &'static str) {
    let at = drawn(handle, cx, &id.into()).unwrap();
    mouse(handle, cx, at.center(), true);
    list_key(handle, cx, hint("cmd-,", "ctrl-,"));
    let covered = drawn(handle, cx, &id.into()).is_none();
    assert!(covered, "{id} is on screen with Settings");
    mouse(handle, cx, at.center(), false);
    list_key(handle, cx, "escape");
    drawn_controls();
    let icon = drawn(handle, cx, &id.into()).unwrap().center();
    // `drawn` knows only what is in the button, and its padding belongs to it.
    let controls = drawn_controls();
    let button = controls.last().unwrap();
    let beside = point(button.left() - px(3.), icon.y);
    assert!(
        button.contains(&icon),
        "{id} is not the last of {controls:?}"
    );
    let free = !controls.iter().any(|at| at.contains(&beside));
    assert!(free, "{beside:?} is not beside {id}: {controls:?}");
    mouse(handle, cx, beside, true);
    mouse(handle, cx, icon, false);
}

async fn stop(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let turn = Turn::new(handle, "review", cx);
    draw(handle, cx);
    let asks = |cx: &mut AsyncApp| handle.read_with(cx, |app, _| app.confirming).unwrap();
    held_until_settings(handle, cx, "stop");
    assert!(!asks(cx), "a press from before Settings asked to stop");
    press(handle, cx, "stop");
    assert!(asks(cx), "Stop did nothing");
    list_key(handle, cx, "escape");
    let end = Instant::now() + Duration::from_secs(5);
    while asks(cx) {
        assert!(Instant::now() < end, "the question about Stop stayed");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    turn.leave(handle, cx);
}

/// Files takes room from the chat in small steps. As long as anything shows
/// beside the names, they have their whole width.
fn beside_files(handle: WindowHandle<Axio>, width: Pixels, cx: &mut AsyncApp) {
    let before = handle
        .update(cx, |app, w, cx| {
            let before = (app.layout.sidebar, app.layout.dock_width);
            app.layout.sidebar = false;
            let agent = &mut app.project_mut().chat_mut().agent;
            agent.choice.model = Some("coast:tide".into());
            agent.history.push(answered());
            app.act(Command::Files(files::Command::Toggle), w, cx);
            before
        })
        .unwrap();
    let mut whole = None;
    let mut alone = 0;
    // The narrowest panel, up to the narrowest chat.
    let mut files = px(386.);
    while files <= width - px(16. + 416.) {
        set(handle, cx, |app| app.layout.dock_width = Some(files));
        let now = row(handle, cx);
        if now.last.is_some() || now.hint.is_some() {
            let whole = *whole.get_or_insert(now.names);
            assert_eq!(
                now.names, whole,
                "a name got shorter. Files {files}, {now:?}"
            );
        } else {
            alone += 1;
        }
        files += px(4.);
    }
    assert!(whole.is_some() && alone > 0, "{whole:?}, {alone}");
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Files(files::Command::Toggle), w, cx);
            (app.layout.sidebar, app.layout.dock_width) = before;
            let agent = &mut app.project_mut().chat_mut().agent;
            agent.choice.model = None;
            agent.history.clear();
        })
        .unwrap();
    draw(handle, cx);
}

/// The names are as wide as with nothing beside them, whatever else there is.
pub async fn run(handle: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) {
    super::history::wait_loaded(handle, cx).await;
    for runs in [false, true] {
        let turn = runs.then(|| Turn::new(handle, "review", cx));
        let mut wide = Vec::new();
        for width in [target.width, px(900.), px(730.)] {
            let window = size(width.min(target.width), target.height);
            prepare_viewport(handle.into(), window, cx).await;
            for (model, scale) in [
                (None, 100),
                (None, 150),
                (Some(LONG), 100),
                (Some(LONG), 150),
            ] {
                set(handle, cx, |app| {
                    app.send_key.new_line = true;
                    app.set_text_size(TextSize::read(scale).unwrap());
                    let agent = &mut app.project_mut().chat_mut().agent;
                    agent.choice.model = model.map(str::to_owned);
                    if !runs {
                        agent.history.clear();
                    }
                });
                let alone = row(handle, cx);
                assert!(alone.last.is_none() && alone.hint.is_none(), "{alone:?}");
                set(handle, cx, |app| {
                    app.send_key.new_line = false;
                    if runs {
                        return;
                    }
                    let agent = &mut app.project_mut().chat_mut().agent;
                    agent.history.push(answered());
                });
                let now = row(handle, cx);
                let case = format!("{model:?}, {scale}%, {width} wide, runs: {runs}");
                eprintln!("{case}: {now:?}");
                assert_eq!(now.names, alone.names, "a name got shorter. {case}");
                wide.push(now);
            }
        }
        // The first is the usual size, where the hint has room as well.
        assert!(wide[0].hint.is_some(), "{:?}", wide[0]);
        if !runs {
            // Both buttons have the same edges, so only their words differ.
            let more = wide[2].names[0].unwrap() - wide[0].names[0].unwrap();
            let words = text(handle, cx, SHOWN) - text(handle, cx, "Default model");
            assert!((more - words).abs() <= px(2.), "cut: {more} for {words}");
        }
        if let Some(turn) = turn {
            turn.leave(handle, cx);
        }
    }
    prepare_viewport(handle.into(), target, cx).await;
    set(handle, cx, |app| {
        app.send_key.new_line = false;
        app.set_text_size(TextSize::default());
        let agent = &mut app.project_mut().chat_mut().agent;
        agent.choice.model = None;
        agent.history.clear();
    });
    draw(handle, cx);
    beside_files(handle, target.width, cx);
    stop(handle, cx).await;
    eprintln!("Message box passed.");
}
