//! A made-up turn of another agent, whose record a trial writes itself. It
//! starts no program and reaches no provider. Both trial programs have this.
use super::navigation::clicks::draw;
use super::prepare_viewport;
use crate::{Axio, Command};
use gpui::{AnyWindowHandle, AsyncApp, Pixels, WindowHandle};
use serde_json::{Value, json};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct Turn {
    pub dir: PathBuf,
    record: File,
    pub engine: File,
}

impl Turn {
    pub fn new(handle: WindowHandle<Axio>, mode: &str, cx: &mut AsyncApp) -> Self {
        let dir = crate::places::data_dir().unwrap().join("runs/000000000002");
        let mut folders = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
        folders.recursive(true).create(&dir).unwrap();
        let root = handle
            .read_with(cx, |app, _| app.project().root.clone())
            .unwrap();
        let file = |name: &str, text: String| {
            let mut file = crate::disk::create(&dir.join(name)).unwrap();
            file.write_all(text.as_bytes()).unwrap();
            file
        };
        let about = json!({"format":2,"mode":mode,"prompt":"look at the tide","project":root,
            "session":null,"used":"","started":1,"message":"0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e11",
            "agent":{"id":"harbour-1","kind":"acp","name":"Harbour","program":"/opt/harbour",
                "command":["harbour"],"model":null,"effort":null}});
        file("about", about.to_string());
        let started = json!({"type":"turn.started","session":"local-two","version":1});
        let record = file("record", format!("{started}\n"));
        let engine = file("lock", "held\n".into());
        engine.lock().unwrap();
        handle
            .update(cx, |app, w, cx| {
                app.project_mut().dock = None;
                app.project_mut().chat_mut().agent.attach(&dir).unwrap();
                app.watch_work(w, cx);
            })
            .unwrap();
        Self {
            dir,
            record,
            engine,
        }
    }

    pub fn says(&mut self, event: Value) {
        writeln!(self.record, "{event}").unwrap();
    }

    pub fn answer(&self, request: u64) -> Option<Value> {
        let bytes = std::fs::read(self.dir.join(format!("answer-{request}"))).ok()?;
        Some(serde_json::from_slice(&bytes).unwrap())
    }

    pub fn leave(self, handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
        handle
            .update(cx, |app, _, _| {
                app.project_mut().chat_mut().agent = Default::default();
            })
            .unwrap();
        self.engine.unlock().unwrap();
        std::fs::remove_dir_all(&self.dir).unwrap();
        draw(handle, cx);
    }
}

pub fn act(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: Command) {
    handle
        .update(cx, |app, w, cx| app.act(command, w, cx))
        .unwrap();
    draw(handle, cx);
}

pub async fn until(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    what: &str,
    done: impl Fn(&Axio) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(8);
    while !handle.read_with(cx, |app, _| done(app)).unwrap() {
        assert!(Instant::now() < end, "{what} did not come");
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
    draw(handle, cx);
}

/// Types a command in the terminal, without Return. What is typed before the
/// shell reads it can be on screen twice, so another command runs first.
pub async fn types(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: &str) {
    let send = |cx: &mut AsyncApp, keys: &str| {
        handle
            .update(cx, |app, w, cx| app.send_keys(keys.as_bytes(), w, cx))
            .unwrap()
    };
    handle
        .update(cx, |app, w, cx| app.show_terminal(w, cx))
        .unwrap();
    send(cx, "echo low-tide\r");
    until(handle, cx, "the shell", |app| wrote(app, "low-tide")).await;
    send(cx, command);
    until(handle, cx, "the typed command", |app| {
        let shell = app.work().shell();
        shell.is_some_and(|shell| shell.parser.screen().contents().contains(command))
    })
    .await;
}

/// Whether the shell wrote this line, rather than having it in a command.
pub fn wrote(app: &Axio, line: &str) -> bool {
    let shell = app.work().shell();
    shell.is_some_and(|shell| {
        let text = shell.parser.screen().contents();
        text.lines().any(|it| it.trim() == line)
    })
}

// In a small window with everything open no question has room beside its
// buttons.
pub async fn room(handle: WindowHandle<Axio>, target: gpui::Size<gpui::Pixels>, cx: &mut AsyncApp) {
    prepare_viewport(handle.into(), target, cx).await;
    handle
        .update(cx, |app, _, cx| {
            (app.find.surface, app.find.replacement) = (None, None);
            app.manage = false;
            app.work_mut().panel = false;
            app.notice.problem = None;
            app.notice.settle();
            app.set_text_size(crate::theme::TextSize::read(100).unwrap());
            cx.notify();
        })
        .unwrap();
    draw(handle, cx);
}

pub async fn ready(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    draw(handle, cx);
    until(handle, cx, "time to read it", |app| {
        app.asked.as_ref().is_some_and(|asked| asked.ready)
    })
    .await;
    draw(handle, cx);
}

pub fn mouse(
    handle: WindowHandle<Axio>,
    cx: &mut AsyncApp,
    position: gpui::Point<Pixels>,
    down: bool,
    count: usize,
) {
    let event = if down {
        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            position,
            click_count: count,
            ..Default::default()
        })
    } else {
        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            position,
            click_count: count,
            ..Default::default()
        })
    };
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
}
