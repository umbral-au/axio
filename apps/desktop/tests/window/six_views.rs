//! Pictures of the app’s main views as macOS shows them. Unlike the other trials this one
//! needs a window that is really on the screen, because the toolkit places the
//! native text views only when a frame is shown. `six_views.py` starts it.
use super::{checked, real_return};
use crate::{Axio, Command, agent, changes, chats, files, terminal, turns};
use gpui::{
    AnyWindowHandle, AsyncApp, Context, KeyUpEvent, Keystroke, Pixels, PlatformInput, Size, Window,
    WindowHandle, px,
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    ffi::{CString, c_char, c_void},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn axio_picture_show();
    fn axio_picture_window() -> u32;
    fn axio_picture_allowed() -> bool;
    fn axio_picture_scroll(view: *mut c_void, up: f64);
    fn axio_picture_take(path: *const c_char) -> bool;
    fn axio_picture_check(
        path: *const c_char,
        parts: *const c_char,
        together: *const c_char,
    ) -> i32;
}

const ANSWER: &str = "The office opens at **seven in summer** and at eight for the rest of the year.

I looked at two files:

- `docs/office.md` has the opening times
- `src/tide.rs` works out when a boat can cross the bar

A boat can cross when enough water is left under the keel:

```rust
pub fn can_cross(&self, now: Height, draught: i32) -> bool {
    now.0 - draught >= self.margin()
}
```

The margin grows with the tidal range, so a spring tide asks for a little more water than a neap tide.";

/// Longer than the window, so that there is something to scroll.
const LONG: &str = "The office follows the season, because most boats come in summer.

### In summer

From May to September the office opens at seven. The first boats leave with the morning tide, and somebody has to be there to tell them the height of the water.

### In winter

From October to April it opens at eight. Few boats go out before the light is good, so an early start helps nobody.

### On the day of a spring tide

A spring tide leaves less water at its lowest point. On those days the office opens one hour before low water, whatever the season:

1. Look up the time of low water in the tide table.
2. Open one hour earlier.
3. Write the height of the water on the board at the door.

### What the program does with it

`src/tide.rs` works out whether a boat can cross the bar. It does not know the opening times. They are only in `docs/office.md`, so a change of the hours needs no change of the program.

### What to do next

Say in `docs/office.md` which months count as summer. A visitor who reads the page in April cannot tell whether seven or eight is right.";

pub(super) struct Trial {
    window: WindowHandle<Axio>,
    cx: AsyncApp,
    pictures: PathBuf,
    pub(super) script: PathBuf,
    since: Instant,
    missing: Vec<&'static str>,
}

pub async fn run(window: WindowHandle<Axio>, target: Size<Pixels>, cx: &mut AsyncApp) -> bool {
    let folder = |name| std::env::var_os(name).map(PathBuf::from);
    let (Some(pictures), Some(script)) = (folder("AXIO_SIX_VIEWS"), folder("AXIO_DEV_SCRIPT"))
    else {
        eprintln!("The six views need AXIO_SIX_VIEWS and AXIO_DEV_SCRIPT.");
        return false;
    };
    let mut trial = Trial {
        window,
        cx: cx.clone(),
        pictures,
        script,
        since: Instant::now(),
        missing: vec![],
    };
    // In a start of its own, so that its chats are in no picture.
    if std::env::args_os().any(|option| option == "--test-real-return") {
        let good = Cell::new(false);
        let done = checked(async { good.set(real_return::run(&mut trial, target).await) }).await;
        return done && good.get();
    }
    // Each part stands alone. After a fault the next one still takes its pictures.
    let mut good = checked(trial.show(target)).await;
    good &= checked(trial.answers()).await;
    good &= checked(trial.commands()).await;
    good &= checked(trial.changes()).await;
    good &= checked(trial.file()).await;
    good &= checked(trial.project()).await;
    good &= checked(trial.approval()).await;
    good &= checked(trial.question_over_a_file()).await;
    good &= checked(trial.question_over_a_terminal()).await;
    good &= checked(trial.latest()).await;
    trial.say(&format!("Views finished. Missing: {:?}", trial.missing));
    good && trial.missing.is_empty()
}

impl Trial {
    pub(super) fn say(&self, line: &str) {
        eprintln!("[{:5.1} s] {line}", self.since.elapsed().as_secs_f32());
    }

