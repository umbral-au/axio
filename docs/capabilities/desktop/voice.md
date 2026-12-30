# Voice in Desktop

For the rest of the application, see [AUT-037](README.md).

## AUT-034 · Hands-free voice mode

- **Need.** Dictate a prompt or ask about work without sending a turn.
- **Behaviour.** Hold a key in the prompt or the scratchpad to dictate, or
  choose dictation or a question with a button before speaking. Dictation
  edits only the focused draft. Words that arrive after the draft changed
  are kept in memory to copy and are never inserted. Every desktop build
  has dictation. It uses a speech model on the device, which Axio
  downloads only after a click, checks against a fixed size and checksum
  and removes on request. macOS can dictate without it. The
  [text rules](../../../apps/desktop/dictation/src/text.rs) drop fillers and
  spoken corrections, write marks by name, use the user's own words and
  Australian, British or American spelling, and fit the result to the
  text around the cursor. Their
  [tests](../../../apps/desktop/dictation/tests/text.rs) use typed transcripts,
  not real speech.
  [Key tests](../../../apps/desktop/src/voice/dictation_key.rs) tell the key from a
  shortcut, [session tests](../../../apps/desktop/src/voice.rs) cover taps, late
  words and a changed draft, and the
  [key trial](../../../apps/desktop/tests/window/dictation.rs) holds it in a
  hidden window without a microphone. On X11 the trial also checks that no
  recording begins if Control was down before the prompt had the keyboard,
  and that Axio says so.
  [Recording tests](../../../apps/desktop/dictation/src/listen.rs) feed made-up
  sound through release, cancellation, time limit and a microphone that
  goes away. [Model tests](../../../apps/desktop/dictation/tests/model.rs) refuse
  short and changed files, [download tests](../../../apps/desktop/src/voice/speech_model.rs)
  stop, fail, retry and remove, and [helper tests](../../../apps/cli/src/speech_model.rs)
  follow redirects from a local server. A question can read status, show the
  selected or sole running turn in a project, or ask to stop the selected
  turn. Free-form
  questions can start a local conversation with optional spoken replies.
  Speech cannot start a provider turn or confirm an action. An explicit
  launch opt-in allows manual submission of an idle draft through the
  same confirmation as the regular app. [Shortcut tests](../../../apps/desktop/src/keys.rs)
  separate this action from holding a voice control. Voice setup reports
  local prerequisites without opening the microphone. The spoken rendering
  abbreviates long answers and directs the listener to the chat for code
  and tables. It leaves the transcript and follow-up context intact.
  [Playback tests](../../../apps/desktop/src/voice/conversation.rs) exercise short and
  standard output. [Session tests](../../../apps/desktop/src/voice.rs) check that
  waiting for playback persists across turns without disabling later
  sessions when the preference changes. The
  [voice window trial](../../../apps/desktop/tests/window/voice_settings.rs) checks mute,
  reply length, cancellation feedback and hiding unsupported interruption controls with generated
  input and no active audio device.
  [Session tests](../../../apps/desktop/src/voice.rs) cover keyboard interruption
  and a time limit that finalizes dictation once without acting on a
  partial question. The [speech trial](../../../apps/desktop/tests/SpeechTrial.swift)
  exercises the interval between a physical release and the window event.
- **Scope.** [Dictation](../../../apps/desktop/docs/voice.md#dictate-into-a-prompt) is in
  every desktop build. Questions, conversations and spoken replies need the
  optional [integrated build](../../../apps/desktop/docs/voice.md#local-voice-in-the-regular-app),
  which starts in agent mode. Showing the voice controls never starts capture.
  Separate trials use generated speech by default. Using a
  microphone requires an explicit opt-in and a visible hold or an explicitly
  started foreground conversation. macOS asks for the microphone only
  after a click on the offer to do so. On Linux and Windows the OS controls device access.
  No background listening, screen capture or cloud fallback.
- **Depends on.** AUT-037
- **Acceptance.**
  1. Insert a final transcript at the original selection as one undoable
     edit. Cancel without changing text. Reject late or misdirected results.
  2. Answer status questions from speech and text using this window’s
     agents. Keep actions separate from generated text. Confirm a stop manually and
     recheck the exact turn before interrupting it.
  3. Keep only recent completed exchanges in the local model context.
     Display streaming text. Speak only finished replies, honour mute and
     ignore late results after cancellation or a change of chat.
  4. In hands-free mode, finish a turn after a pause. In the original
     focused chat, allow speech to interrupt playback with visible mic
     state and echo cancellation. Pause playback on probable voice onset,
     resume if unconfirmed and keep the beginning of the follow-up.
     If voice processing is unavailable, wait until playback finishes.
     Accept a spoken stop, Escape or a click. Never initiate agent controls.
  5. Verify opt-in capture, interruption, consent for the destination
     and the absence of silent fallbacks on a physical microphone.
- **Verification.** Run `./apps/desktop/check.sh --voice-local` for the
  [event tests](../../../apps/desktop/src/voice.rs), [scripted turns](../../../apps/desktop/src/agent/tests.rs),
  [native edits](../../../apps/desktop/tests/TextViewUndo.m),
  [generated speech](../../../apps/desktop/tests/SpeechTrial.swift),
  [conversation state](../../../apps/desktop/src/voice/conversation.rs) and
  [on-device round trip](../../../apps/desktop/tests/ConversationTrial.swift).
  [Portable trial tests](../../../apps/desktop/src/local/tests.rs) check PCM,
  cancellation and release, source selection, refusal of components
  resolved inside opened projects and context transport on Windows and
  Linux. [Local generation](../../../apps/desktop/src/local/output.rs)
  checks partial text, process exit and invalid or oversized replies.
  [Interruption tests](../../../apps/desktop/src/local/duplex.rs) cover first-word
  retention, false starts, audio drift and replayed text. Run the
  [Linux audio checks](../../../apps/desktop/docs/voice.md#windows-and-linux-local-voice-trial)
  for generated voices with delayed echo and dummy playback. Without a
  paired echo filter the portable adapter waits through playback.
  [Batch recognition](../../../apps/desktop/src/local/batch.rs) bounds speech in
  memory and pipes audio to an explicitly configured local process.
  Hands-free decoding can start after 300 ms of quiet. Continuing speech
  invalidates the partial attempt, including when a single batch contains
  the rest of the phrase and the final pause. Clear speech can end after
  about 720 ms of quiet on the Mac and Whisper paths. The Vosk adapter
  retains the loaded model for about five idle minutes. Tests exercise
  cancellation, model expiry and late input without microphone access.
  Run `./apps/desktop/check.sh --models` for [offline recognition, conversation
  and synthesis](../../../apps/desktop/src/local/model_trial.rs) using installed
  models. The optional echo check also tests first-word preservation
  through transcription. Verify speech quality, timing and hardware
  separately per platform.
  On macOS run `./apps/desktop/check.sh --speech` to measure the response to generated
  speech on silent playback, including batched input and false starts.
  [Setup tests](../../../apps/desktop/src/voice/speech.rs) check launch modes and polling
  cadence. [Speaker tests](../../../apps/desktop/src/voice/conversation.rs) cover link
  labels, fenced code, Unicode and truncation.
  These cover 1–4 where installed assets allow. Check 5 separately with
  an authorised microphone before release. The speech model has recognised
  generated speech on a Mac. It has not been run on Windows or Linux yet.
- **Stage.** 14 · **Status.** In progress · **Docs.** [Dictate into a prompt](../../../apps/desktop/docs/voice.md#dictate-into-a-prompt)
