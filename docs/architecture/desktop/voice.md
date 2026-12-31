# Dictation and voice

For the builds and their controls, see [the voice guide](../../../apps/desktop/docs/voice.md).

Local voice setup reads existing configuration and grants without opening
an input. The speaker uses [rendered dialogue](../../../apps/desktop/src/voice/conversation.rs)
with a bounded length, skips fenced source and keeps link labels. The
underlying conversation stays intact. Short playback and the preference
to wait for a reply to finish can be saved for new windows. Each hands-free session
captures the latter setting. A device failure can still disable overlap
during that session. While playback overlaps recognition
the foreground poll interval drops from 24 to 8 ms. Reversible pausing
and final transcript acceptance remain separate decisions.

The optional [voice controls](../../../apps/desktop/src/voice.rs) separate dictation
from questions. A final transcript can edit the original draft only
while its selection and destination still match. Otherwise the window
keeps the words in memory for the user to copy and inserts nothing. Once
a dictation is released, other commands leave its transcription alone.
At the time limit, only
dictation can finish as an edit. The Apple adapter stops capture as soon
as the button or key comes up and waits up to 250 ms for the matching release
event if the hardware state changed first.

The [dictation key](../../../apps/desktop/src/voice/dictation_key.rs) belongs to the prompt
and the scratchpad and works in every build. A modifier counts only when
it goes down alone. Any other key ends the hold, also one bound to a
command, without a message when it was brief. macOS and Windows report
which of two modifiers was pressed. Linux does not, so it uses Control and
Space. X11 repeats a held key as releases and presses, so there a release
counts only when no press follows within 30 ms. GPUI on X11 also drops the
release of Space when Control comes up with it, and then the end of Control
ends the hold. GPUI reports that end only if it has said, since the window
got the keyboard, that Control is down. So on X11 a hold begins only once
the prompt heard Control go down, and otherwise Axio asks for the keys
again. If Control was down before, a click, the wheel or Caps Lock looks
the same as pressing it. A hold can then begin and ends as usual. On all of
Linux a hold also ends, without its words, when the prompt loses the
keyboard, such as to a click in the terminal. Axio
asks macOS for the microphone only from the button that a refused hold
shows.

The [dictation crate](../../../apps/desktop/dictation/src/lib.rs) records, recognises
speech and turns what was heard into the text to insert. It knows nothing
about Axio, opens no window and uses no network, so another app can use it.

- **[Recording](../../../apps/desktop/dictation/src/listen.rs)** runs on its own thread
  from the hold until the release, for at most five minutes. Sound and
  words stay in memory. A cancelled recording is never recognised.
- **[The engine](../../../apps/desktop/dictation/src/engine.rs)** loads while the user
  starts to speak and is freed after five idle minutes. It runs on the
  processor alone. Long recordings are
  [split at pauses](../../../apps/desktop/dictation/src/sound.rs). Each part gets a
  second of silence at its end, because from less than about a second of
  sound the model makes up a word.
- **[The text rules](../../../apps/desktop/dictation/src/text.rs)** receive the text on
  both sides of the cursor and decide on capitals, spaces and the last full
  stop from that. They can't tell a name from the first word of a sentence
  by themselves. In the middle of a sentence they keep a capital for the
  user's own words, dates and words that the draft already writes that way,
  and lower the others. Desktop keeps the
  [choices and the user's words](../../../apps/desktop/src/storage/dictionary.rs).
- **[The model](../../../apps/desktop/dictation/src/model.rs)** is a constant with one
  address, a size and a SHA-256 checksum. The crate installs the bytes it
  is handed under a temporary name, syncs them and renames the file only if
  both match.

Desktop itself opens no connection for this. After the user asks for the
model, the [store](../../../apps/desktop/src/voice/speech_model.rs) starts the bundled helper, which
[fetches that one address](../../../apps/cli/src/speech_model.rs) over HTTPS and writes it
to a pipe. A redirect can't leave HTTPS. Stopping the download or closing
the window ends the helper and removes the part that arrived. One window at
a time can work on the folder. An address in the helper that differs from
the crate's fails a test.

[Desktop](../../../apps/desktop/src/voice/dictate.rs) starts a recording only after the row
under the prompt has been drawn, and asks the system whether the key is
still down in case the release went to another window. On macOS the system's
own recogniser takes over until the model is there.

Explicit status requests
read this window's agent state. A request to stop a turn uses the same
confirmation as the shortcut for Stop.

[Local conversation](../../../apps/desktop/src/voice/conversation.rs)
has no tool access. Generated replies cannot authorize an action.
The [Apple speech adapter](../../../apps/desktop/src/LocalSpeech.swift) and
[portable adapter](../../../apps/desktop/src/local/mod.rs) use generated input in
the separate trial unless the launch settings enable the microphone.
The `voice-integrated` build starts in agent mode. Entering local voice
shows the controls. A foreground hold or a conversation gesture is still
required to capture. The regular composer keeps manual send confirmation.
Voice events have no send or approval operation. The ordinary build has
dictation alone, without questions, conversations or spoken replies.
