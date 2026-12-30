//! Return in the message box, pressed in the real window with the native text
//! of macOS. Every press is an `NSEvent` in the app's own queue. A case counts
//! only if its presses arrived, as nothing happens without them either.
use super::six_views::Trial;
use crate::{Axio, Command, agent, prompt, question, settings};
use gpui::{Pixels, Size, Window};
use serde_json::json;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn axio_keys_watch();
    fn axio_keys_arrived() -> i32;
    fn axio_keys_receiver() -> *const c_char;
    fn axio_keys_post(
        characters: *const c_char,
        plain: *const c_char,
        code: u16,
        held: u64,
        down: bool,
        repeat: bool,
    ) -> bool;
    fn axio_keys_write(view: *mut c_void, text: *const c_char);
    fn axio_keys_mark(view: *mut c_void, text: *const c_char);
    fn axio_keys_marked(view: *mut c_void) -> bool;
    fn axio_keys_unmark(view: *mut c_void);
}

const SHIFT: u64 = 1 << 17;
const OPTION: u64 = 1 << 19;
const COMMAND: u64 = 1 << 20;

/// What the key writes, what it would without the other keys, its number on
/// the keyboard and the other keys that are down.
type Key = (&'static CStr, &'static CStr, u16, u64);

const RETURN: Key = (c"\r", c"\r", 36, 0);
const ESCAPE: Key = (c"\x1b", c"\x1b", 53, 0);
/// Starts an accent on the usual keyboards, which the next key ends.
const ACCENT: Key = (c"", c"e", 14, OPTION);
const PATHS: Key = (c"m", c"M", 46, COMMAND | SHIFT);

const fn with(held: u64) -> Key {
    (RETURN.0, RETURN.1, RETURN.2, held)
}

struct Keys<'a> {
    trial: &'a mut Trial,
    /// Presses put into the queue since the case began, and those that had
    /// arrived before it.
    posted: i32,
    before: i32,
    sent: usize,
    wrong: Vec<String>,
}

pub async fn run(trial: &mut Trial, target: Size<Pixels>) -> bool {
    trial.show(target).await;
    // SAFETY: a trial runs on the main thread, where AppKit wants its calls.
    unsafe { axio_keys_watch() };
    let script = json!({ "replies": [[{ "text": "Noted." }]] }).to_string();
    if let Err(error) = std::fs::write(&trial.script, script) {
        trial.say(&format!("write the replies: FAILED, {error}"));
    }
    trial.with(|app, w, cx| {
        let agent = &mut app.project_mut().chat_mut().agent;
        let _ = agent.agree(agent::Mode::Review);
        agent.consent = Some(String::new());
        app.focus_editor(w, cx);
    });
    let mut keys = Keys {
        trial,
        posted: 0,
        before: 0,
        sent: 0,
        wrong: vec![],
    };
    keys.plain().await;
    keys.lines().await;
    keys.held().await;
    keys.soon().await;
    keys.composed().await;
    keys.accent().await;
    keys.list().await;
    keys.setting().await;
    let Keys { wrong, .. } = keys;
    trial.say(&format!(
        "Return finished: {}",
        if wrong.is_empty() {
            "ok".to_owned()
        } else {
            format!("WRONG in {wrong:?}")
        }
    ));
    wrong.is_empty()
}

