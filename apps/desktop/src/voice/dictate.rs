//! From a held key to words: the microphone, the recogniser and the speech
//! model that it needs. Nothing records unless a key or button is held, and
//! neither sound nor words are ever written to disk.
use crate::speech_model::{self, MODEL, Status, Store};
use crate::*;
use dictation::{Dictation, Failure, Recogniser, State, engine};
use std::time::Duration;

const HOLD_LONGER: &str = "Hold until recording starts.";
// Typing a character with the dictation key must not bring up a question.
const ASK_AFTER: Duration = Duration::from_millis(300);
const POLL: Duration = Duration::from_millis(24);

// macOS can recognise speech itself, which serves until the model is there.
const SYSTEM: bool = cfg!(all(axio_apple_voice, not(feature = "navigation-trial")));

#[cfg(axio_apple_voice)]
unsafe extern "C" {
    fn axio_microphone_access() -> i32;
    fn axio_microphone_ask() -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Access {
    Allowed,
    // macOS has not asked yet. Only a click on the button lets it.
    #[cfg(axio_apple_voice)]
    Ask,
    Denied,
    #[cfg(target_os = "macos")]
    Unavailable,
}

impl Access {
    // Reads the current grant. It never makes the system ask. Windows and
    // Linux tell only when the microphone is opened.
    pub fn now() -> Self {
        #[cfg(axio_apple_voice)]
        if SYSTEM {
            // SAFETY: a read on the AppKit main thread, without pointers.
            return match unsafe { axio_microphone_access() } {
                1 => Self::Allowed,
                2 => Self::Ask,
                3 => Self::Denied,
                _ => Self::Unavailable,
            };
        }
        // Only the ordinary build for macOS can ask for the microphone.
        #[cfg(target_os = "macos")]
        if cfg!(not(feature = "navigation-trial")) {
            return Self::Unavailable;
        }
        Self::Allowed
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Allowed => "Axio may use the microphone.",
            #[cfg(axio_apple_voice)]
            Self::Ask => "Axio needs the microphone to dictate.",
            Self::Denied if cfg!(target_os = "macos") => {
                "The microphone is off for Axio. Turn it on, then reopen Axio."
            }
            Self::Denied if cfg!(windows) => {
                "Windows keeps the microphone off for desktop apps. Turn it on and try again."
            }
            Self::Denied => "This account may not use the microphone.",
            #[cfg(target_os = "macos")]
            Self::Unavailable => "This build of Axio can’t use the microphone.",
        }
    }

    pub fn action(self) -> Option<&'static str> {
        match self {
            #[cfg(axio_apple_voice)]
            Self::Ask => Some("Allow microphone…"),
            Self::Denied if cfg!(target_os = "macos") => Some("Open System Settings"),
            Self::Denied if cfg!(windows) => Some("Open Windows Settings"),
            _ => None,
        }
    }
}

/// The recording that is going on, and what the next one needs.
pub struct Speech {
    recogniser: Recogniser,
    running: Option<(u64, Running)>,
    pub model: Store,
}

enum Running {
    Own(Dictation),
    #[cfg(axio_apple_voice)]
    System(system::Recording),
}

impl Speech {
    pub fn new() -> Self {
        let data = drafts::data_dir().ok();
        let path = data
            .as_deref()
            .map(|data| MODEL.path(&drafts::speech::path(data)));
        Self {
            recogniser: Recogniser::new(move || {
                let path = path.as_deref().ok_or(Failure::Model)?;
                #[cfg(feature = "navigation-trial")]
                return trial::open(path);
                #[cfg(not(feature = "navigation-trial"))]
                engine::open(MODEL, path)
            }),
            running: None,
            model: Store::new(MODEL, data),
        }
    }

