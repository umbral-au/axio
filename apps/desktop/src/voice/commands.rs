//! What the commands of this part do.
use super::Command;
use crate::*;

impl Axio {
    pub fn run_voice(
        &mut self,
        cmd: Command,
        #[cfg_attr(not(feature = "voice-local"), expect(unused_variables))] keep_settings: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match cmd {
            Command::Input(input) => self.voice_input(input, window, cx),
            Command::KeptWords(copy) => {
                self.voice_message = None;
                if let Some(words) = self.kept_words.take()
                    && copy
                {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(words));
                    self.tell("Dictated words copied.");
                }
                self.focus_editor(window, cx);
            }
            Command::AllowMicrophone(shown) => self.allow_microphone(shown, window, cx),
            Command::Model => self.speech_model(window, cx),
            Command::FetchModel(start) => self.fetch_model(start, window, cx),
            Command::ToggleKey => self.toggle_dictation_key(),
            Command::ToggleStyle => self.toggle_dictation_style(),
            Command::NextSpelling => self.next_spelling(),
            Command::Words => self.open_picker(crate::Command::Voice(cmd), window, cx),
            Command::EditWord(word) => self.edit_word(&word, cx),
            Command::AddWord(word) => self.change_word(&word, true, cx),
            Command::RemoveWord(word) => self.change_word(&word, false, cx),
            #[cfg(feature = "voice-local")]
            Command::StartConversation => self.start_conversation(window, cx),
            #[cfg(feature = "voice-local")]
            Command::SpeakNow => self.speak_now(window, cx),
            #[cfg(feature = "voice-local")]
            Command::Setup => self.voice_setup(window, cx),
            #[cfg(feature = "voice-local")]
            Command::Toggle => {
                if cfg!(feature = "voice-integrated") && !self.decision_pending(window) {
                    self.interrupt_reply();
                    self.drop_voice();
                    self.voice_controls = !self.voice_controls;
                    self.tell(if self.voice_controls {
                        "Local voice selected. Mic off until you hold a button or start a conversation."
                    } else {
                        "Agent selected. Voice off. Sending requires confirmation."
                    });
                    self.focus_editor(window, cx);
                }
            }
            #[cfg(feature = "voice-local")]
            Command::ToggleInterruption => {
                self.voice.wait_for_playback = !self.voice.wait_for_playback;
            }
            #[cfg(feature = "voice-local")]
            Command::ToggleShortReplies => {
                self.replies.short = !self.replies.short;
            }
            #[cfg(feature = "voice-local")]
            Command::ToggleReplies => {
                self.replies.muted = !self.replies.muted;
                self.replies.quiet();
                if !keep_settings {
                    self.focus_editor(window, cx);
                }
            }
        }
    }
}
