//! The row below the draft: the model, the reasoning and what stands beside
//! Send. Nothing is sent and no program starts.
use super::interaction::draw;
use super::other_agents::Turn;
use super::{AsyncApp, Axio, WindowHandle};
use crate::agent::Answer;
use crate::runner::{drawn_each, prepare_viewport};
use crate::theme::TextSize;
use gpui::{AnyWindowHandle, Pixels, Size, px, size};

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
                    let mut answer = Answer::default();
                    answer.prompt = "Look at the tide".into();
                    answer.status = "Complete";
                    answer.used = "local:tide".into();
                    app.project_mut().chat_mut().agent.history.push(answer);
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
    eprintln!("Message box passed.");
}