    fn start(&mut self, id: u64, by_key: bool, words: Vec<String>) {
        #[cfg(axio_apple_voice)]
        if SYSTEM && self.model.status() != Status::Ready {
            let recording = system::Recording::start(id, by_key);
            self.running = Some((id, Running::System(recording)));
            return;
        }
        let _ = by_key;
        #[cfg(feature = "navigation-trial")]
        let source = trial::source;
        #[cfg(not(feature = "navigation-trial"))]
        let source = dictation::microphone::open;
        let recording = self.recogniser.listen(source, words);
        self.running = Some((id, Running::Own(recording)));
    }

    fn state(&mut self, id: u64) -> State {
        match &mut self.running {
            Some((now, Running::Own(recording))) if *now == id => recording.state(),
            #[cfg(axio_apple_voice)]
            Some((now, Running::System(recording))) if *now == id => recording.state(),
            _ => State::Done(Err(Failure::TooShort)),
        }
    }

    /// Lets go of a recording, or drops it with everything it heard. False if
    /// it was not one of these.
    pub fn end(&mut self, id: u64, release: bool) -> bool {
        let Some((_, running)) = self.running.as_mut().filter(|(now, _)| *now == id) else {
            return false;
        };
        if !release {
            self.running = None;
            return true;
        }
        match running {
            Running::Own(recording) => recording.release(),
            #[cfg(axio_apple_voice)]
            Running::System(recording) => recording.release(),
        }
        true
    }
}

fn reason(why: Failure) -> &'static str {
    match why {
        Failure::TooShort => HOLD_LONGER,
        Failure::NoMicrophone => "No microphone found. Connect one and try again.",
        Failure::Denied => Access::Denied.message(),
        Failure::Busy => "Another app is using the microphone.",
        Failure::Silent => "The microphone sends no sound. Check that it isn’t muted.",
        Failure::NoWords => voice::Refusal::NoSpeech.message(),
        Failure::Model => "Dictation needs a speech model.",
        Failure::Processor => "This processor can’t run the speech model. It needs AVX2.",
        Failure::Engine => "Could not transcribe on this device. Nothing inserted.",
    }
}

fn megabytes(bytes: u64) -> u64 {
    bytes / 1_000_000
}

/// What Settings says about things outside the app. The answers take the
/// system or the disk a moment, so the page keeps them instead of asking on
/// each draw.
#[derive(Clone, Copy)]
pub struct Outside {
    /// The system acts on Ctrl+Space before Axio can see it.
    pub space_taken: bool,
    pub model: Status,
    #[cfg(feature = "voice-local")]
    pub can_interrupt: bool,
}

impl Axio {
    pub fn read_outside(&self) -> Outside {
        Outside {
            space_taken: self.space_taken(),
            model: self.speech.model.status(),
            #[cfg(feature = "voice-local")]
            can_interrupt: speech::interruption_available(),
        }
    }
}

/// What Settings says about the model.
pub fn model_hint(status: Status) -> String {
    match status {
        Status::Missing(_) if SYSTEM => "Uses macOS".into(),
        Status::Missing(_) => "Not downloaded".into(),
        Status::Arriving(seen) => format!("{} %", seen * 100 / MODEL.bytes),
        Status::Ready => "On this device".into(),
    }
}

fn model_message(status: Status, key: &str) -> String {
    let size = megabytes(MODEL.bytes);
    match status {
        Status::Missing(None) => format!(
            "Dictation needs a speech model by NVIDIA. It is {size} MB, downloaded once and kept on this device."
        ),
        Status::Missing(Some(why)) => why.into(),
        Status::Arriving(seen) => format!(
            "Downloading the speech model · {} of {size} MB",
            megabytes(seen)
        ),
        Status::Ready => format!("Ready. Hold {key} and speak."),
    }
}

impl Axio {
    pub fn model_message(&self) -> String {
        model_message(self.speech.model.status(), self.dictation_key())
    }

    /// The button beside that message, and whether it starts a download.
    pub fn model_action(&self) -> (Option<&'static str>, bool) {
        match self.speech.model.status() {
            Status::Missing(None) => (Some("Download"), true),
            Status::Missing(Some(_)) => (Some("Try again"), true),
            Status::Arriving(_) => (Some("Stop"), false),
            Status::Ready => (None, false),
        }
    }

