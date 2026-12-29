//! Only a hold or an explicitly started, foreground conversation can record.
//! The trial build defaults to generated audio instead of the microphone.
use super::*;
#[cfg(axio_apple_voice)]
use std::ffi::c_char;
use std::time::{Duration, Instant};

#[cfg(axio_apple_voice)]
unsafe extern "C" {
    fn axio_pause_reply(pause: bool) -> bool;
    fn axio_microphone_access() -> i32;
    fn axio_microphone_ask() -> bool;
    fn axio_speech_start(id: u64, source: i32, reply: *const c_char);
    fn axio_speech_end(id: u64, release: bool);
    fn axio_speech_poll(id: u64, bytes: *mut u8, capacity: usize, playing: bool) -> i32;
}

fn poll_interval(overlap: bool) -> Duration {
    Duration::from_millis(if overlap { 8 } else { 24 })
}

fn guidance(mic: bool, allowed: bool, interrupt: bool) -> &'static str {
    if !mic {
        "Generated input. The microphone is off. Launch with AXIO_VOICE_SOURCE=microphone to enable foreground controls."
    } else if !allowed {
        "Microphone input unavailable. Check the requirements below. Axio asks for the microphone only after you choose Allow microphone, and downloads no models."
    } else if interrupt {
        "Start conversation, then wait for Listening. When Speak to interrupt appears, talk over the reply. Esc ends the conversation."
    } else {
        "Start conversation, then wait for Listening. Use Speak now to interrupt playback. Esc ends the conversation."
    }
}

impl Axio {
    pub fn voice_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        #[cfg(axio_apple_voice)]
        let requirements="On this Mac, allow the microphone when you first dictate. This needs installed English speech recognition and an installed system voice. Local conversations also need Apple Intelligence. Availability is checked when you start.".to_owned();
        #[cfg(not(axio_apple_voice))]
        let requirements = crate::local::setup();
        let status = guidance(
            microphone(),
            allowed(),
            has_echo_control() && !self.voice.wait_for_playback,
        );
        let key = self.dictation_key();
        let message = format!(
            "{status}\n\n{requirements}\n\nHold {key} or Hold to dictate edits the draft. Hold to ask starts a single question. Spoken replies are {}. Length is {}. Save preferences in Settings to reuse these choices.",
            if self.replies.muted { "muted" } else { "on" },
            if self.replies.short {
                "short"
            } else {
                "standard"
            }
        );
        let response = window.prompt(
            PromptLevel::Info,
            "Local voice setup",
            Some(&message),
            &[PromptButton::cancel("Done")],
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let _ = response.await;
            let _ = this.update_in(cx, |app, _, _| app.confirming = false);
        })
        .detach();
    }
}

pub fn microphone() -> bool {
    // Integrated builds expose no generated speech unless explicitly launched
    // with a fixture. Voice controls start off and every capture rechecks them.
    match std::env::var_os("AXIO_VOICE_SOURCE") {
        Some(source) => source == "microphone",
        None => cfg!(feature = "voice-integrated"),
    }
}

pub fn conversation_sample() -> bool {
    matches!(
        std::env::var("AXIO_VOICE_SOURCE").as_deref(),
        Ok("sample-conversation" | "sample-interrupt")
    )
}

fn interruption_sample() -> bool {
    std::env::var("AXIO_VOICE_SOURCE").as_deref() == Ok("sample-interrupt")
}

pub fn has_echo_control() -> bool {
    #[cfg(axio_apple_voice)]
    {
        true
    }
    #[cfg(not(axio_apple_voice))]
    {
        crate::local::overlap_available()
    }
}

pub fn interruption_available() -> bool {
    (microphone() || (cfg!(axio_apple_voice) && interruption_sample())) && has_echo_control()
}