    pub(super) async fn wait(&self, milliseconds: u64) {
        self.cx
            .background_executor()
            .timer(Duration::from_millis(milliseconds))
            .await;
    }

    pub(super) fn with<T>(
        &mut self,
        act: impl FnOnce(&mut Axio, &mut Window, &mut Context<Axio>) -> T,
    ) -> Option<T> {
        self.window.update(&mut self.cx, act).ok()
    }

    pub(super) fn act(&mut self, name: &str, command: Command) {
        let done = self.with(|app, w, cx| app.act(command, w, cx)).is_some();
        self.say(&format!("{name}: {}", if done { "done" } else { "FAILED" }));
    }

    pub(super) async fn until(
        &mut self,
        what: &str,
        seconds: u64,
        holds: impl Fn(&Axio, &Window) -> bool,
    ) -> bool {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            let held = self.with(|app, w, _| holds(app, w)).unwrap_or(false);
            if held || Instant::now() >= deadline {
                let said = if held { "yes" } else { "NOT IN TIME" };
                self.say(&format!("{what}: {said}"));
                return held;
            }
            self.wait(50).await;
        }
    }

    /// Lets the window show `count` more frames, or says that it does not.
    async fn frames(&mut self, count: usize) {
        for _ in 0..count {
            let shown = Rc::new(Cell::new(false));
            let seen = shown.clone();
            self.with(|_, w, _| {
                w.on_next_frame(move |_, _| seen.set(true));
                w.refresh();
            });
            let deadline = Instant::now() + Duration::from_secs(3);
            while !shown.get() {
                if Instant::now() >= deadline {
                    return self.say("the window shows a new frame: NOT IN TIME");
                }
                self.wait(20).await;
            }
        }
    }

    pub(super) async fn show(&mut self, target: Size<Pixels>) {
        self.cx.update(|cx| cx.activate(true));
        self.with(|_, w, _| w.activate_window());
        let front = |_: &Axio, w: &Window| w.is_window_active();
        if !self.until("window in front", 10, front).await {
            // SAFETY: a trial runs on the main thread, where AppKit wants its calls.
            unsafe { axio_picture_show() };
            self.until("window in front, asked again", 5, front).await;
        }
        let size = self.with(|_, w, _| w.viewport_size()).unwrap_or(target);
        if (size.width - target.width).abs() > px(1.)
            || (size.height - target.height).abs() > px(1.)
        {
            self.say(&format!("the window has {size:?}, so ask for {target:?}"));
            self.with(|_, w, _| w.resize(target));
            self.wait(1000).await;
        }
        self.frames(3).await;
        // SAFETY: as above.
        unsafe { axio_picture_window() };
    }

    /// Presses a key in the app alone. The desktop does not see it.
    fn press(&mut self, key: &'static str) {
        let keystroke = Keystroke::parse(key).unwrap();
        // Not through `with`, which holds the app while the key needs it.
        let pressed = AnyWindowHandle::from(self.window).update(&mut self.cx, |_, w, cx| {
            w.dispatch_keystroke(keystroke.clone(), cx);
            w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        });
        self.say(&format!(
            "press {key}: {}",
            if pressed.is_ok() { "done" } else { "FAILED" }
        ));
    }

    /// Presses the first button that does something. The keyboard starts on
    /// the one that does nothing.
    async fn agree(&mut self) {
        let asked = |_: &Axio, w: &Window| w.has_active_prompt();
        if self.until("Axio asks", 5, asked).await {
            self.frames(2).await;
            self.press("tab");
            self.wait(200).await;
            self.press("enter");
        }
    }

    /// A question that is still open would be in every picture after it.
    pub(super) async fn no_question(&mut self) {
        if self.with(|_, w, _| w.has_active_prompt()) == Some(true) {
            self.say("a question is still open");
            self.press("escape");
            self.wait(300).await;
        }
    }

    /// Writes `NAME.png` and says whether the native text is in it.
    async fn picture(&mut self, name: &'static str) {
        self.take(name, false).await;
    }

    /// The same for a question, which covers some of the native text.
    async fn question(&mut self, name: &'static str) {
        let asked = |_: &Axio, w: &Window| w.has_active_prompt();
        if !self.until("the question is open", 10, asked).await {
            self.notice();
        }
        self.take(name, true).await;
    }

    async fn take(&mut self, name: &'static str, covered: bool) {
        self.frames(2).await;
        // Highlighting, scrolling and a button that waits a moment come later.
        self.wait(1500).await;
        self.frames(2).await;
        self.wait(200).await;
        let path = self.pictures.join(format!("{name}.png"));
        let c = |path: PathBuf| CString::new(path.into_os_string().into_encoded_bytes()).unwrap();
        let file = c(path.clone());
        // SAFETY: on the main thread, with strings that outlive each call.
        let mut taken = unsafe { axio_picture_take(file.as_ptr()) };
        // SAFETY: as above.
        if !taken && unsafe { axio_picture_allowed() } {
            // SAFETY: as above.
            let window = unsafe { axio_picture_window() };
            taken = self.screencapture(&["-o", &format!("-l{window}")], &path);
            if !taken {
                self.screencapture(&[], &self.pictures.join(format!("{name}-screen.png")));
            }
        }
        let parts = c(self.pictures.join("parts").join(name));
        let together = if covered {
            c(PathBuf::new())
        } else {
            c(self.pictures.join(format!("{name}-put-together.png")))
        };
        // SAFETY: as above.
        let share = unsafe { axio_picture_check(file.as_ptr(), parts.as_ptr(), together.as_ptr()) };
        if !taken {
            self.missing.push(name);
        }
        self.say(&format!(
            "PICTURE {name}: {}, native text in it: {}",
            if taken { "taken" } else { "MISSING" },
            match share {
                ..0 => "none to look for".to_owned(),
                _ if covered => format!("{share} %, as a question covers some of it"),
                0..60 => format!("{share} %, SEE {name}-put-together.png"),
                _ => format!("{share} %"),
            }
        ));
    }

    fn screencapture(&self, options: &[&str], path: &PathBuf) -> bool {
        let done = std::process::Command::new("/usr/sbin/screencapture")
            .arg("-x")
            .args(options)
            .arg(path)
            .status();
        self.say(&format!("screencapture {options:?}: {done:?}"));
        done.is_ok_and(|status| status.success()) && path.is_file()
    }

    /// Sends `prompt` in the open chat, after agreeing to review its actions.
    async fn send(&mut self, prompt: &str, replies: Value) {
        let script = json!({ "replies": replies }).to_string();
        if let Err(error) = std::fs::write(&self.script, script) {
            self.say(&format!("write the replies: FAILED, {error}"));
        }
        self.with(|app, _, cx| {
            let agent = &mut app.project_mut().chat_mut().agent;
            let _ = agent.agree(agent::Mode::Review);
            agent.consent = Some(String::new());
            let end = prompt.encode_utf16().count();
            app.editor.set(prompt, (3, "Agent prompt"), end, "", cx);
            app.capture_prompt();
        });
        self.act(
            &format!("send “{prompt}”"),
            Command::Turns(turns::Command::Ask),
        );
    }

    fn notice(&mut self) {
        let text = self.with(|app, _, _| app.notice.text.clone());
        self.say(&format!("Axio says: {text:?}"));
    }

    async fn answers(&mut self) {
        for (at, (prompt, answer)) in [
            (
                "Explain the tide table",
                "The tide table has one harbour and two heights.",
            ),
            (
                "Name the edge cases",
                "A tide that never falls has a range of zero.",
            ),
            ("Tidy the readme", "The readme is short and clear."),
            ("When does the office open?", ANSWER),
        ]
        .into_iter()
        .enumerate()
        {
            if at > 0 {
                self.act("new chat", Command::Chats(chats::Command::New));
                self.wait(300).await;
            }
            self.send(prompt, json!([[{ "text": answer }]])).await;
            let answered = |app: &Axio, _: &Window| {
                let agent = &app.project().chat().agent;
                !agent.running() && !agent.history.is_empty()
            };
            if !self.until("answered", 30, answered).await {
                self.notice();
            }
            self.wait(300).await;
        }
        self.picture("2-answer").await;
    }

    async fn commands(&mut self) {
        self.act("open the commands", Command::Commands);
        self.picture("5-picker").await;
        self.act("close the commands", Command::CancelField);
    }

    async fn changes(&mut self) {
        let toggle = || Command::Changes(changes::Command::Toggle);
        self.act("open the changes", toggle());
        let compared = |app: &Axio, _: &Window| app.project().changes.snapshot.is_some();
        if !self.until("compared", 20, compared).await {
            self.notice();
        }
        self.picture("3-changes").await;
        self.act("close the changes", toggle());
    }

    async fn file(&mut self) {
        let open = files::Command::Open("src/tide.rs".into());
        self.act("open src/tide.rs", Command::Files(open));
        let opened = |app: &Axio, _: &Window| app.project().current().is_some();
        if !self.until("file open", 10, opened).await {
            self.notice();
        }
        self.picture("4-file").await;
    }

    async fn project(&mut self) {
        self.act("new chat", Command::Chats(chats::Command::New));
        self.picture("1-project").await;
    }

    async fn approval(&mut self) {
        let path = "docs/office.md";
        let replies = json!([
            [
                { "tool_call": { "id": "r", "name": "read_file", "arguments": { "path": path } } },
                { "tool_call": { "id": "e", "name": "edit_file", "arguments": {
                    "path": path,
                    "old_text": "seven in summer",
                    "new_text": "seven from May to September",
                } } },
            ],
            [{ "text": "Finished." }],
        ]);
        self.send("Say which months count as summer", replies).await;
        let asks = |app: &Axio, _: &Window| app.project().chat().agent.pending_review().is_some();
        if !self.until("waits for approval", 30, asks).await {
            self.notice();
        }
        self.picture("6-approval").await;
        self.act("stop the turn", Command::Turns(turns::Command::Stop));
        self.agree().await;
        let ended = |app: &Axio, _: &Window| !app.project().chat().agent.running();
        self.until("stopped", 10, ended).await;
    }

    async fn question_over_a_file(&mut self) {
        self.no_question().await;
        let open = files::Command::Open("src/tide.rs".into());
        self.act("open src/tide.rs", Command::Files(open));
        self.frames(2).await;
        let edited = self.with(|app, _, _| {
            let text = app.document.text();
            let text = text.replace("20 + self.range()", "30 + self.range()");
            let edited = app.document.recover(app.document.revision(), &text);
            app.capture();
            edited && app.project().current().is_some_and(|file| file.dirty())
        });
        self.say(&format!("edit the file without saving: {edited:?}"));
        self.act("close the file", Command::Files(files::Command::Close));
        self.question("7-question-file").await;
        self.press("escape");
        let closed = |_: &Axio, w: &Window| !w.has_active_prompt();
        self.until("the question is closed", 5, closed).await;
        self.act("save the file", Command::Files(files::Command::Save));
        self.act("close the file", Command::Files(files::Command::Close));
    }

    async fn question_over_a_terminal(&mut self) {
        self.no_question().await;
        // Without the startup files of whoever owns the machine.
        self.with(|app, _, _| app.bare_shell = true);
        let toggle = Command::Terminal(terminal::Command::Toggle);
        self.act("open the terminal", toggle);
        let runs = |app: &Axio, _: &Window| app.work().shell().is_some_and(|s| s.running());
        if !self.until("the shell runs", 10, runs).await {
            self.notice();
        }
        self.wait(1500).await;
        self.with(|app, w, cx| app.send_keys(b"ls\r", w, cx));
        self.wait(700).await;
        match self.with(|app, _, _| app.work().terminals.current()) {
            Some(Some(id)) => {
                let close = Command::Terminal(terminal::Command::Close(id));
                self.act("close the terminal", close);
            }
            _ => self.say("close the terminal: FAILED, there is none"),
        }
        self.question("8-question-terminal").await;
        self.agree().await;
        let closed = |app: &Axio, w: &Window| {
            !w.has_active_prompt() && app.work().terminals.current().is_none()
        };
        self.until("the terminal is closed", 10, closed).await;
    }

    async fn latest(&mut self) {
        self.no_question().await;
        self.act("new chat", Command::Chats(chats::Command::New));
        self.wait(300).await;
        self.send("Explain the opening times", json!([[{ "text": LONG }]]))
            .await;
        let answered = |app: &Axio, _: &Window| {
            let agent = &app.project().chat().agent;
            !agent.running() && !agent.history.is_empty()
        };
        if !self.until("answered", 30, answered).await {
            self.notice();
        }
        self.frames(3).await;
        self.wait(1000).await;
        if let Some(view) = self.with(|app, _, _| app.transcript.raw.as_ptr()) {
            // SAFETY: the app keeps this view, and this is the main thread.
            unsafe { axio_picture_scroll(view, 140.) };
        }
        let above = |app: &Axio, _: &Window| app.transcript.events.latest().is_some();
        self.until("“Latest” is offered", 5, above).await;
        self.picture("9-latest").await;
    }
}