    fn offer(&mut self, message: VoiceMessage) {
        #[cfg(axio_appkit)]
        match &message {
            VoiceMessage::Microphone(access) => transcript::announce(access.message()),
            VoiceMessage::Model => transcript::announce(&self.model_message()),
            _ => {}
        }
        self.voice_message = Some(message);
    }

    // What has to happen before the first recording.
    fn missing(&self) -> Option<VoiceMessage> {
        let access = Access::now();
        if access != Access::Allowed {
            Some(VoiceMessage::Microphone(access))
        } else if SYSTEM || self.speech.model.status() == Status::Ready {
            None
        } else if engine::supported() {
            Some(VoiceMessage::Model)
        } else {
            Some(VoiceMessage::Text(reason(Failure::Processor).into()))
        }
    }

    // The hold ends here. Recording starts with the next one, after the answer.
    pub fn instead_of_recording(
        &mut self,
        id: u64,
        message: VoiceMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wait = if self.voice.by_key() {
            ASK_AFTER
        } else {
            Duration::ZERO
        };
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update_in(cx, |app, window, cx| {
                if app.voice.active.is_none_or(|h| h.id != id) {
                    return;
                }
                let here = app.voice_allowed(window, cx) && app.voice.valid(app.target());
                app.cancel_voice();
                if here {
                    app.offer(message);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Records for the hold `id` and writes its words into the draft.
    pub fn dictate(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(message) = self.missing() {
            self.instead_of_recording(id, message, window, cx);
            return;
        }
        self.notice.settle();
        self.recording = false;
        self.voice_message = None;
        // Wait until the row under the prompt has been drawn. A release before
        // that must never start the microphone.
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| app.start_dictation(id, window, cx));
        });
    }

    // A hidden window draws no frames, so its trial calls this itself.
    pub fn start_dictation(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hold) = self.voice.active.filter(|h| h.id == id) else {
            return;
        };
        if self
            .speech
            .running
            .as_ref()
            .is_some_and(|(now, _)| *now == id)
        {
            return;
        }
        if !self.voice_allowed(window, cx) || !self.voice.valid(self.target()) {
            self.stop_voice();
        } else if hold.released {
            self.cancel_voice();
            self.voice_message(HOLD_LONGER.into());
        } else {
            let words = self.writing.words.iter().map(|w| w.written.clone());
            let words = words.collect();
            self.speech.start(id, self.voice.by_key(), words);
            self.follow_dictation(id, window, cx);
            return;
        }
        cx.notify();
    }