pub fn overlap_enabled(session: voice::HandsFree) -> bool {
    session.can_interrupt && interruption_available() && (microphone() || session.turn == 1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Access {
    Allowed,
    // macOS has not asked yet. Only a click on the button lets it.
    #[cfg(axio_apple_voice)]
    Ask,
    #[cfg(axio_apple_voice)]
    Denied,
    Unavailable,
}

impl Access {
    // Reads the current grant. It never makes the system ask.
    pub fn now() -> Self {
        #[cfg(not(axio_apple_voice))]
        if crate::local::available() {
            Self::Allowed
        } else {
            Self::Unavailable
        }
        #[cfg(axio_apple_voice)]
        // SAFETY: a read on the AppKit main thread, without pointers.
        match unsafe { axio_microphone_access() } {
            1 => Self::Allowed,
            2 => Self::Ask,
            3 => Self::Denied,
            _ => Self::Unavailable,
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Allowed => "Axio may use the microphone.",
            #[cfg(axio_apple_voice)]
            Self::Ask => "Axio needs the microphone to dictate.",
            #[cfg(axio_apple_voice)]
            Self::Denied => "The microphone is off for Axio. Turn it on, then reopen Axio.",
            Self::Unavailable => "Microphone unavailable. Check Settings → Voice setup.",
        }
    }

    pub fn action(self) -> Option<&'static str> {
        match self {
            #[cfg(axio_apple_voice)]
            Self::Ask => Some("Allow microphone…"),
            #[cfg(axio_apple_voice)]
            Self::Denied => Some("Open System Settings"),
            _ => None,
        }
    }
}

pub fn allowed() -> bool {
    Access::now() == Access::Allowed
}

pub fn end(id: u64, release: bool) {
    #[cfg(not(axio_apple_voice))]
    crate::local::end(id, release);
    #[cfg(axio_apple_voice)]
    // SAFETY: all three Swift entry points run on the AppKit main thread.
    unsafe {
        axio_speech_end(id, release)
    }
}

const HOLD_LONGER: &str = "Hold until recording starts.";
// Typing a character with the dictation key must not bring up a question.
const ASK_AFTER: Duration = Duration::from_millis(300);
pub(crate) const BATCH_TIMEOUT: Duration = Duration::from_secs(45);

fn expired(total: Duration, listening: Duration, finishing: Option<Duration>, batch: bool) -> bool {
    // Only allow the slower decoder extra time once input has closed.
    total >= Duration::from_secs(90)
        || match finishing {
            Some(elapsed) if batch => elapsed >= BATCH_TIMEOUT,
            Some(elapsed) => elapsed >= Duration::from_secs(8),
            None => listening >= Duration::from_secs(30),
        }
}

impl Axio {
    pub fn start_conversation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.voice_allowed(window)
            || self.voice.active.is_some()
            || self.voice.hands_free.is_some()
            || (!microphone() && !conversation_sample())
        {
            return;
        }
        if microphone() && !allowed() {
            self.offer_microphone();
            return;
        }
        self.interrupt_reply();
        self.focus_editor(window, cx);
        if let Some(id) = self.voice.start_conversation(self.target()) {
            self.listen(id, window, cx);
        } else {
            self.voice_message("Focus the prompt to start a conversation.".into());
        }
    }

    fn offer_microphone(&mut self) {
        let access = Access::now();
        #[cfg(axio_appkit)]
        transcript::announce(access.message());
        self.voice_message = Some(VoiceMessage::Microphone(access));
    }

    // The hold ends here. Recording starts with the next one, after the answer.
    fn without_microphone(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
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
                let here = app.voice_allowed(window) && app.voice.valid(app.target());
                app.cancel_voice();
                if here {
                    app.offer_microphone();
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Reached only from the button that the message shows.
    pub fn allow_microphone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match Access::now() {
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
                                _ => app.offer_microphone(),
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
            #[cfg(axio_apple_voice)]
            Access::Denied => {
                self.offer_microphone();
                cx.open_url(
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
                );
            }
            Access::Allowed => self.focus_editor(window, cx),
            Access::Unavailable => self.offer_microphone(),
        }
    }

    // Only a foreground conversation may reopen input during a spoken reply.
    // Without voice processing, wait for playback and the speaker tail to finish.
    fn wait_for_reply(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(24))
                    .await;
                let more = this.update_in(cx, |app, window, cx| {
                    let Some(session) = app.voice.hands_free.filter(|s| s.id == id) else {
                        return false;
                    };
                    let target = app.target();
                    if !app.voice_allowed(window) || !session.matches(target) {
                        app.drop_voice();
                        app.interrupt_reply();
                        cx.notify();
                        return false;
                    }
                    // read_aloud only leaves a reply queued for paired playback.
                    // Rechecking paths here could strand the queue on device removal.
                    let overlap = app.replies.queued.is_some();
                    if !overlap
                        && (app.replies.busy() || app.replies.wait_for_silence(Instant::now()))
                    {
                        return true;
                    }
                    if conversation_sample() && session.turn >= 2 {
                        app.cancel_voice();
                        app.voice_message("Two sample turns complete.".into());
                    } else if let Some(next) = app.voice.resume_conversation(id, target) {
                        app.listen(next, window, cx);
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

    pub fn listen(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if microphone() && !allowed() {
            self.without_microphone(id, window, cx);
            return;
        }
        self.notice.settle();
        let source = if let Some(session) = self.voice.hands_free {
            if session.can_interrupt && self.replies.queued.is_some() && microphone() {
                8
            } else if microphone() {
                5
            } else if interruption_sample() && session.turn == 1 {
                10
            } else if interruption_sample() && self.replies.queued.is_some() {
                9
            } else if session.turn == 1 {
                6
            } else {
                7
            }
        } else if microphone() {
            if self.voice.by_key() { 11 } else { 0 }
        } else if self.voice.holding(voice::Mode::Dictate) {
            1
        } else {
            match std::env::var("AXIO_VOICE_SOURCE").as_deref() {
                Ok("sample-stop") => 3,
                Ok("sample-chat") => 4,
                _ => 2,
            }
        };
        self.recording = false;
        if self.voice.hands_free.is_none()
            || !matches!(self.voice_message, Some(VoiceMessage::Status))
        {
            self.voice_message = None;
        }
        // Wait until the listening indicator has been drawn. A release in this
        // interval must never start the microphone.
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| {
                let Some(hold) = app.voice.active.filter(|h| h.id == id) else {
                    return;
                };
                // Nothing was recorded yet, so a finished hold has no words to keep.
                if !app.voice_allowed(window)
                    || !app.voice.valid(app.target())
                    || (matches!(source, 5 | 8) && hold.released)
                {
                    app.stop_voice();
                    app.interrupt_reply();
                    cx.notify();
                    return;
                }
                if matches!(source, 0 | 11) && hold.released {
                    app.cancel_voice();
                    app.interrupt_reply();
                    app.voice_message(HOLD_LONGER.into());
                    cx.notify();
                    return;
                }
                let reply = app.replies.queued.as_ref();
                let source = match (source, reply) {
                    (8, None) => 5,
                    (9, None) => 7,
                    _ => source,
                };
                #[cfg(not(axio_apple_voice))]
                crate::local::start(id, source, reply.map(|s| s.as_c_str()));
                #[cfg(axio_apple_voice)]
                // SAFETY: Swift copies the current reply synchronously. No other chat is consulted.
                unsafe {
                    axio_speech_start(id, source, reply.map_or(std::ptr::null(), |s| s.as_ptr()))
                }
                if source == 9 {
                    app.play_queued(window, cx);
                    cx.notify();
                }
                if hold.released {
                    end(id, true);
                }
                app.poll_speech(id, window, cx);
            });
        });
    }

    fn poll_speech(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let start = Instant::now();
            let mut listening = start;
            let mut finalizing = None;
            let mut limited = false;
            #[cfg(not(axio_apple_voice))]
            let batch = crate::local::uses_batch_recognition();
            #[cfg(axio_apple_voice)]
            let batch = false;
            let mut buffer = vec![0u8; 65_536];
            let mut overlap=false;
            loop {
                cx.background_executor()
                    .timer(poll_interval(overlap))
                    .await;
                let more = this.update_in(cx, |app, window, cx| {
                    let Some(hold) = app.voice.active.filter(|h| h.id == id) else {
                        return false;
                    };
                    let now = app.target();
                    if !app.voice.transcribing()
                        && (!app.voice_allowed(window) || !app.voice.valid(now))
                    {
                        app.drop_voice();
                        app.interrupt_reply();
                        cx.notify();
                        return false;
                    }
                    if hold.released {
                        finalizing.get_or_insert_with(Instant::now);
                    }
                    let playing = app.replies.speaking || app.replies.queued.is_some();
                    overlap=playing && app.voice.hands_free.is_some();
                    if playing {
                        listening = Instant::now();
                    }
                    // Leave headroom for the last audio buffer under the decoder's 30 s cap.
                    if app.recording && listening.elapsed() >= Duration::from_secs(29)
                        && app.voice.finish_dictation(id, now)
                    {
                        end(id, true);
                        app.recording = false;
                        limited = true;
                        finalizing = Some(Instant::now());
                        cx.notify();
                        return true;
                    }
                    let timed_out = expired(start.elapsed(), listening.elapsed(), finalizing.map(|t| t.elapsed()), batch);
                    // SAFETY: Swift copies at most capacity bytes during the call.
                    let result = if timed_out {
                        -5
                    } else {
                        #[cfg(not(axio_apple_voice))]
                        { crate::local::poll(id, &mut buffer, app.replies.queued.is_some()) }
                        #[cfg(axio_apple_voice)]
                        unsafe { axio_speech_poll(id, buffer.as_mut_ptr(), buffer.len(), playing) }
                    };
                    if result == -8 && app.voice.disable_overlap(id) {
                        end(id, false);
                        app.recording = false;
                        app.play_queued(window, cx);
                        app.wait_for_reply(id, window, cx);
                        cx.notify();
                        return false;
                    }
                    #[cfg(not(axio_apple_voice))]
                    if result == -11 && app.voice.accepts_interruption(id,now) {
                        app.cancel_voice();
                        app.interrupt_reply();
                        app.voice_message("Heard the speaker. Conversation ended. Mic off.".into());
                        cx.notify();
                        return false;
                    }
                    if matches!(result, -9 | -10) && app.voice.accepts_interruption(id, now) {
                        if app.replies.speaking {
                            // SAFETY: only the active foreground turn controls this playback.
                            let paused = result == -9;
                            #[cfg(not(axio_apple_voice))]
                            { app.replies.paused = paused; }
                            #[cfg(axio_apple_voice)]
                            if unsafe { axio_pause_reply(paused) } {
                                app.replies.paused = paused;
                            } else if !paused && app.replies.paused {
                                app.replies.quiet();
                            }
                            cx.notify();
                        }
                        return true;
                    }
                    if result == -7 && app.voice.accepts_interruption(id, now) {
                        // Quiet the speaker but keep this recognizer and its first words.
                        app.replies.quiet();
                        cx.notify();
                        return true;
                    }
                    if result == 0 || result == 1 {
                        if app.recording != (result == 1) {
                            app.recording = result == 1;
                            if app.recording {
                                app.play_queued(window, cx);
                            }
                            cx.notify();
                        }
                        return true;
                    }
                    if result == -6
                        && app.voice.release(voice::Mode::Conversation, now, false) == Some(id)
                    {
                        end(id, true);
                        app.recording = false;
                        cx.notify();
                        return true;
                    }
                    if result > 1 {
                        let words = buffer
                            .get(..(result - 1) as usize)
                            .and_then(|b| std::str::from_utf8(b).ok())
                            .unwrap_or_default();
                        let effect = app.voice.event(id, 1, true, now, words);
                        end(id, false);
                        app.recording = false;
                        app.apply_voice(effect, false, limited, window, cx);
                        if app.voice.hands_free.is_some_and(|s| s.id == id) {
                            app.wait_for_reply(id, window, cx);
                        }
                    } else {
                        let hands_free = app.voice.hands_free.is_some();
                        app.cancel_voice();
                        app.interrupt_reply();
                        let reason = match result {
                            #[cfg(not(axio_apple_voice))]
                            -2 => "Local recognition unavailable. Check the speech libraries and model.",
                            #[cfg(axio_apple_voice)]
                            -2 => "On-device English recognition unavailable. No audio sent.",
                            -3 => HOLD_LONGER,
                            -4 => "Microphone unavailable. Check local speech setup and permissions.",
                            -5 if hands_free => "Conversation timed out. Mic off.",
                            -5 => "Time limit reached. Try a shorter phrase.",
                            _ => "Could not transcribe locally. No changes made.",
                        };
                        app.voice_message(if hands_free && result != -5 {
                            format!("Conversation ended. Mic off. {reason}")
                        } else {
                            reason.into()
                        });
                    }
                    cx.notify();
                    false
                });
                if !matches!(more, Ok(true)) {
                    end(id, false);
                    break;
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_dictation_reports_the_cutoff_and_undo() {
        assert!(!crate::voice::insert_feedback(false).contains("limit"));
        let limited = crate::voice::insert_feedback(true);
        assert!(limited.contains("limit") && limited.contains("Undo"));
    }

    #[test]
    fn batch_decoding_can_finish_after_input_closes_without_extending_capture() {
        let s = Duration::from_secs;
        assert!(!expired(s(31), s(31), Some(s(2)), false));
        assert!(expired(s(30), s(30), None, false));
        assert!(!expired(s(38), s(38), Some(s(10)), true));
        assert!(expired(s(38), s(38), None, true));
        assert!(expired(s(19), s(19), Some(s(8)), false));
        assert!(expired(s(59), s(59), Some(s(45)), true));
        assert!(expired(s(90), s(5), Some(s(2)), true));
    }
}

#[cfg(test)]
#[test]
fn setup_explains_the_active_route_and_interruption_costs() {
    let sample = guidance(false, false, false);
    assert!(sample.contains("Generated") && sample.contains("AXIO_VOICE_SOURCE=microphone"));
    let off = guidance(true, false, false);
    assert!(off.contains("unavailable") && !off.contains("Start conversation"));
    assert!(guidance(true, true, false).contains("Speak now"));
    assert!(guidance(true, true, true).contains("Speak to interrupt"));
    assert!(poll_interval(true) < Duration::from_millis(10));
    assert_eq!(poll_interval(false), Duration::from_millis(24));
}
