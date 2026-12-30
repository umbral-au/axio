# Dictation and voice

For the build that includes dictation, see [Build and open](../README.md#build-and-open).

## Dictate into a prompt

Hold a key, speak and let go. Your device turns the speech into text,
without an account or a service. It works offline. Only the
[speech model](#get-the-speech-model) has to be downloaded once.

### Hold a key to dictate

Click in the prompt or the scratchpad, hold the dictation key, speak and
let go. Your words go in at the cursor as one edit, which you can undo.
Axio never sends them for you.

| System | Dictation key | Other choice |
| --- | --- | --- |
| macOS | Right Option | Ctrl+Space |
| Windows | Right Ctrl | Ctrl+Space |
| Linux | Ctrl+Space | None |

Change it under **Settings → Voice → Dictation key** and save your preferences to
keep it for new windows. macOS can use Ctrl+Space itself, often to switch
the input source. Settings says so when it does. The key only works where
you write a draft, so the built-in terminal still receives Ctrl+Space.

The first time, the row under the prompt offers what is still missing.
Then hold the key again.

- **macOS** needs your permission. Choose **Allow microphone…**. macOS
  asks its own question only after you click that. If you said no, the
  same row opens System Settings.
- **Windows and Linux** need the speech model. Choose **Download**. If
  Windows keeps the microphone off for desktop apps, Axio says so and
  opens Windows Settings.

While you hold the key, the row shows when Axio records.

- **You press another key while holding.** Axio treats the key as part of
  a shortcut or a typed character and drops the recording. A short tap
  does nothing. Press Escape to cancel on purpose. ⌘Return and Ctrl+Enter
  are different, because the message [waits for your
  words](chats.md#choose-what-return-does): the recording goes on and
  nothing is sent. Right Ctrl with Enter still sends in the first second,
  as long as Axio isn't recording yet.
- **You move on before the words arrive.** Axio still finishes them after
  you let go. If you switched chats or changed the draft meanwhile, it
  does not guess where they belong. It offers **Copy words** instead,
  also in the command palette. They stay in memory until you copy or
  dismiss them or close Axio.
- **You leave the window while still holding.** The recording stops and
  nothing goes in.
- **On Linux with X11, Ctrl was down before you came to the prompt.** Axio
  could miss the end of such a hold, so it does not record. It asks you to
  let go and press Ctrl+Space again.

### Get the speech model

Axio recognises English with a speech model by NVIDIA. It downloads the
model once, only after you ask for it.

| | |
| --- | --- |
| Download and disk | 475 MB |
| Memory | About 1 GB while you dictate. Axio frees it after five minutes without dictation. |
| Processor | One by Intel or AMD needs AVX2. Axio says so if it can't run the model. |
| Source | One fixed address at `huggingface.co`. Axio checks the size and checksum before it uses the file. |
| Kept in | `desktop/speech` in the Axio data folder |

- **On Windows and Linux** your first hold offers the download. You can
  keep working while it arrives. **Stop** ends it and keeps nothing, so
  the next attempt starts again.
- **On macOS** you can dictate without it. Axio then uses the speech
  recognition of macOS on the Mac, which stops after 29 seconds. It needs
  macOS 26 and installed English speech assets. If they are missing, the
  row offers the model. With the model a recording can last five minutes.
- **Settings → Voice → Speech model…** shows where the model stands, downloads it
  or removes it.

The model is [Parakeet TDT 0.6B v2](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2),
licensed under CC BY 4.0 and converted to the GGUF format. It is not part
of the app or its packages.

### How dictated words are written

Axio fits your words to the text around the cursor. It adds the spaces,
starts a sentence with a capital and goes on in lower case in the middle
of one. It leaves out "um" and "uh" and changes nothing else you said.

| Say | Axio writes |
| --- | --- |
| "comma", "full stop", "question mark", "colon" | The mark. In "remove the trailing comma" it stays a word. |
| "new line", "new paragraph" | A line break or an empty line |
| "Fix the header, scratch that, fix the footer" | "Fix the footer". The part since the last pause goes. |

Change the rest in **Settings**. Save your preferences to keep the first
two for new windows. Your words are kept at once.

- **Dictation style** switches from sentences to commands and code. Axio
  then writes only what you say, with symbols by name. "cargo test dash
  dash all" becomes `cargo test --all` and "main dot rs" becomes
  `main.rs`. Say "word dot" for the word itself.
- **Dictation spelling** is Australian, British or American. Words that
  look like code keep their spelling.
- **Dictation words…** lists names and terms that Axio should write your
  way. Type `Seabreeze` to fix its capital. If it is heard as something
  else, type both, as in `sea breeze = Seabreeze`. Choose a word to change
  or remove it.

The list holds up to 500 words in `desktop/dictionary` under the Axio data
folder. On macOS and Linux it is a private, unencrypted file. On Windows it
is encrypted for your account. Avoid secrets in it.

Axio writes no audio to disk and no words to a log, and sends neither
anywhere. Words in your draft are kept like text you type.

## Local voice in the regular app

Use `./apps/desktop/build.sh --with-voice` to also talk to a local model. The
app opens in agent mode, where you can [hold a key to dictate](#hold-a-key-to-dictate).
On a Mac this build needs macOS 26.

### Talk and listen

Choose **Voice** to see the other local controls. This leaves the
microphone off. **Hold to dictate** edits your draft. **Hold to ask** asks one local
question. **Start conversation** listens for successive questions while
the window is active. Check the recording indicator and press Escape to
cancel. Choose **Agent** to return to the regular composer and review a
draft before sending. Switching modes never sends a message.

This build uses the microphone for a deliberate hold or conversation by
default. Use **Settings → Voice → Voice setup** to check prerequisites. On macOS
you need macOS 26 or later and installed speech assets.
On Windows and Linux use the [local component settings](#windows-and-linux-local-voice-trial).
Dictation does not need them.
For a dry run set `AXIO_VOICE_SOURCE=sample-conversation` before launch.
The separate `--voice-local` trial below defaults to generated input.

### Windows and Linux local voice trial

Build with `./apps/desktop/build.sh --voice-local` and launch the resulting
desktop executable from the same shell. Configure absolute paths to
trusted, locally installed components in the launch environment. Libraries
run inside the app. Executables run with your user permissions. Never use
libraries, programs or models supplied by the project you are inspecting.
Axio resolves each configured path and refuses targets inside any project
opened since launch, even after you close that project. This check cannot
verify the origin or behaviour of components installed elsewhere.

| Setting | Local component |
| --- | --- |
| `AXIO_WHISPER_CLI` | Local whisper-cli executable with WAV input on stdin |
| `AXIO_WHISPER_MODEL` | Local whisper.cpp speech model file |
| `AXIO_VOSK` | Vosk shared library with the C API |
| `AXIO_VOSK_MODEL` | Extracted speech model directory for the spoken language |
| `AXIO_ESPEAK_NG` | eSpeak NG executable for generated samples and spoken replies |
| `AXIO_SDL2` | SDL2 shared library for explicit microphone mode and paired playback |
| `AXIO_SPEEXDSP` | Optional SpeexDSP 1.2 shared library for interrupting a spoken reply |
| `AXIO_LLAMA_COMPLETION` | Optional llama-completion executable with offline single-turn and simple I/O support |
| `AXIO_LOCAL_GGUF` | Optional local chat model file with a conversation template |

Choose one recognition engine for the trial.

- Set both Whisper paths for English transcription after a pause or on
  release. Axio holds up to 30 seconds of mono audio in memory and pipes
  a WAV to the executable. Hands-free decoding can start after 300 ms of
  quiet. Continuing to speak discards the early result. Capture closes
  after about 720 ms of quiet. Transcription can continue for up to 45 seconds
  with the microphone off. Escape cancels it. A smaller model can reduce
  delays on CPU-only machines.
- For streaming recognition with Vosk, leave both Whisper settings unset
  and set the Vosk library and model directory. If either Whisper setting
  is present, Axio requires the complete Whisper setup. Axio can keep the
  Vosk model loaded for about five idle minutes to speed up later turns.

The sample route uses generated speech from eSpeak NG. Typed workspace
status works without speech components. Nothing downloads a model or
falls back to a service. Free-form replies require both conversation
paths. Axio sends the question and recent completed turns to the local
process through standard input. Text appears as the local process writes
it. Use a model that returns a direct answer or marks leading reasoning
with explicit tags. Axio hides supported reasoning blocks and the
completion program's `[end of text]` marker. A missing terminator or an
unfinished block prevents speech and recall of that answer.

Only `AXIO_VOICE_SOURCE=microphone` enables the microphone route. Start
capture by holding a voice control or explicitly starting a foreground
conversation. The OS controls device permissions. Escape ends the turn.

With SpeexDSP configured, Axio can listen during its own spoken reply in
a foreground conversation. When **Speak to interrupt** appears, start
talking and keep going through the pause. A short noise may briefly pause
the reply. If you keep talking, Axio stops playback and keeps the start of
your question. A phrase that repeats the reply may be filtered out.

Without echo control, or if it fails to start, Axio waits for the reply
to finish before listening again. Use **Speak now** to cut the reply
short. If the audio streams lose sync, Axio ends the turn. Start a new
conversation to try again. Headphones can reduce speaker feedback.

For the Linux audio checks, set the eSpeak NG, SDL2 and SpeexDSP paths
above and run `AXIO_TEST_PORTABLE_AUDIO=1 ./apps/desktop/check.sh --voice-local`.
The extra tests use generated voices, delayed echo and the SDL dummy
output driver. They do not open a microphone or require a model. Test
real device timing and recognition separately before relying on them.

To test installed models on any desktop host, set the two Whisper paths,
the eSpeak NG executable and both conversation paths. Run
`./apps/desktop/check.sh --models` from the repository root. This opt-in test
generates speech, checks dictation, status and stop confirmation, asks a
follow-up question and renders answers in memory. Set `AXIO_SPEEXDSP`
to also transcribe a generated interruption over delayed echo. These
tests use no microphone, speaker or live service. Accuracy and timings
depend on the installed models and hardware.

### macOS local voice trial

For on-device recognition, use macOS 26 or later, an SDK that includes
SpeechAnalyzer and an installed English speech model. The separate
**Axio Trial** bundle starts with generated speech. The sample needs an
installed compact US English voice. From the repository root, run

```sh
./apps/desktop/build.sh --voice-local
(
  set -eu
  demo=$(mktemp -d)
  trap 'rm -rf "$demo"' EXIT
  mkdir "$demo/project"
  cp apps/desktop/Nocturne/README.md "$demo/project/"
  echo '{"replies":[[{"text":"Reading. "},{"pause_ms":20000},{"text":"Done."}]]}' > "$demo/script.json"
  AXIO_DIR="$demo" AXIO_DEV_SCRIPT="$demo/script.json" \
    "apps/desktop/target/debug/Axio Trial.app/Contents/MacOS/Axio" "$demo/project"
)
```

- Focus the project prompt with ⌘L. Select a word, hold **Hold to dictate**
  and release over the button. The final words replace the selection.
  Edit the result, undo with ⌘Z or redo with ⇧⌘Z. Nothing is sent.
- Escape, releasing outside the button, changing the selection or
  switching away cancels the insertion. In sample mode, ⇧⌘I and ⇧⌘U
  start dictation and questions. On Windows use Ctrl+Shift+I and
  Ctrl+Shift+U. On Linux use Ctrl+Shift+I and Ctrl+Shift+Y. Repeat the
  shortcut to finish.
- By default the generated **Hold to ask** sample says “What are my agents doing?” The answer shows how
  many turns are running in this window and the current chat’s state.
  Type `workspace status` and choose **Ask text** or ⇧⌘Return for the same
  answer. Status checks and spoken questions leave the draft intact.
- Only a configured offline script enables **Run fixture**. Choose it
  and confirm to run the bundled engine. In another chat in that project,
  ask `show running turn` to return. If there are two running turns
  and neither is selected, choose one in **Activity** first.
  Ask `stop this turn` to open the
  same confirmation as ⌘. The turn must still be the one you asked about.
  Only a manual confirmation stops it. To exercise the spoken stop request
  with generated audio, set `AXIO_VOICE_SOURCE=sample-stop` on launch.

### Have a conversation on this Mac

For live input, [enable the microphone at launch](#use-a-microphone-for-a-local-trial).
For generated input, set `AXIO_VOICE_SOURCE=sample-conversation` or
`AXIO_VOICE_SOURCE=sample-interrupt`. The default single-question sample
keeps the hands-free control hidden.

In **Axio Trial**, choose **Start conversation** (**Talk** in a narrow
pane) to speak hands-free. Wait for **Listening**, speak and pause.
When the Mac detects clear speech and recognizes words, about 720 ms of
silence can end the turn. A longer pause mid-sentence can split a question.
Noisy or faint speech can take longer. Hold to ask for manual timing.
While Axio thinks, the microphone is off. When **Speak to interrupt**
appears, the microphone is on during playback. Start speaking to cut
the reply short. The **Listening** indicator changes to **Keep talking**
as soon as the audio suggests a voice. Playback pauses before the first
recognized word. If no independent words arrive within about 1.5 seconds,
the reply can resume. Keep talking through the pause. The same recognizer
keeps the start of your question.

Axio uses system echo cancellation and checks incoming words against
the reply. A short phrase that repeats the reply may be filtered out.
If voice processing cannot start, Axio keeps the mic closed during
playback for this session. **Speak now** still cuts the reply short.
During a hands-free reply, use the question shortcut in the prompt
to interrupt with the keyboard. Use ⇧⌘U on macOS, Ctrl+Shift+U on
Windows or Ctrl+Shift+Y on Linux. Escape ends the conversation.
Say “stop listening” or “end conversation”, press Escape or click **End conversation**
to finish. Speech can be misheard, so check that the listening indicator
has gone. Leaving the window, changing chats or editing the draft also
ends the session. Listening times out after 30 seconds without playback,
with a 90-second limit including playback.
Hands-free input can ask for local status but cannot control an agent.

To exercise two hands-free turns without a microphone, launch with
`AXIO_VOICE_SOURCE=sample-conversation` and choose **Start conversation**.
The sample finishes automatically after the second reply.
With spoken replies on, `AXIO_VOICE_SOURCE=sample-interrupt` uses a
generated question about snow to interrupt a reply about a lighthouse.

For one question, hold **Hold to ask** and release for an answer, or
type a question and choose **Ask text** (⇧⌘Return).
The reply appears as it arrives and an installed English
voice reads the finished answer. **Mute** silences playback and keeps
future replies quiet until you unmute. **Stop reply**, Escape in the
prompt or a new hold interrupts the current reply. Switching chats or
leaving the app also stops it.

Try “Let's name our imaginary island Topaz.” Then ask “What did we name
the island?” To try the second question with generated speech, launch
with `AXIO_VOICE_SOURCE=sample-chat` and use **Hold to ask**.

Free-form replies need the on-device system language model to be available.
The trial keeps up to 100 local exchanges per chat in memory. It gives
the model your question (up to 4 KiB) and up to six recent completed
exchanges from that chat (6,000 bytes total). **New chat** starts fresh.
The model has no access to files, agent history, the screen or tools.
Its answers can be wrong. The exact agent requests above are handled
separately. Generated replies cannot run actions or approve anything.

### Send a dictated draft to an agent

For a mixed workflow, launch the `--voice-local` build with
`AXIO_VOICE_AGENT=1`. This opt-in lasts for that launch. With an idle
composer, dictate or type a draft and edit it. Choose **Send to agent…**
or press ⌘Return (Ctrl+Enter on Windows and Linux). Check the model and
project first. A chat that remembers your choice [sends straight
away](chats.md#choose-what-the-agent-may-do). The agent
receives the draft and can see its own session history. Axio does not
attach the local voice conversation. Copied or recalled text in the
draft will be included.

**Ask text**, **Hold to ask** and hands-free questions still use local
processing. Speech cannot send the draft or approve a tool. End a
conversation and finish recording or playback before sending.

### Use a microphone for a local trial

Set `AXIO_VOICE_SOURCE=microphone` on the trial launch only if you want
to use a microphone. Axio offers to ask macOS for it when you first hold
a control, and asks only if you accept. A conversation never downloads a
model. A rebuilt app may have to ask again.

Choose **Start conversation** or hold a voice button with the pointer.
For a hold, wait for **Recording**, speak, then release to finish. The
dictation key works the same way. The other shortcuts cannot turn on the
microphone. Escape or leaving the window cancels. At its
[time limit](#get-the-speech-model), dictation stops recording and tries
to insert what it heard as one undoable edit. A question times out after
30 seconds without acting on partial words. Allow up to eight seconds
after recording for on-device transcription on macOS. Audio stays in
memory during recognition. Axio saves no audio, has no cloud fallback
and accepts only final text. Enabling the microphone leaves agent sends
off. There is no background listening or screen capture.

### Check local voice setup

In a local voice build, open **Settings → Voice → Voice setup** to see which
input route this launch uses, how to interrupt a reply and which local
components to check. The setup screen reads configuration and existing
grants without starting capture. It neither installs models nor grants
access. A configured path alone does not prove that the device or model works.

Spoken replies use the visible words of links and skip Markdown markers.
Axio points you to the chat for code blocks, tables and the rest of long
answers. The full reply remains in the conversation. **Settings → Voice → Spoken
replies** toggles playback for this window. Set **Spoken reply length**
to **Short** for about 180 characters of speech instead of the standard
580. Longer answers get a cue to keep reading in chat.

When your input supports interruption and local echo control is available,
turn off **Speak to interrupt replies**
to keep the microphone off during playback. **Speak now** still lets you
cut a reply short. The next conversation uses your choice. Save preferences
in Settings to reuse these choices in new windows.