    fn follow_dictation(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let more = this.update_in(cx, |app, window, cx| app.dictation_step(id, window, cx));
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn dictation_step(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // A window that just got narrow may not have drawn the chat yet.
        self.keep_chat(window, cx);
        if self.voice.recording(id) && self.voice.by_key() && !self.key_held() {
            // Another app got the event for the key coming up.
            self.act(
                Command::Voice(voice::Command::Input(voice::Input::KeyUp)),
                window,
                cx,
            );
        }
        if self.voice.active.is_none_or(|h| h.id != id) {
            self.speech.end(id, false);
            return false;
        }
        let now = self.target();
        if !self.voice.transcribing() && (!self.voice_allowed(window, cx) || !self.voice.valid(now))
        {
            self.drop_voice();
            cx.notify();
            return false;
        }
        match self.speech.state(id) {
            State::Opening => return true,
            State::Recording => {
                if self.voice.recording(id) && !std::mem::replace(&mut self.recording, true) {
                    cx.notify();
                }
                return true;
            }
            State::Finishing => {
                // The recording ended by itself.
                if self.voice.finish_dictation(id, now) {
                    self.recording = false;
                    cx.notify();
                }
                return true;
            }
            State::Done(Ok(heard)) => {
                self.voice.finish_dictation(id, now);
                let effect = self.voice.event(id, 1, true, now, &heard.text);
                self.speech.end(id, false);
                self.recording = false;
                self.apply_voice(effect, false, heard.ended, window, cx);
            }
            State::Done(Err(why)) => {
                self.cancel_voice();
                self.no_words(why);
            }
        }
        cx.notify();
        false
    }

    fn no_words(&mut self, why: Failure) {
        match why {
            Failure::Denied => self.offer(VoiceMessage::Microphone(Access::Denied)),
            Failure::Model => {
                self.speech.model.refused();
                self.look_outside();
                self.offer(VoiceMessage::Model);
            }
            _ => self.voice_message(reason(why).into()),
        }
    }

    // Reached only from the button that the message shows.
    pub fn allow_microphone(&mut self, shown: Access, window: &mut Window, cx: &mut Context<Self>) {
        // Only macOS can tell that the answer has changed since.
        let now = if cfg!(target_os = "macos") {
            Access::now()
        } else {
            shown
        };
        match now {
            #[cfg(axio_apple_voice)]
            Access::Ask => {
                if !ask::allowed() {
                    return;
                }
                // SAFETY: called on the AppKit main thread, without pointers.
                if !unsafe { axio_microphone_ask() } {
                    self.voice_message = Some(VoiceMessage::Microphone(Access::Unavailable));
                    return;
                }
                self.voice_message("Answer the question from macOS.".into());
                self.wait_for_microphone(window, cx);
            }
            Access::Allowed => self.focus_editor(window, cx),
            #[cfg(target_os = "macos")]
            Access::Unavailable => self.offer(VoiceMessage::Microphone(Access::Unavailable)),
            Access::Denied => {
                self.offer(VoiceMessage::Microphone(Access::Denied));
                if cfg!(target_os = "macos") {
                    cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone");
                } else if cfg!(windows) {
                    cx.open_url("ms-settings:privacy-microphone");
                }
            }
        }
    }

    #[cfg(axio_apple_voice)]
    fn wait_for_microphone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..480 {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let more = this.update_in(cx, |app, window, cx| {
                    match Access::now() {
                        Access::Ask => return true,
                        Access::Allowed if app.voice.active.is_none() => {
                            let key = app.dictation_key();
                            app.voice_message(format!("Ready. Hold {key} and speak."));
                            app.focus_editor(window, cx);
                        }
                        Access::Allowed => {}
                        access => app.offer(VoiceMessage::Microphone(access)),
                    }
                    cx.notify();
                    false
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Starts the download or stops it.
    pub fn fetch_model(&mut self, start: bool, window: &mut Window, cx: &mut Context<Self>) {
        if start {
            self.speech.model.fetch();
            self.offer(VoiceMessage::Model);
            if matches!(self.speech.model.status(), Status::Arriving(_)) {
                self.follow_download(window, cx);
            }
        } else {
            self.speech.model.stop();
            self.voice_message("Download stopped. Nothing was kept.".into());
        }
        self.look_outside();
        self.focus_editor(window, cx);
    }

    fn follow_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let more = this.update_in(cx, |app, _, cx| {
                    let arrived = app.speech.model.arrived();
                    if arrived {
                        app.look_outside();
                    }
                    if arrived && app.voice.active.is_none() {
                        app.offer(VoiceMessage::Model);
                    }
                    cx.notify();
                    !arrived && matches!(app.speech.model.status(), Status::Arriving(_))
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn remove_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(data) = drafts::data_dir() else {
            return;
        };
        self.cancel_voice();
        self.speech.recogniser.unload();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { speech_model::remove(MODEL, &data) })
                .await;
            let _ = this.update_in(cx, |app, _, cx| {
                if result.is_ok() {
                    app.speech.model.removed();
                    app.look_outside();
                    app.tell("Speech model removed.");
                } else {
                    app.fail("Could not remove the speech model. Close other Axio windows first.");
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What recognises speech, where it comes from and what can be done.
    pub fn speech_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        let status = self.speech.model.status();
        let (title, choice, back) = match status {
            _ if !engine::supported() => ("Speech model", None, "Done"),
            Status::Missing(_) => ("Download the speech model?", Some("Download"), "Cancel"),
            Status::Arriving(_) => (
                "Downloading the speech model",
                Some("Stop download"),
                "Continue",
            ),
            Status::Ready => ("Speech model", Some("Remove"), "Done"),
        };
        let detail = model_detail(status, engine::supported());
        let answers = choice.into_iter().map(|label| (label, ())).collect();
        let response = decision::ask_or(back, title, &detail, answers, window, cx);
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let chosen = response.await.is_some();
            let _ = this.update_in(cx, |app, window, cx| {
                app.confirming = false;
                if chosen {
                    match status {
                        Status::Missing(_) => app.fetch_model(true, window, cx),
                        Status::Arriving(_) => app.fetch_model(false, window, cx),
                        Status::Ready => app.remove_model(window, cx),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn model_detail(status: Status, supported: bool) -> String {
    let size = megabytes(MODEL.bytes);
    let mut detail = match status {
        _ if !supported => reason(Failure::Processor).to_owned(),
        Status::Missing(_) => format!(
            "Axio downloads it once from huggingface.co, checks it and keeps it in its data folder. It takes {size} MB on disk, and about 1 GB of memory while you dictate."
        ),
        Status::Arriving(seen) => format!("{} of {size} MB have arrived.", megabytes(seen)),
        Status::Ready => format!(
            "It is on this device and takes {size} MB on disk, and about 1 GB of memory while you dictate."
        ),
    };
    if SYSTEM && status != Status::Ready {
        detail.push_str("\n\nWithout it, dictation uses the speech recognition of macOS.");
    }
    detail.push_str(
        "\n\nSpeech is recognised on this device. Axio neither sends nor saves what you say.",
    );
    detail.push_str(&format!("\n\nModel: {}.", MODEL.credit));
    detail
}

/// The recogniser that macOS brings along.
#[cfg(axio_apple_voice)]
mod system {
    use super::*;
    use dictation::{Ended, Heard};
    use std::{ffi::c_char, time::Instant};

    unsafe extern "C" {
        fn axio_speech_start(id: u64, source: i32, reply: *const c_char);
        fn axio_speech_end(id: u64, release: bool);
        fn axio_speech_poll(id: u64, bytes: *mut u8, capacity: usize, playing: bool) -> i32;
    }

    // It takes less than 30 seconds of sound, and a moment to finish.
    const LIMIT: Duration = Duration::from_secs(29);
    const FINISH: Duration = Duration::from_secs(8);

    pub struct Recording {
        id: u64,
        recording: Option<Instant>,
        released: Option<Instant>,
        ended: Ended,
        buffer: Vec<u8>,
    }

    impl Recording {
        pub fn start(id: u64, by_key: bool) -> Self {
            // SAFETY: called on the AppKit main thread, with no reply to copy.
            unsafe { axio_speech_start(id, if by_key { 11 } else { 0 }, std::ptr::null()) };
            Self {
                id,
                recording: None,
                released: None,
                ended: Ended::Released,
                buffer: vec![0; 65_536],
            }
        }

        pub fn release(&mut self) {
            if self.released.is_none() {
                self.released = Some(Instant::now());
                // SAFETY: called on the AppKit main thread, without pointers.
                unsafe { axio_speech_end(self.id, true) };
            }
        }

        pub fn state(&mut self) -> State {
            if self.released.is_none() && self.recording.is_some_and(|at| at.elapsed() >= LIMIT) {
                self.ended = Ended::TimeLimit;
                self.release();
            }
            if self.released.is_some_and(|at| at.elapsed() >= FINISH) {
                return State::Done(Err(Failure::Engine));
            }
            let buffer = &mut self.buffer;
            // SAFETY: Swift copies at most the length of the buffer.
            let result =
                unsafe { axio_speech_poll(self.id, buffer.as_mut_ptr(), buffer.len(), false) };
            match result {
                0 if self.released.is_some() => State::Finishing,
                0 => State::Opening,
                1 => {
                    self.recording.get_or_insert_with(Instant::now);
                    State::Recording
                }
                n if n > 1 => {
                    let words = buffer.get(..n as usize - 1).unwrap_or_default();
                    State::Done(Ok(Heard {
                        text: String::from_utf8_lossy(words).into_owned(),
                        ended: self.ended,
                    }))
                }
                -2 => State::Done(Err(Failure::Model)),
                -3 => State::Done(Err(Failure::TooShort)),
                -4 => State::Done(Err(Failure::Denied)),
                _ => State::Done(Err(Failure::Engine)),
            }
        }
    }

    impl Drop for Recording {
        fn drop(&mut self) {
            // SAFETY: called on the AppKit main thread, without pointers.
            unsafe { axio_speech_end(self.id, false) };
        }
    }
}

/// A window under test has no microphone and hears the same words each time.
#[cfg(feature = "navigation-trial")]
mod trial {
    use super::*;
    use dictation::{Feed, Hear, Opened};

    struct Script;

    impl Hear for Script {
        fn hear(&mut self, _: &[f32], words: &[String]) -> Result<String, Failure> {
            Ok(format!("um, tide tables {}", words.join(" ")))
        }
    }

    pub fn open(path: &std::path::Path) -> Result<Box<dyn Hear>, Failure> {
        match MODEL.check(path) {
            Ok(true) => Ok(Box::new(Script)),
            _ => Err(Failure::Model),
        }
    }

    pub fn source(feed: Feed) -> Result<Opened, Failure> {
        feed.sound(vec![0.1; 4_800]);
        Ok(Opened::new(48_000, 1, feed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAILURES: [Failure; 9] = [
        Failure::TooShort,
        Failure::NoMicrophone,
        Failure::Denied,
        Failure::Busy,
        Failure::Silent,
        Failure::NoWords,
        Failure::Model,
        Failure::Processor,
        Failure::Engine,
    ];

    #[test]
    fn each_failure_gives_its_own_reason() {
        for (i, why) in FAILURES.iter().enumerate() {
            assert!(FAILURES[..i].iter().all(|w| reason(*w) != reason(*why)));
        }
    }

    #[test]
    fn a_download_is_offered_with_its_size_and_who_made_the_model() {
        let offer = model_message(Status::Missing(None), "Ctrl+Space");
        assert!(offer.contains("NVIDIA") && offer.contains(" MB"));
        let detail = model_detail(Status::Missing(None), true);
        assert!(detail.contains("huggingface.co") && detail.contains(MODEL.credit));
        assert!(detail.contains("uses the speech recognition of macOS") == SYSTEM);
        let ready = model_detail(Status::Ready, true);
        assert!(ready.contains(MODEL.credit) && !ready.contains("Without it"));
        assert!(!model_detail(Status::Missing(None), false).contains("huggingface"));
        assert_eq!(
            model_message(Status::Ready, "Ctrl+Space"),
            "Ready. Hold Ctrl+Space and speak."
        );
        assert_eq!(model_message(Status::Missing(Some("Why.")), ""), "Why.");
    }

    #[test]
    fn a_recording_answers_only_for_its_own_hold() {
        let mut speech = Speech {
            recogniser: Recogniser::new(|| Err(Failure::Model)),
            running: None,
            model: Store::new(MODEL, None),
        };
        assert!(!speech.end(1, true) && !speech.end(1, false));
        let recording = speech
            .recogniser
            .listen(|_| Err(Failure::NoMicrophone), Vec::new());
        speech.running = Some((7, Running::Own(recording)));
        assert_eq!(speech.state(6), State::Done(Err(Failure::TooShort)));
        assert!(!speech.end(6, false) && speech.running.is_some());
        assert!(speech.end(7, true) && speech.running.is_some());
        assert!(speech.end(7, false) && speech.running.is_none());
    }
}