impl Keys<'_> {
    fn view(&mut self) -> *mut c_void {
        let view = self.trial.with(|app, _, _| app.editor.raw.as_ptr());
        view.expect("the window is gone")
    }

    fn text(&mut self) -> String {
        let text = self.trial.with(|app, _, _| app.editor.text());
        text.unwrap_or_default()
    }

    /// How many messages went, in every chat.
    fn count(&mut self) -> usize {
        let count = |app: &mut Axio| app.chats().map(|chat| chat.agent.history.len()).sum();
        self.trial.with(|app, _, _| count(app)).unwrap_or(0)
    }

    /// Starts a case with `text` in the box, long after the keyboard came to it.
    async fn start(&mut self, text: &str) {
        self.trial.no_question().await;
        self.trial.with(|app, w, cx| {
            if app.picker.is_some() {
                app.act(Command::CancelField, w, cx);
            }
            if !app.editor.focused(w, cx) {
                app.focus_editor(w, cx);
            }
        });
        let view = self.view();
        let text = CString::new(text).unwrap();
        // SAFETY: the app keeps its message box, and this is the main thread.
        unsafe { axio_keys_write(view, text.as_ptr()) };
        self.trial
            .wait(question::READ.as_millis() as u64 + 200)
            .await;
        self.begin();
    }

    fn begin(&mut self) {
        self.sent = self.count();
        self.posted = 0;
        // SAFETY: as above.
        self.before = unsafe { axio_keys_arrived() };
    }

    fn post(&mut self, (characters, plain, code, held): Key, down: bool, repeat: bool) {
        // SAFETY: as above, and the strings are constants.
        let posted = unsafe {
            axio_keys_post(
                characters.as_ptr(),
                plain.as_ptr(),
                code,
                held,
                down,
                repeat,
            )
        };
        if down {
            // One that could not even be posted never arrives.
            self.posted += 1;
        }
        if !posted {
            self.trial.say("no window has the keyboard");
        }
    }

    async fn press(&mut self, key: Key) {
        self.post(key, true, false);
        self.trial.wait(60).await;
        self.post(key, false, false);
    }

    fn arrived(&self) -> i32 {
        // SAFETY: as above.
        unsafe { axio_keys_arrived() - self.before }
    }

    /// Ends a case: `sent` messages went and the box holds `text`.
    async fn ends(&mut self, name: &str, sent: usize, text: &str) {
        self.trial.wait(900).await;
        let deadline = Instant::now() + Duration::from_secs(20);
        let runs = |app: &mut Axio| app.work().running();
        while self.trial.with(|app, _, _| runs(app)) == Some(true) && Instant::now() < deadline {
            self.trial.wait(50).await;
        }
        self.trial.wait(200).await;
        let went = self.count() - self.sent;
        let holds = self.text();
        let asks = self.trial.with(|_, w, _| w.has_active_prompt()) == Some(true);
        let arrived = self.arrived();
        // SAFETY: as above. AppKit keeps the name of a class.
        let receiver = unsafe { CStr::from_ptr(axio_keys_receiver()) }.to_string_lossy();
        let right = went == sent && holds == text && !asks;
        let played = arrived == self.posted;
        let shown = if holds.is_empty() {
            "box empty".to_owned()
        } else {
            format!("box holds {holds:?}")
        };
        let result = match (played, right) {
            (true, true) => "ok".to_owned(),
            (true, false) => format!("WRONG, expected sent {sent} and {text:?} in the box"),
            (false, _) => format!("NOT PLAYED, {arrived} of {} presses arrived", self.posted),
        };
        self.trial.say(&format!(
            "return, {name}: sent {went}, {shown}{}: {result} ({arrived} pressed, last in {receiver})",
            if asks { ", a question is open" } else { "" },
        ));
        if !(played && right) {
            self.wrong.push(name.to_owned());
        }
        self.begin();
    }

    /// Whether the last message that went is `text`.
    fn went(&mut self, name: &str, text: &str) {
        let last = self.trial.with(|app, _, _| {
            let last = app.project().chat().agent.history.last();
            last.map(|answer| answer.prompt.clone())
        });
        let right = last.flatten().is_some_and(|last| last.trim() == text);
        self.trial.say(&format!(
            "return, {name}: what went is {}",
            if right {
                "what was in the box: ok"
            } else {
                "WRONG"
            }
        ));
        if !right {
            self.wrong.push(format!("{name}, what went"));
        }
    }

    async fn plain(&mut self) {
        self.start("Read the tide table").await;
        self.press(RETURN).await;
        self.ends("plain", 1, "").await;
        self.went("plain", "Read the tide table");

        self.start("").await;
        self.press(RETURN).await;
        self.ends("in an empty box", 0, "").await;

        self.start("Read it again").await;
        self.press(with(COMMAND)).await;
        self.ends("with Command", 1, "").await;
        self.went("with Command", "Read it again");
    }

    async fn lines(&mut self) {
        for (name, held) in [("with Shift", SHIFT), ("with Option", OPTION)] {
            self.start("one").await;
            self.press(with(held)).await;
            self.ends(name, 0, "one\n").await;
        }
    }

    async fn held(&mut self) {
        self.start("Hold the key").await;
        self.post(RETURN, true, false);
        // The usual wait before a key repeats, and the usual pace after it.
        self.trial.wait(500).await;
        for _ in 0..20 {
            self.post(RETURN, true, true);
            self.trial.wait(30).await;
        }
        self.post(RETURN, false, false);
        self.ends("held down", 1, "").await;

        // Down since before the text was there, such as from another window.
        self.start("Not yet").await;
        for _ in 0..10 {
            self.post(RETURN, true, true);
            self.trial.wait(30).await;
        }
        self.post(RETURN, false, false);
        self.ends("only repeats of an earlier press", 0, "Not yet")
            .await;
    }

    async fn soon(&mut self) {
        let name = "right after the keyboard came";
        self.start("Too soon").await;
        self.trial.act("open the commands", Command::Commands);
        self.trial.wait(600).await;
        self.press(ESCAPE).await;
        let back = |app: &Axio, w: &Window, cx: &gpui::App| {
            app.picker.is_none() && app.editor.focused(w, cx)
        };
        let deadline = Instant::now() + Duration::from_secs(3);
        while self.trial.with(|app, w, cx| back(app, w, cx)) != Some(true) {
            if Instant::now() >= deadline {
                self.trial.say("Escape did not give the box the keyboard");
                self.wrong.push(format!("{name}: NOT PLAYED"));
                return;
            }
            self.trial.wait(5).await;
        }
        let came = Instant::now();
        // As fast as a hasty second key.
        self.trial.wait(60).await;
        self.post(RETURN, true, false);
        while self.arrived() < self.posted && came.elapsed() < Duration::from_secs(2) {
            self.trial.wait(5).await;
        }
        let after = came.elapsed();
        self.post(RETURN, false, false);
        self.trial.say(&format!(
            "return, {name}: it came {} ms after the keyboard",
            after.as_millis()
        ));
        // The keyboard can have come a moment before this saw it.
        if after + Duration::from_millis(150) >= question::READ {
            self.trial.say("that is too late to count: NOT PLAYED");
            self.wrong.push(format!("{name}: NOT PLAYED"));
        }
        self.ends(name, 0, "Too soon").await;
        self.press(RETURN).await;
        self.ends("again after that", 1, "").await;

        // While the app is busy, both keys wait and come at once.
        self.start("Both at once").await;
        self.trial.act("open the commands", Command::Commands);
        self.trial.wait(600).await;
        for key in [ESCAPE, RETURN] {
            self.post(key, true, false);
            self.post(key, false, false);
        }
        let name = "waiting right behind Escape";
        self.ends(name, 0, "Both at once").await;
    }

    async fn composed(&mut self) {
        self.start("").await;
        let view = self.view();
        // SAFETY: as above.
        let marked = unsafe {
            axio_keys_mark(view, c"かな".as_ptr());
            axio_keys_marked(view)
        };
        self.trial.wait(300).await;
        self.press(RETURN).await;
        self.ends("while a word is composed", 0, "かな").await;
        // SAFETY: as above.
        let still = unsafe { axio_keys_marked(view) };
        self.trial.say(&format!(
            "  marked before Return: {marked}, after it: {still}. NOT PLAYED: that Return finishes \
             the word. The input method does that, and here the trial marked the word itself."
        ));
        if !marked {
            self.wrong
                .push("while a word is composed: nothing was marked".to_owned());
        }
        // SAFETY: as above.
        unsafe { axio_keys_unmark(view) };
        self.trial.wait(300).await;
        self.press(RETURN).await;
        self.ends("after the word is finished", 1, "").await;
    }

    /// The one composition that needs no input method: the keyboard's own.
    async fn accent(&mut self) {
        self.start("caf").await;
        self.press(ACCENT).await;
        self.trial.wait(300).await;
        let view = self.view();
        // SAFETY: as above.
        if !unsafe { axio_keys_marked(view) } {
            let text = self.text();
            return self.trial.say(&format!(
                "return, while an accent waits: NOT PLAYED, Option and E began none here ({text:?})"
            ));
        }
        self.press(RETURN).await;
        self.trial.wait(300).await;
        let text = self.text();
        // Only the system decides what is left of the accent.
        let wanted = if text.starts_with("caf") && !text.contains('\n') {
            text
        } else {
            "caf´".to_owned()
        };
        self.ends("while an accent waits", 0, &wanted).await;
        // SAFETY: as above.
        let still = unsafe { axio_keys_marked(view) };
        self.trial
            .say(&format!("  the accent still waits after Return: {still}"));
    }

    async fn list(&mut self) {
        let name = "in the list of files";
        self.start("Read @office").await;
        self.press(PATHS).await;
        let open = |app: &Axio, _: &Window| {
            app.picker.as_ref().is_some_and(|list| {
                list.inserting_path() && list.loading.is_none() && !list.matches.is_empty()
            })
        };
        if !self.trial.until("the list is open", 3, open).await {
            let open_it = Command::Prompt(prompt::Command::InsertPath);
            self.trial.act("open the list by command", open_it);
            self.trial.until("the list is open", 5, open).await;
        }
        self.trial.wait(300).await;
        self.press(RETURN).await;
        self.ends(name, 0, "Read `docs/office.md`").await;
        let closed = self.trial.with(|app, _, _| app.picker.is_none());
        if closed != Some(true) {
            self.trial
                .say(&format!("return, {name}: WRONG, the list is still open"));
            self.wrong.push(format!("{name}, still open"));
        }
    }

    async fn setting(&mut self) {
        let change = || Command::Settings(settings::Command::ReturnKey);
        self.trial.act("Return makes a new line", change());
        let lines = |app: &Axio, _: &Window| app.send_key.new_line;
        self.trial.until("the setting is New line", 3, lines).await;
        self.start("one").await;
        self.press(RETURN).await;
        self.ends("plain, set to New line", 0, "one\n").await;
        self.press(with(COMMAND)).await;
        self.ends("with Command, set to New line", 1, "").await;
        self.went("with Command, set to New line", "one");

        self.trial.act("Return sends again", change());
        self.start("Back to sending").await;
        self.press(RETURN).await;
        self.ends("plain, set back", 1, "").await;
    }
}
