# Axio Desktop

Ask about your project, review proposed edits and run checks in one window.
This experimental source build includes the Axio CLI from the same checkout.
It leaves installed commands alone. There is also a
[Mac app to download](../../README.md#axio-desktop-on-a-mac). Its version,
`0.1.0-alpha.3`, has no [spoken replies, voice
conversations](#local-voice-in-the-regular-app) or sample project, and it
can't [remove a worktree](#remove-a-worktree) or [set up new
ones](#set-up-new-worktrees). This guide describes the newest source,
which can have more.

| To try | Start here |
| --- | --- |
| Edit files, review changes or ask an agent | [Build the regular app](#build-and-open). Choose whether an agent only reads, asks before each action or works without asking. |
| Speak instead of typing | [Hold a key to dictate](#hold-a-key-to-dictate). Every build from this source can do it, on your device and without an account. |
| Talk to a local model | [Build with voice](#local-voice-in-the-regular-app) or use a separate trial with generated speech on [macOS](#macos-local-voice-trial) or [Windows and Linux](#windows-and-linux-local-voice-trial). |

## Build and open

Use Git, Bash, Python 3, rustup and the toolchains in
[the CLI](../../rust-toolchain.toml) and [desktop](rust-toolchain.toml).
Install the desktop prerequisites for the platform you are building on.
All of them need CMake 3.16 or later and a C++ compiler for the speech
engine.

- **macOS** needs Xcode with the macOS 26 SDK. The app uses AppKit text
  controls and a little Swift for speech. It runs on macOS 14.2 or later.
- **Linux** needs Bash, a C/C++ compiler, pkg-config, the X11, Wayland,
  xkbcommon, XCB, fontconfig and ALSA development packages, and a Vulkan
  driver for the window. [This script](../../.github/ci/linux_packages.sh)
  lists the Ubuntu packages. Both X11 and Wayland backends are enabled.
  The finished app needs `libasound.so.2`.
- **Windows** needs the MSVC C++ build tools and Windows SDK, a Windows
  version with ConPTY, and Git Bash for these scripts. Changes uses
  Git for Windows installed under Program Files. The Windows SDK supplies
  `fxc.exe` for the Direct3D shaders. If discovery fails on Windows, set
  `GPUI_FXC_PATH` to that executable.

For a Windows cross-build from another OS, a passing check or test suite
does not establish that the app can open a window. GPUI permits debug
checks with empty shader objects. For a runnable build set
`GPUI_SHADERS_DIR` to the directory of compiled `.cso` files from a
Windows build of the exact same `gpui_renderer_d3d11` version and shader
source. Without those files the cross-build warns and window creation
fails. Use the build script below on native hosts.

On Linux and Windows the GPUI editor and conversation view are written in
Rust. Neither platform needs the Apple SDK. These builds are experimental.
Run native tests on the intended host before relying on them for daily work.

On these platforms, ↑ and ↓ move by wrapped row and remember the horizontal
position across short lines. Hold Shift to select. Page Up and Page Down
move by the visible height with one row of overlap. Ctrl+Z undoes a run of
typing, Backspace or Delete. A one-second pause, moving the caret or leaving
the field ends the run. Paste, dictation and prompt recall each have their
own undo step. Undoing a replacement restores the original selection.

From the repository root, prepare the dependencies while online. Repeat
this on a fresh machine or after a lockfile change. The script also
resolves the separate lockfile GPUI reads when building its Apple shaders.

```sh
./apps/desktop/fetch.sh
```

Build offline. On macOS open the locally signed development bundle.

```sh
./apps/desktop/build.sh
open apps/desktop/target/debug/Axio.app
```

On Linux and Windows, run the same build script in Bash. Launch
`apps/desktop/target/debug/axio-desktop` on Linux or
`apps/desktop/target/debug/axio-desktop.exe` on Windows. Keep the matching
`axio` or `axio.exe` helper beside the executable. No installed engine is
selected from PATH.

These paths assume the default Cargo target directory. If you override
`CARGO_TARGET_DIR`, use a dedicated directory for this checkout. The build
prints the app path. The ad hoc signature is for local use only.

## Try it without a provider

The shortcut examples use Mac labels. On Linux and Windows use Ctrl for
⌘, Shift for ⇧, Alt for ⌥ and Enter for Return. Ctrl+Y also redoes an edit.
Use Ctrl+Backspace or Ctrl+Delete to delete by word. In the terminal use
Ctrl+Shift+C, Ctrl+Shift+V and Ctrl+Shift+F for copy, paste and find.
Ctrl+C interrupts the foreground command.

1. Choose **Try Nocturne**. The build puts an editable copy of the sample
   beside the app. Rebuilding preserves it. Cleaning the target directory
   deletes that copy, so keep work you care about elsewhere.
2. In `guide.json`, change `UTC` to `Australia/Perth`. Open **Files**,
   select the sample README and return to the guide. The edit stays open.
3. Open **Changes** and choose **Review** under **Unsaved edits**.
   Press **⇧⌘D** to return to the editor. Save with **⌘S**.
4. Press **⌘J** and run `cat guide.json` (`type guide.json` on Windows)
   to see the saved value. Switch projects and return. The terminal keeps
   its working directory.

## Review the interface offline

A development script stands in for the provider, so you can review
replies, tool steps and failures without signing in. Start the app
binary from a terminal so it inherits two variables, and pass a project
folder to open.

```sh
review=$(mktemp -d)
cat > "$review/script.json" <<'EOF'
{"replies": [
  [{"text": "Reading. "},
   {"tool_call": {"id": "r1", "name": "read_file", "arguments": {"path": "README.md"}}}],
  [{"pause_ms": 1500}, {"text": "The README describes the project."}]
]}
EOF
case "$(uname -s)" in
  Darwin) app=apps/desktop/target/debug/Axio.app/Contents/MacOS/Axio ;;
  Linux) app=apps/desktop/target/debug/axio-desktop ;;
  MINGW*|MSYS*) app=apps/desktop/target/debug/axio-desktop.exe ;;
esac
AXIO_DIR="$review" AXIO_DEV_SCRIPT="$review/script.json" "$app" path/to/project
```

- `AXIO_DEV_SCRIPT` names a JSON file of at most 1 MiB with a `replies`
  array. Each reply answers one request to the model, in order. A turn
  that calls tools makes another request after them, so the next reply
  answers the tool results. Every turn runs a new engine and starts
  again from the first reply. A request with no reply left fails as a
  provider error.
- Each reply is an array of steps. A step is an object with exactly one
  key: `text` or `reasoning` with a string, `tool_call` with an `id`, a
  `name` and `arguments` as an object or a JSON string, `pause_ms` with
  a number of milliseconds, or `fail` with `true` to end the reply with a
  provider error. Any other step makes the turn fail to start.
- `AXIO_DIR` must be an absolute path. The bundled engine keeps its
  settings, credentials and sessions there, so the review leaves yours
  alone and **Load saved chats** lists only sessions from that folder.

The composer shows **Offline fixture** in place of the model, and each
first send in a folder asks **Run the offline fixture?**. **Read only** blocks shell
commands and file changes. **Review actions** can apply real edits and
run real commands after confirmation. Use a disposable folder for that
test. The terminal does not inherit either variable, so an `axio doctor`
that you type there checks your usual setup. **Check setup in the
terminal** names the review's folder in the command.

## Local development packages

Run `./apps/desktop/package.sh` after fetching dependencies. Add `--with-voice`
to include local voice controls. The script builds for this machine, packs
the app, matching CLI and Nocturne sample, then unpacks the archive and
checks its contents and helper. Add `--check-launch` in a graphical
session to start the unpacked app with disposable settings.
On macOS this uses the short PATH that Finder provides and fails if the app
does not ask the shell for the rest.

The launch check waits until the app has drawn its first window, for up to
60 seconds, then watches one more second for a crash and stops the app. For
this it starts the app with `--report-first-window` alone. The app then
prints `Axio drew its first window.` to its standard output, once and
nothing else. It behaves as usual in every other way. The check fails if
the app ends, prints anything else there or stays silent.

The line comes with the second frame, after GPUI has opened the window,
laid out its content and passed the first frame to Metal on macOS, Vulkan or
OpenGL on Linux or Direct3D on Windows. It does not prove that the picture is
right or that a person can see it: GPUI at most logs a frame that the
graphics driver refuses, and the check does not see that. macOS and X11 get
no frames for a window that is fully covered, so the check fails there, as
it does on a locked Mac.

Find the archive in `apps/desktop/target/packages` or the selected Cargo target
folder's `packages` directory. Extract the entire folder. Open **Axio.app**
on macOS, **Axio.cmd** on Windows or **Axio** on Linux. On Linux keep
the executable bits and use a system with compatible libraries. To remove
the app, delete the extracted folder. Settings and projects stay separate.
These are development builds. The Mac signature is local, Windows binaries
are unsigned and the script publishes nothing. `Speech licences.txt`
holds the notices of the components that dictation uses.

`./apps/desktop/build.sh --release` builds **Axio Alpha.app** for the
[release workflows](../../docs/alpha.md) around the `axio` that `AXIO_ENGINE`
names, with the [licences](../../docs/alpha.md#licences) of the software
inside. Its signature is local too, so it is not a release.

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

Change it under **Settings → Dictation key** and save your preferences to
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
  does nothing. Press Escape to cancel on purpose.
- **You move on before the words arrive.** Axio still finishes them after
  you let go. If you switched chats or changed the draft meanwhile, it
  does not guess where they belong. It offers **Copy words** instead,
  also in the command palette. They stay in memory until you copy or
  dismiss them or close Axio.
- **You leave the window while still holding.** The recording stops and
  nothing goes in.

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
- **Settings → Speech model…** shows where the model stands, downloads it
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
default. Use **Settings → Voice setup** to check prerequisites. On macOS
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
away](#choose-what-the-agent-may-do). The agent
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

In a local voice build, open **Settings → Voice setup** to see which
input route this launch uses, how to interrupt a reply and which local
components to check. The setup screen reads configuration and existing
grants without starting capture. It neither installs models nor grants
access. A configured path alone does not prove that the device or model works.

Spoken replies use the visible words of links and skip Markdown markers.
Axio points you to the chat for code blocks, tables and the rest of long
answers. The full reply remains in the conversation. **Settings → Spoken
replies** toggles playback for this window. Set **Spoken reply length**
to **Short** for about 180 characters of speech instead of the standard
580. Longer answers get a cue to keep reading in chat.

When your input supports interruption and local echo control is available,
turn off **Speak to interrupt replies**
to keep the microphone off during playback. **Speak now** still lets you
cut a reply short. The next conversation uses your choice. Save preferences
in Settings to reuse these choices in new windows.

## Navigate from the keyboard

Press ⇧⌘P to search common workspace commands. Use ↑ and ↓ to select
a result, Return to open it or Escape to go back. Tab and ⇧Tab also
step through the results. Page Up and Page Down move by a page and
stop at either end of the list. Shortcut hints appear next to the commands.

Open **Settings** with Command-comma or Ctrl-comma to change recovery, adjust
text size, resize the sidebar and terminal or reset the layout. The same
menu offers the chat model when it can be changed and spoken replies in
voice builds. Choose **Save window and editor preferences** (also labelled
with voice when included) to keep pane sizes, sidebar visibility, text
size, wrapping and terminal startup files for new windows. Voice builds
also save mute, reply length and whether to wait through playback. **Clear
saved preferences** returns new windows to defaults and forgets the last
model you chose. Neither action changes
microphone access, starts a conversation or saves chat text.

Open **Keyboard shortcuts** from Settings, the command palette or the
macOS Help menu. Search by action, key or where the shortcut works.
For example, try “terminal find” or “save all”. This guide shows bindings
for the current build. Return never runs a command here. Escape restores
focus. Changing wrapping or a voice toggle in Settings keeps the list
open and preserves the search text.

Use ⌘+ or ⌘− to change text size from 85% to 150%. ⌘= also zooms
in. ⌘0 returns to 100%. On Windows and Linux use Ctrl in place of ⌘.
The editor, conversation, review, controls and terminal resize together.
Zooming keeps the current selection, undo history and search text.
It also changes the number of rows and columns the shell can use.

The project list and Files each take one Tab stop. Use ↑ and ↓ to
browse, Home or End to reach the first or last control and Return to
open the focused item. Moving focus leaves the open file and chat alone.

## Open where you left off

Choose **Open where I left off…** on the start screen or in Settings.
After you confirm, each launch opens the projects you had open, in the
same order and with the same one on screen. Each returns to its open
saved chat, tabs, layout and unsent drafts. The other chats you had open
are listed in the sidebar as you left them. A mark and a word show how the
last turn ended here until you have read it. Click one to open it. There is
nothing to set up per project. It is off until you choose it.

If you close Axio while this is off and would lose drafts or edits in a
project, the question also offers **Keep and quit**. That turns this on,
copies your work and closes. Axio asks again about anything it cannot copy.

Opening never sends a prompt, starts an agent or terminal, runs Git
writes or saves your edits. A draft in the chat on screen returns to that
chat. Drafts in other chats open in separate unsent chats. File edits
follow the [recovery rules](#opt-in-to-project-recovery).
[Queued follow-ups](#queue-follow-ups) keep their own choice.

This one choice turns on **Drafts + layout** recovery, with its limits
and expiry, for every project you open. Each worktree counts as one. If
the next window would leave a new worktree out, Axio says so before it
creates it. Axio also keeps a list of up to
32 open projects in `desktop/recent/open` under the Axio data folder. The
list holds folder paths, which project was on screen and when you last used
each one. For up to 64 open chats per project it holds a hash of the
session ID, how the last turn ended, whether you had read it and when the
chat was last open. The draft in an open saved chat records the same hash. Axio checks the list
every two seconds and saves it when it changes, and again when you quit.
A crash can lose the latest changes.
A project leaves the list when you close it, or after seven days without
opening. So does a chat that you have not opened for seven days. The list has the same
[storage protections](#opt-in-to-project-recovery) as recovery copies,
which are **unencrypted text** on macOS and Linux.

Quitting no longer asks about drafts and edits that have a copy. A copy
lasts seven days from your last change to that draft, or from when you
queued a follow-up, so quitting still asks once one is three days old. It
also asks about the scratchpad, skipped drafts, follow-ups without a copy,
open terminals and [agents at work](#keep-agents-working-after-you-quit).

- **A folder is missing, moved or slow.** The other projects open
  without it. After ten seconds at most, Axio names the folder it
  skipped. It tries again at the next launch, or when you choose
  **Open again** on the start screen.
- **You write before the saved chat has loaded.** Axio keeps the draft
  and won't send or queue it yet. It moves into the chat once that loads.
- **You start Axio with a folder.** That folder is on screen and your
  other projects open beside it.
- **Another copy of Axio is open.** The first window keeps your place.
  The second opens to the start screen and keeps no list.
- **Axio stopped while opening your projects.** The next launch waits on
  the start screen until you choose **Open again**.

To keep less for one project, use [Draft Recovery](#opt-in-to-project-recovery)
there. That choice lasts until you close the project. To stop, choose
the setting again. Either choice deletes the list and stops new copies.
**Turn off, keep copies** leaves the copies made so far, which you can
recover or delete with Draft Recovery in each project. Copying goes on
only where you chose Draft Recovery yourself since the project opened.
**Turn off and delete copies** deletes the drafts and layouts kept for
every project, open or closed, including any you turned on yourself. Open
work stays in the window either way.

## Resume a project

Use this to keep a shortcut to one project without
[opening everything where you left off](#open-where-you-left-off).

Open a folder and choose **Settings → Remember this project…**. Confirm
the folder and, if present, the current saved chat. On the start screen,
choose **Resume** or **All recent…**. The command palette also offers
**Resume recent project…**. Selecting a shortcut opens the project and
restores existing draft and layout copies within their original scope.
Choose **Recover follow-ups…** separately for [queued messages](#queue-follow-ups).
Use [Drafts + layout](#opt-in-to-project-recovery) to return to your tabs,
cursor positions and pane sizes. No terminal or agent starts. A saved
chat can load while you edit a file. A new or recovered draft takes priority.
Recovered prompts open in separate chats. To continue an earlier conversation,
open that saved chat and [move the draft there](#move-a-draft-to-another-chat)
before sending.

**Resume all remembered projects** in the recent projects list opens valid shortcuts
together, most recent last. Each project can return to its remembered
chat while you work in another project. To leave a project without removing its
shortcuts, chat names and pins or recovery copies, finish its tasks,
exit its terminal and choose **Close project…**. Save work that recovery
does not cover first.

Remembering a folder is optional. The eight newest shortcuts contain
absolute paths, timestamps and, where applicable, a hash of the session
ID. They live in `desktop/recent` under the Axio data folder, with the
same [storage protections](#opt-in-to-project-recovery) as recovery copies.
The list opens without checking those folders. **Update recent project…**
refreshes the shortcut for seven days and replaces the chat reference
with your current choice. Axio prunes expired entries when it next reads
the list. **Forget** in Settings removes the shortcut alone.

## Browse files

Press ⌘1 or Ctrl+1 to toggle **Files**. Click a folder or press Return
to expand or collapse it in place. Several folders can stay open.
Press → to expand a folder, then → again to focus its first child.
Press ← to collapse an open folder or move to the parent. Home and
End reach the first and last visible rows across all open folders.

Use **New folder…** to create one folder under an existing folder.
Focus a file and press F2 or choose **Rename or move file…**. Enter the
destination relative to the project. Review both paths before moving.
Open tabs and unsaved edits follow the file. Imports and links stay as
written. **Delete file…** permanently removes a file after confirmation,
bypassing the Trash. Save or discard edits first. These operations reject
linked files and occupied destinations. Moving and deleting folders are
unavailable.

Return to **Files** from the editor to reveal the active file, including
one opened with Quick Open. If the tree cannot show an active file or
an unsaved edit, it stays available above the folders by its full
project path. Collapsing a folder leaves tabs and edits alone.

Files refreshes in the background when you reopen it or return to the
window. While Files is open it also checks after a turn finishes or
you submit a terminal command. A long command or background job can
change files after the check. Use **Refresh files** to check again.
A refresh updates the listing without reloading your edits.

Use **Files → New file** or ⌥⌘N (Ctrl+Alt+N) to create an empty file.
Enter a project-relative path such as `src/notes.md`. The shortcut
starts in the focused folder or alongside the focused file. In the
editor, it starts beside the active file. You can edit the entire path.
Press Return to create and open the file, or Escape to cancel. The
parent folder must exist. Axio refuses hidden paths, linked folders,
existing destinations and names that are invalid on Windows.
Creating a file leaves the Git index unchanged.

Press ⌘P in a project to open a file by name or part of its path.
Try initials such as `vc` for `voice_controller.rs` or `VoiceController.swift`.
Exact paths and filenames come first, then close matches in the filename.
Use a folder name to narrow the results. Type words in order, such as
`voice controller`, to match both `VoiceController.swift` and
`voice_controller.rs`. A name with a literal space still takes priority.
If you press Return while Quick Open is scanning, it waits for the
ranked list. Choose an open tab with the arrow keys to open it right
away. Editing the query, moving the selection or closing the list
cancels a pending Return.
Press Return without typing to switch back to the previous open tab.
Repeat to switch between two files. Quick Open remembers up to 32
recently visited tabs per project in this window. Visiting a file leaves
the tab order unchanged.

Type `src/clock.rs:42` to place the caret on line 42, or
`src/clock.rs:42:8` to jump to column 8 on that line. Quick Open also
accepts backslashes in project paths. Use `:42` or `:42:8` for the
current file. Adding a line or column keeps the file you chose with
the arrow keys. You can paste a trailing colon from a diagnostic.
Links in a reply can include a line and column or a line
fragment such as `src/clock.rs#L42`. Lines and columns start at one.
Each composed character counts as one column. An invalid position leaves
the caret at its previous location in the file.

In the editor, click the line and column in the status bar or press ⇧⌘O
(Ctrl+Shift+O on Windows and Linux). The current position is selected.
Type `42` or `42:8` and press Return to jump within the open buffer,
including unsaved edits. Correct an invalid position in the same box
or press Escape to leave the caret where it was. At narrow widths
the status bar shows the position as `42:8` and file actions keep
their labels without the icons.

Use the **Back** and **Forward** arrows above the editor to retrace
jumps across files and return to a selection. Press ⌘[ or ⌘] on macOS,
or Alt+← or Alt+→ on Windows and Linux. Each project keeps up to 64
locations in this window. A new jump after going back clears the
forward history. Closing a tab removes its locations. After edits, Axio
can still return to an unchanged line or selection if all text on one
side is intact. To follow a shifted destination, its first line must
be unique in the new text. Axio skips missing, rewritten or ambiguous destinations
without switching files. Search results still require the exact text
that was searched.

The gutter numbers logical lines and highlights the current one.
Return keeps the line ending and leading whitespace. Tab advances to
the next indent or shifts the selected lines together. Shift-Tab moves
them back. Axio infers tabs or spaces from the beginning of the file.
Undo reverses the whole indentation change in one step.

Open files have tabs in the order you opened them. A dot marks edits.
If two files share a name, the tabs include enough of the folder path
to tell them apart. Switching tabs preserves the selection in an
unchanged file while its undo history is in memory.
On Windows and Linux, switching back also restores the scroll position
in both directions. If you change the text size in another tab, Axio
keeps the top line in view. If you changed line wrapping, Axio brings
the caret into view. Double-click a name in a chain like `items.first` to select
just that name. Ctrl+Backspace and Ctrl+Delete stop at punctuation and
line breaks, so clearing indentation leaves the previous line intact.
Press ⇧⌘[ or ⇧⌘] to switch tabs. **Close file** (⌥⌘W) asks whether to
save an edited file, discard your edits or keep it open. If the file
changed on disk, keep it open to review or save a copy. Discard keeps
the disk version. If the file changes while you decide, Axio keeps the
tab open. ⇧⌘T reopens a closed file from disk in its previous tab position
and restores its cursor or selection if the text is unchanged. Missing
or unreadable files stay available to retry while the shortcut tries older
tabs. Each project remembers up to 32 closed paths in this window.
Hide the pane with ⌘W to keep all its tabs and edits.
**Close Other Saved Tabs** leaves the current file, unsaved edits and
conflicting or unavailable files open.

Choose **Settings → Wrap editor lines** to switch between soft wrapping
and horizontal scrolling in this window. The editor colours common
keywords, strings, comments and numbers in Rust, Python, JavaScript,
TypeScript, JSX, TSX and JSON. This is a lexical aid. Files over 256 KiB
or with more than 16,384 coloured tokens use plain text.

### Go to a symbol

In the editor, press **⌘R** on macOS or **Ctrl+R** on Windows and Linux,
or choose **Go to Symbol…** from Commands. Axio lists declarations in
file order, including unsaved edits. It searches only the open buffer.
The terminal keeps its own Ctrl+R binding.

Type a name or its letters in order. For example, `fw` finds
`ferry_wait`. Each result shows its kind and line. To distinguish
repeated names, try `fw:119` or `:119`. Use the arrow keys and Return
or click a row to select the name. **Back** returns to your previous
selection. Escape cancels. If the file changes under the list, reopen
it to use the new positions.

Axio recognizes common declarations in Rust, Python, JavaScript,
TypeScript, JSX and TSX, plus Markdown headings. It uses text patterns
and can miss declarations such as JavaScript class methods. An unclosed
string or comment can hide later entries. The picker shows up to 80
matches at a time. Filtering searches the first 2,048 symbols in up to
1 MiB of text. **Partial list** indicates a limit or a skipped label.

### Edit whole lines

Put the cursor on a line or select part of a block. Use the shortcuts
below in the file editor, or look up the same actions in **Commands**.
Each change stays in the editor until you save. Undo and Redo restore
the selection with the text.

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| Move lines up or down | ⌃⌘↑ or ⌃⌘↓ | Alt+↑ or Alt+↓ |
| Duplicate lines | ⌘D | Ctrl+D |
| Toggle line comment | ⌘/ | Ctrl+/ |

A selection ending at the start of the next line leaves that line out.
After duplicating, the cursor or selection follows the new copy.
Moving stops at the last line of content, even when the file ends in
a newline. Axio refuses a move that would combine two line breaks.

**Toggle line comment** adds a marker after the shared indentation.
It skips blank lines in a block of code. When all the lines already
have markers it removes one layer. Documentation markers such as
`///` and interpreter directives such as `#!` keep their prefixes.
The file extension determines the marker, such as `//` for Rust,
`#` for Python and `--` for SQL. Check the result inside strings
or mixed-language files. The command is unavailable for JSON and
unknown file types.

### Save all files and resolve conflicts

Press ⌥⌘S or Ctrl+Alt+S, or choose **Save all** in Changes. Axio checks
every edited file in this project before writing. A known conflict stops
the batch. Each replacement is separate. A later error reports how many
files were saved and leaves the remaining edits open. Prompts are excluded.

If a file disappears, choose **Resolve…**. **Recreate file** writes the
buffer only when the name is still free under an existing safe folder.
The new file uses the usual permissions for new files. On macOS and
Linux, it starts owner-only and does not retain an old executable bit.
Discard closes the tab and loses those edits. Keep the tab to save a
copy elsewhere or to investigate a moved file before deciding.
If another file becomes unavailable while you confirm closing or
removing a project or closing the workspace, Axio keeps it open.
Save a copy before trying again.

When a file changes on disk, **Review** compares the draft with the disk
version. Return to **Edit** and use **Combine separate edits** to put both
changes in the editor as one undoable edit. Review the result before
saving. Undo restores your draft and checks it against the disk again.
If the other edit is still on disk, Save and Save All keep it there.
Redo restores the combined edit and checks for any newer changes.
You can combine several changes on each side. For example, you can edit
two functions while a formatter updates a third between them. Axio
needs the original text, versions up to 256 KiB and at least one
unchanged line separating the changes. It uses unique lines to split
changes and can refuse a combination around repeated or moved text.
For overlapping changes or an unavailable original, save a copy before
reloading.

Your selection follows unchanged text. If a disk edit crosses it, Axio
clears the selection and places the cursor at the edit. Undo restores
your previous selection as well as your text. If another editor saves
exactly your current draft, Axio recognizes the match on its next disk
check and leaves that file in place.

Quick Open scans names in the background, skipping hidden paths, links
and folders named `build`, `dist`, `node_modules` or `target`. It inspects
up to 20,000 entries and displays up to 80 matches. If you move the
selection before the scan finishes, the same file stays selected.
**Partial list** means the scan hit its limit or could not read part of
the tree. Browse
**Files** to reach a folder Quick Open skipped. The usual file checks
apply when you open a result.

## Find in project

Press ⇧⌘F to search for a phrase in the current project. Axio looks
in unsaved edits first. Use **Aa** and **Word** to [narrow the matches](#narrow-a-search).
Use ↑ and ↓ to choose a line and Return to open it. The first matching
occurrence on that line is selected. You can press Return before the
search finishes. Changing either filter cancels a pending choice and
starts a new scan. Escape closes the search.

- Use F4 and Shift+F4 or the arrows beside **Project results** to visit
  the next or previous matching line across files. The list wraps.
  Use ⌘G and ⇧⌘G for individual matches within the current file.
- Click **Project results** or press ⇧⌘F again to repeat the search.
  Axio highlights the last line you opened if it still matches. If
  you fixed that match, it looks for the next one in the same file,
  then the next file in the previous results. Type to replace the
  selected query, or clear it and press Escape to forget
  the results. Each project keeps its own last opened search in memory
  until you clear it, remove the project or close the window. Opening
  a result, including with F4, applies that search's filters to file Find.
- If a result's file has changed or disappeared, Axio keeps the current
  editor open and refreshes the list. Choose a new result to continue.

Results show up to 80 matching lines. The scan uses Quick Open’s
exclusions, skips likely credential filenames, hard links and binary
files, and reads up to 32 MiB of UTF-8 text, at most 1 MiB per file.
It can include untracked and Git-ignored files. Results stay in the
window. **Partial list** means the scan stopped early or skipped a
path it couldn't read. A + after the count marks a partial list.

### Replace across files

1. Run **Find in project**. Set **Aa** or **Word** if needed. Choose
   **Replace…** or press ⌥⌘F (Ctrl+Alt+F on Windows and Linux). The
   shortcut waits for results. Changing the query or filters cancels
   the pending request.
2. Type the replacement. Leaving it empty deletes matches. Compare the
   minus and plus lines. Click a row or use ↑, ↓ and Return to exclude
   or include its entire file. **Find** takes you back to the query.
3. Choose **Review** or press ⌘Return (Ctrl+Enter). Check the number of
   edits and files. Press Return to apply. Escape takes you back to the
   preview with your text and file choices intact. Press Escape again
   to cancel. Changing the text requires a fresh review.

Only the listed lines in included files change. A line can contain
several matches. The preview shortens long lines. When a list is
partial, further matches in the same file can remain unchanged. The
preview skips read-only files, unresolved conflicts and files beyond
its 4 MiB input budget. It selects the first 32 eligible files. Review
up to 4,096 matches and change up to 32 files at once, with at most
1 MiB per file and 4 MiB in total. Use a single line of replacement
text up to 1 KiB.

Axio opens affected files as **unsaved edits**. Inspect them in
**Changes** before saving. Use Undo in an individual editor or **Undo
project replacement** in Commands for the latest batch in this project.
Batch undo requires the files and drafts to remain as they were just
after replacement. Saving, closing, renaming or reloading an affected
file clears batch undo. Closing the project or window clears it too.
An external edit, a conflict or an unavailable file can prevent the
whole batch from applying. Refresh the search and review the new results.

## Find in a file, review or conversation

Focus the file or its review, or focus a conversation or its prompt.
Press ⌘F and type text. Find ignores case by default and matches
equivalent composed and decomposed Unicode. Return
or ⌘G moves to the next match. ⇧Return or ⇧⌘G goes back. Both wrap.
Escape returns focus. A growing reply updates the count without scrolling
to newly arriving matches. Press ⇧⌘L to jump to the latest reply.

To find the text you just selected in a file or review, press ⌘E
(Ctrl+E on Windows and Linux). Find starts on that occurrence. Press
Return to move to the next one. Use up to 4 KiB on a single line.
An empty, multiline or oversized selection leaves the previous query
alone.

In a long restored conversation, **This page** searches messages on
screen as you type. Press Return or ⇧Return to search **All pages** of
this chat. Find moves to the next or previous match, wraps around and
counts new replies once. It searches the words shown in questions,
replies and code, excluding navigation labels and hidden link addresses.
No match leaves the current page and selection in place.

While a turn is running, wait for it to finish before searching other
pages. Limit the phrase to one line of up to 4 KiB. A phrase must fit
inside one displayed message block or fragment. Changing the phrase or
closing Find cancels the pending search and clears its match counts.
The search runs locally and never sends a prompt.

Use ⌥⌘F in the file editor to open **Find and Replace** at the
current match. Replace changes that match and advances. With no match
selected it selects the first match. Saving the file keeps both fields
open. Returning to Find or using the selection as the query keeps
the replacement field open. When you switch files and reopen Replace,
Axio remembers the last replacement in memory for the same query in
that project. **Replace all** returns focus to the file so you can undo
the entire change immediately with ⌘Z or Ctrl+Z. An empty
replacement deletes matches. Review, terminal output and conversations
are read-only. Changes stay in the editor until you save.

### Narrow a search

In file Find, review or project search, use either filter or combine
them. Active filters are underlined.

- **Match case** (**Aa**, ⇧⌘C or Ctrl+Shift+C) separates `port` from `PORT`.
- **Whole word** (**Word**, ⇧⌘B or Ctrl+Shift+B) finds `port` in
  `server.port()` and skips `report`, `port_name` and `port2`. Adjacent
  letters, numbers and underscores belong to one word. Punctuation
  can still match in expressions such as `i++`.

File Find and review keep the filters in this window. Replace and
Replace all use the same matches. Each project's last opened search
keeps its own filters. Conversation and terminal search ignore both
settings.

## Keep a draft across restarts

Choose **File → Save Draft Copy…** to save your prompt or scratchpad
without clearing it, even while a file is open. For file edits use
**Save Copy…**. Pick a new, nonhidden `.md` or `.txt` file outside the
project if you want to keep it out of source control. These are plain
text files created with owner-only permissions. You control their
location and deletion. Automatic copies are off by default. To have every
project come back by itself, choose
[Open where I left off](#open-where-you-left-off).

Choose **File → Recover Draft…** in an empty prompt or **Recover File
Edits…** in an unmodified editor. Pick a regular UTF-8 text copy up to
1 MiB. Axio rejects symbolic links, empty files, and binary data. If
the destination changed while the picker was open, try again. Recovery
is an undoable edit. It never sends a prompt or writes to the open file.

### Opt in to project recovery

**File → Draft Recovery…** asks before keeping copies for the current
project in this window. Choose **Drafts only** for unsent prompts and
unsaved edits. **Drafts + layout** also records up to 16 visible file
tabs, their order, the active file, cursor positions, sidebar visibility,
pane sizes and text size. It keeps the active tab and the most recently opened
eligible tabs. Clean file contents stay out of the recovery copy.
When enabled, Axio checks for edits about every
two seconds and again on window close or application quit. Older background saves
cannot replace a newer recovery copy. A crash can lose the
latest changes. The sidebar reports failures and skipped drafts.
Axio shows reasons for up to three skipped items and counts the rest.
Sensitive-looking paths are counted without displaying their names.
An empty drafts-only snapshot can keep the recovery choice for seven
days even after a clean close. It contains no draft text or tab list.
Scratchpad, replies, undo history and terminal output stay out of these
copies. A submitted prompt can remain in the last snapshot until the
engine acknowledges it and the next check finishes. If a turn fails to
start, its unsent question and a newer draft can both be recovered as
separate drafts within the same storage limits.

Copies include relative file paths and live under `desktop/drafts` in the
[Axio data folder](../../crates/axio-io/src/places.rs). On macOS and Linux,
Axio stores **unencrypted text** in owner-only folders and files. On Windows,
Axio uses DPAPI for the current user and refuses a plaintext fallback. Other programs running as
you and system backups may read them. Axio skips likely credentials
and sensitive filenames, but detection is imperfect. Ordinary source
code can also be skipped. For example, a long identifier or a field
named `token` can look like a credential. Axio recognises some of these
patterns in Rust code. Keep recovery off for sensitive work.
Each project can keep up to 128 drafts and 4 MiB
of text, with 64 KiB per prompt and 1 MiB per file.

Reopen the same folder and choose **Recover workspace…**. Restore
drafts alone, include the layout or delete the copies. Restoring a
layout reads clean tabs from disk again, skips unavailable files and
adjusts cursors to fit. It never restarts a shell or agent. Choosing
drafts alone discards any stored layout. Recovered prompts start in separate unsent chats. Recovered
file edits open in memory. If the recovered text already matches a file
you saved just before a crash, it opens clean. If the file changed on
disk, save a copy or reload it. If an open file has disappeared, save a
copy of the open tab first. Axio protects that text from replacement
during recovery and asks before you discard it, even without edits.
Copies expire seven days after the last change to that
draft. The layout expires separately after seven days without a
layout change. Axio removes expired copies while recovery is active or on the
next open of that project. They can remain on disk until then.

Select **Recovery on** to change whether the layout is included.
**Turn off and delete** removes the recovery copies and leaves your
edits open.
**File → Remove Project…** also discards the project’s open chats, edits,
follow-up copies, recent shortcut and the names and pins of its chats after confirmation. Finish active
work and exit its shell first.
Project files, manually saved copies and saved sessions stay on disk.

## Switch worktrees

Open the top folder of a Git working tree, then press ⇧⌘X on macOS or
Ctrl+Shift+X on Windows and Linux. You can also choose **Switch worktree**
in Commands or the branch button in Changes. Search by branch, folder
or the first four or more characters of a commit ID. An exact branch
name comes first. The list includes up to 128 usable entries and shows
up to 80 matches at a time.

**Current** stays here. **In window** switches to an open project with
its own tabs, drafts and terminals. **Open project…** shows the folder
for confirmation. Check the path before accepting. Return alone cancels.
Axio checks that the entry still belongs to the same repository and
still points to the selected commit before opening it. Refresh the list
if it changed.

This uses Git with support for `worktree list --porcelain -z`. It skips
unusable entries and refuses network share paths. A worktree whose folder
is missing is listed as **Folder is gone**, and choosing it only offers
to [remove Git's record](#remove-the-record-of-a-missing-worktree).
Switching doesn't create, remove or check out branches, run project setup
or start an agent.

### Remove the record of a missing worktree

Git keeps a record of each worktree in the repository, also after its
folder is gone. In **Switch worktree** or **Remove worktree…**, choose the
one that says **Folder is gone**. Axio reads the record, changes nothing
yet and then asks.

- **No work is only there.** One question removes the record.
- **Some work isn't saved.** The record can hold commits that no branch,
  tag or remote branch has, staged changes, an unfinished merge or rebase
  and Git settings of this worktree alone. Axio lists them with counts and
  the first names. **Show all names** lists up to 1,000 of a kind in full.
  If there are more, the button is called **Show more names**. Removing
  the record takes a second question and deletes that work for good.
- **Axio can't tell**, for example on a network share. It says why, and
  shows the command for a terminal.

Return alone always keeps the record. The branch and stashes stay. Keep
the record if you moved the folder, or if it is on a disk that isn't
connected. Axio never removes the record of a worktree that is locked,
that Git is changing or that holds the history of a submodule.

After your answer Axio reads everything once more and keeps the record if
anything changed or something is at the old place again. Otherwise it
sets the record aside, compares every byte with what it has just read and
only then deletes it. If Axio or the computer stops in between, the next
list of worktrees puts the record back or finishes deleting it. No hook
or filter of the repository runs. On Windows Axio doesn't remove records
yet.

### One project with several worktrees

A linked worktree appears under the project it belongs to while the
project's main folder is open in this window. The sidebar has one heading
for them. Its chats are in one list, pinned ones first and then the
newest. A chat that works in a worktree shows its branch on a second line.
Without a branch it shows the folder's name and **(detached)**.
Search and archived chats cover all of them. So do saved chats while one
of these folders is on screen. A search for the branch finds the
worktree's open chats. A folded heading sums up every chat below it.

The same names appear in Commands, **Activity**, questions about closing
and turns that went on after Axio closed: the project, the branch and the
chat. The button below the prompt shows the branch a chat works on, so
you can check it before you send. **New chat** always starts in the main
folder. To start one beside a worktree's chat, choose
**New chat in this worktree** in Commands. In the same folder a new chat
may do what the chat on screen may. In another folder Axio asks again when
you send.

While a worktree is open, a chat that was never used leaves the list when
you move on. It stays if its folder has unsaved edits, an open terminal or
copies to recover and no other chat leads there. Axio takes back what a
chat without a row was allowed to do.

Each folder keeps its own files, Changes, terminals, drafts and follow-ups.
Agents can work in several worktrees at once. In one folder, only one
agent may change files at a time.

**Close project…** in the main folder closes its worktrees too. Axio asks
once, says how many worktree chats close with it and names each folder
with unsaved work. If an agent works, a terminal is open or Axio still
uses Git in one of them, all stay open and a message names it. In a
worktree's chat, **Close project…** closes that worktree alone. Folders
and branches stay on disk. **Remove Project…** applies to one folder.

Axio reads this from Git's own records right after a folder opens and when
its branch may have changed. On a slow disk the worktree has a heading of
its own until then. Axio doesn't save this, and it never opens a folder
because of it. If the main folder isn't open, or the records don't
belong to the folder, a worktree appears as a project of its own. So does
a submodule.

## Start a task in a worktree

From the top folder of a trusted Git project, choose **New worktree…**
in Changes or **New task worktree…** in Commands. Choose the current
commit or a local branch. Type a new branch name, such as `fix-menu`.
Use up to 100 ASCII letters, digits, dots, hyphens and underscores.
Start with a letter or digit. Git and Windows naming rules also apply.

Review the branch, starting commit and folder. Return alone cancels.
**Create worktree** creates the branch and a new folder with the same
name beside your project. It opens in this window, [under the same
project](#one-project-with-several-worktrees). Your staged files, edits,
drafts and running terminals stay in the original folder. Only committed files go into the new worktree. That
includes the project's own Axio ask and deny rules, which apply there at
once.

Creation requires Git with support for checking attributes against a
commit (`git check-attr --source`). Use a terminal instead if the project
needs checkout filters, custom hooks, a partial clone or setup scripts.
Axio checks for repository programs before writing. It uses local Git
without system and global configuration, so line endings may differ.
Submodule folders stay empty. Axio copies an ignored file or runs an
install only if you [asked for it](#set-up-new-worktrees). To start an
agent with a prompt you have written,
[send it in a new worktree](#send-a-prompt-in-a-new-worktree).

Axio locks the new worktree until Git finishes checking out the files.
If Git stops early, look for **Incomplete checkout** in **Switch worktree**
and inspect `git worktree list`. Check the index and any files before
unlocking it in Git. Switching to an incomplete checkout is blocked.
Axio does not delete the folder or branch.

### Send a prompt in a new worktree

Write a prompt in an idle chat, then choose **Send in a new worktree…**
in Commands. Where there is room, the branch button beside **Send** does
the same. Other chats in the project can keep running.

Axio checks the model and Git, then shows one review:

- The new branch, the current commit it starts from and the new folder.
  Axio suggests a free branch name from the first words of the prompt,
  without paths, links or addresses. It uses `task` if the prompt has no
  usable words or looks like it holds a credential. **Change name…** lets
  you type another name and review again.
- What the agent may do in the new folder. It follows what this chat may
  do. If the chat has no choice yet, or you changed its provider, pick
  one here. Other chats keep their own choice.
- A warning if the project has uncommitted changes or unsaved edits.
  They stay here and the agent will not see them.

Return alone cancels. Confirming creates the worktree, opens it and
starts the turn there. The [limits above](#start-a-task-in-a-worktree)
apply. If you chose files or a command for
[new worktrees](#set-up-new-worktrees), the review names them, and the
agent starts only when all of that has worked.

If the prompt came from this chat’s [queue](#queue-follow-ups), sending
it this way pauses the messages behind it. Choose **Send next** to go on.

The prompt stays in its chat until the agent starts. If the name is
taken, Git stops, the project does not open or the agent does not start,
you are back at the prompt and a message says what was created. If you
move to another chat or project while Axio works, it does not pull you
back and sends nothing.

The project's committed ask and deny rules apply in the new folder too.
Its other `.axio` settings wait until you run `axio` there and trust it.
Settings files that Git ignores, or that you have changed since the last
commit, stay behind. The review says so and always asks what the agent
may do. Axio checks again once the folder exists, and sends nothing if
its settings differ in a way the review did not state. If [draft recovery](#opt-in-to-project-recovery) is on for the
project, the review says that it turns on for the new folder too.

### Set up new worktrees

A new worktree has only committed files. If your project needs more,
choose **Set up new worktrees…** in Commands, once per project:

- **Files.** Pick from the single files that Git ignores, or type the
  path of another one, such as `config/dev.local`. Axio copies up to 64
  of them, 64 MB together, from the main folder. It copies only ordinary
  files that Git ignores in both folders, never follows a link and never
  replaces a file. A copy gets its name only when it is complete. If Axio
  crashes in that moment, a part can stay beside it, with a name that
  starts with `.axio-copy-`.
- **One command.** Type it, such as `npm install`. It runs in the new
  folder through your login shell. It cannot ask you anything: a question
  gets an empty answer. It has 15 minutes. What it leaves running ends
  with it. If Axio itself crashes, the system tells the command and its
  programs to stop, as when a terminal closes. A program that ignores
  that, or left the command's session, goes on. Axio does not run
  commands on Windows yet.

Axio keeps the names and the command in its data folder. It never keeps
what the files hold, refuses a command that seems to hold a password or
a key, and never takes either from the repository.

The review before **New worktree…** and **Send in a new worktree…** names
every file and the command. Axio copies a file only if it still holds
what it held then. A list then shows each step and the last
lines of the command, with likely secrets hidden. You can close it and go
on working. Commands opens it again under the name of the branch.
Meanwhile Axio creates and removes no other worktree, and asks you to
wait or cancel before it closes.

If a step fails, the worktree and your prompt stay. Try again from that
step, start the agent anyway or leave it. If you were in another chat
when it finished, your prompt waits until you choose **Start the agent
now**. Before each step, and before the prompt goes out, Axio makes sure
that it is still the same folder on the same branch and commit, and that
the project's own Axio settings are the same there and in the main
folder. If not, it sends nothing. Open the folder and send your prompt
there if you want it as it is. Your prompt leaves the draft only when the
agent's turn has begun. While a set-up waits for your decision, Axio sets
up no other worktree.

If Axio closes before you decide, **Switch worktree** and **Remove
worktree…** mark the worktree with **Set-up not finished**. Axio doesn't
run the command again by itself. The mark goes when you open the
worktree. Axio keeps no path for it, only numbers that tell one folder
from another.

After you cancel, the folder goes to the Trash only if it is still the
one that Axio made, nothing was written into it, it is not open and no
program of yours works in it. If the system can't say which programs do,
it stays. On Windows it always stays. So does the branch, everywhere.

## Remove a worktree

Choose **Remove worktree…** in Commands or at the end of **Switch
worktree**, then pick one. **Remove this worktree…** takes the one on
screen. Axio moves the folder to the Trash and never deletes it.
Afterwards it says how large the folder was. Emptying the Trash frees
that space. On Windows Axio removes nothing yet, also not the record of a
worktree whose folder is gone.

Axio first reads the whole folder and changes nothing. Any other command
cancels that check. It ends in one of three answers:

- **No work is only here.** Every commit is on a branch, a tag or a
  remote branch, and every ignored file is the same in the main folder.
  One question moves the folder and names the ignored files that go.
- **Some work isn’t saved.** Axio lists it with counts and the first
  names: changed, deleted, staged and new files, ignored files, files
  that Git was told to pass over, an unfinished merge or rebase, Git
  settings that only this worktree has, separate repositories, and
  commits that nothing else holds. **Show all names** lists every name in
  full, up to 1,000 of a kind. If there are more, the button is called
  **Show more names**. Moving the folder takes a second question.
- **Axio can’t tell.** It says why, and shows the command for a terminal.
  This happens on a network share, in a repository that uses filters such
  as Git LFS, with more than 500,000 files or after a minute.

Not all of it is in the folder. Git keeps a record of each worktree in
the repository, and Axio removes that too. Commits that nothing else
holds, staged changes, an unfinished operation and the worktree's own Git
settings are only there. The second question lists them apart from the
rest, because the Trash doesn't keep them.

Return alone always keeps the worktree. The branch always stays, and so
do stashes. A commit that you amended or reset on the branch stays in the
branch's own history on this computer, so it does not count as lost. Two
kinds of ignored folder need no second question, and Axio names them with
their size: one that holds a valid `CACHEDIR.TAG`, as many build tools
write, and `node_modules` beside a lock file. A build or an install may
not bring back everything in them, such as your own changes. Those are in
the Trash until you empty it.

Axio never removes the main folder, or a worktree that is in use: while
an agent works in it, a terminal runs in it, a file has unsaved edits or
a message waits there. The same goes for a worktree that is locked, that
holds another worktree or a submodule, or in which another program of
yours runs. If the project is open in this window, it closes first. Its
saved chats stay in Axio’s data folder, but a chat opens only in the
folder it belongs to.

After your answer Axio reads everything once more. If anything changed or
a program works in the folder now, nothing is removed. The folder then
moves in one step. What a program writes into it at that moment is in the
Trash too. If another folder took its place just then, Axio puts that one
back. On Linux Axio uses the Trash of your home folder if it is on the
same disk, and otherwise the one at the top of that disk. It has to be an
ordinary folder of your own. If the folder can't go to the Trash, it
stays where it is and Axio says why. No hook or filter of the repository
runs.

Git's record goes last, as it does for [a worktree whose folder is
gone](#remove-the-record-of-a-missing-worktree). Axio looks at it once
more and keeps it if anything in it changed, if work is only there that
you didn't agree to lose, or if it can't tell.

If Axio or the computer stops halfway, the folder is either still there
or in the Trash. If it is in the Trash, only Git's record is left, and
you can remove that like any other missing worktree's.

### Get a worktree back from the Trash

Put the folder back and open it in Axio. All its files are there, but Git
has no record of it any more, so it shows no changes and can't commit.
Axio says so and shows one command that makes it a worktree again.
**Copy command** puts it on the clipboard. Axio doesn't run it. The
command changes none of your files. What was staged is not staged
afterwards.

The folder gets the branch and commit it had. If that branch is in use
elsewhere, has other commits now or is gone, the command makes a new
branch at the old commit instead and leaves the other one alone. Axio
knows this from two lines that it keeps in the repository's
`axio-worktrees` folder, next to Git's own records. For a folder whose
record something else removed, it takes the branch that has the name of
the folder. If there is none, it says so and shows no command. On Windows
it never shows one. **Get this worktree back…** in Commands shows it all
again.

## Work beside a chat

Use **Files** or **Changes** to open a pane beside the conversation. It
takes half of the space until you drag the divider. In a narrow window,
choose **Back to chat** to return to the conversation. **⌘L** focuses the
prompt and keeps the pane open when the window has room for both. **⌘W**
closes the pane.
**Terminal** opens below the workspace and stays with the project.

Axio checks the visible file in the background when you return to
the window or project, reveal the editor, finish an agent turn or
submit a terminal command. If you have no edits, Axio reloads changed
text with a notice. The visible row and cursor follow unchanged text when
lines move. The cursor also follows changes when you return to another tab.
If an edit spans the cursor, Axio uses the nearest available line and
column. A selection survives when the text changes entirely before or after it.
These checks run on events. A background write or a long-running
Windows command can finish later. Returning to the window checks again.

**Changes** separates two comparisons.

- **Unsaved edits** compares each draft with the last loaded or saved
  copy. You can review drafts even outside a Git repository. If a file
  with unsaved edits changes on disk, Axio keeps your edits and warns
  you. **Review** compares them with the changed version on disk.
  Choose **Save copy…** before **Reload** to keep both versions.
  Missing or unreadable files keep their last available text.
  In **Review**, the margin shows additions (+), removals (−) and
  **EOF** for a line with no final line break. Find and Copy use the
  displayed text without the margin. Selecting across a replacement
  includes both its old and new lines. Choose **Edit** to return to
  the draft with its undo history intact.
- In a Git working tree, **All changes** shows every file that differs
  from the last commit, new files included. Each row says **New**,
  **Changed** or **Deleted**. Expand a file to inspect its patch.
  Files that Git ignores are not listed. Neither is work that is already
  committed, also when an agent committed it. Find that in **History…**
  or **Compare…**.

Changes compares again by itself when you open it, when an agent
finishes a step that can write files, and when a turn ends. Your open
patch, page, scroll position and focus stay. If the file you are reading
changes again, you keep the patch you have, marked out of date, until you
close it or choose **Refresh**. The list is also marked out of date after
you save a file or submit a command in the terminal. Typing without
pressing Return leaves it alone. Refresh yourself after switching
branches or changing files elsewhere while Changes is open.

Choose what to review in Changes.

| View | What it compares |
| --- | --- |
| All changes | Tracked and new files on disk with HEAD, including staged deletions |
| Staged | The Git index with HEAD, even if later edits cancel out the staged change |
| Unstaged | Saved working files with the Git index |
| Compare… | Tracked files on disk with the commit shared with a local branch |
| History… | One saved commit with its first parent, or an initial commit with an empty tree |

**Review tracked files** and **Review untracked files** in Commands show
one half of All changes, for a list too long to read at once. A view you
choose stays until you choose another. A file that left the index but is
still on disk has two rows, one deleted and one new, as in `git status`.

Choose **Compare with branch…** in Commands to see the same comparison.
It includes your branch's commits and saved edits. Changes made only on
the other branch after the split stay out. Unsaved editor text stays
in its tab. Choose **All changes** to return to a comparison with HEAD.
Reopen the branch list if the chosen branch moves. Axio needs a single
merge base and up to 1,000 local branches with visible names.

For new files, Axio skips its data folder and linked, binary, oversized or
sensitive-looking files. Hidden files stay out of every list. The view says
how many changes it leaves out and why. The green tick appears only when
nothing changed and nothing was left out. Secret detection can miss
sensitive text or hide ordinary files.
Use the command palette to switch comparisons from the keyboard.
**Open working copy** opens the file on disk. Browsing comparisons
leaves the Git index alone. [Stage and commit](#stage-and-commit)
require separate confirmation.

Expand a file to see old and new line numbers. Click a line with a new
number to open it in the editor. **Jump to line** (or **Jump to changed
line** in Commands) searches added lines by path, line number or text.
It searches the first 1,000 readable additions, using up to 160 characters
per line, and lists up to 80 matches. A jump requires the saved file to match
the right side of the comparison, with no unsaved edits. For a staged
patch, later edits on disk can prevent a jump.

To ask about one change, click the chat bubble on an added or removed
line. Axio quotes the text in your draft with the file, comparison and
old or new line number. Add your question, quote another line or undo
the insertion. Nothing is sent. Shortened lines have no button. Refresh
an outdated comparison first. Check the quote before sending because
sensitive text detection can miss things.

Choose **Add patch to draft** on an expanded file to append a labelled
snapshot of that file's patch, including deletions and context. Undo
removes it in one step. This requires a complete text preview with no
shortened lines and a draft under the 64 KiB limit. Refresh a comparison
marked stale first. The snapshot reflects the last comparison, even if
another program has since changed the file. Check for sensitive content
before sending. Axio can miss secrets.

The comparison only counts changed hidden files and can miss submodule
or mode-only changes. Unstaged ignores a difference consisting only of
CRLF conversion when the repository settings or text attributes explain
it. Other comparisons use raw bytes. Personal settings and filters can
make Git's own diff look different. Large comparisons may be partial.
The view lists up to 500 changes and says how many files are left out.
Binary files and files over 1 MiB have no text preview.

A long file shows only what changed in it, as a short one does. If two
versions have thousands of differences, the patch can be longer than it
has to be. It always leads from the old text to the new one.

A patch over 400 lines opens in pages. Use **Previous lines** and **Next
lines** above or below the patch, or **Next patch lines** in Commands.
You can comment on any line of the page you are reading. **Refresh**
returns to the same page if the file's patch is the same and closes the
patch if it changed. You can stage and commit a patch of any number of
pages. **Add patch to draft** still needs it to fit on one page. If
either version of the file may contain credentials, only the first page
is shown and **Jump to line** leaves out the rest. This check can miss
secrets or hide ordinary files.

### Review a commit

Choose **History…** in Changes or **Review a commit…** in Commands.
Search up to 100 recent commits by title, date or commit ID. Type part
of a title or move the selection, then press Return. You can also
click a result. Opening a subfolder limits history to that folder.

Changes shows the selected commit and its first parent. For a merge
this shows what the merge brought into the first parent. An initial
commit shows new files. If a shallow checkout lacks the parent, Axio
asks you to check the checkout. It never downloads history.

Expand a file to read its patch. **Add patch to draft** and line comments put
a labelled snapshot in the draft for review. Staged changes, later
edits and unsaved buffers stay separate. Choose **All changes** to return
to your working files. History never checks out a commit, stages a file
or creates a commit.

The picker hides long, sensitive-looking or misleading titles. The
preview skips hidden paths and screens both sides for likely secrets.
Review the text before sharing it. Detection can miss sensitive text.
If the selected commit leaves the recent list, reopen History.

### Stage and commit

1. In **Changes**, choose **Unstaged** for an existing file or **All
   changes** for a new one. Expand it and choose **Stage file…**. This
   takes the entire saved file, including a deletion. To undo staging,
   expand it in **Staged** and choose **Unstage file…**. Both actions
   leave your working copy alone. If the staged version has its own
   edits, either action can lose them. Cancel to keep that version.
2. Read **Staged** to see what would go into the commit. Choose
   **Commit staged changes…** and enter a one-line message of up to
   200 characters. Review the branch, identity and list of files. Return
   cancels at the confirmation and keeps your message. Choose
   **Commit locally** to proceed. A commit stays on this computer until
   you [push it](#push-and-open-a-pull-request).
3. These commands also appear in **Commands** in the same views.
   Refresh after external changes. Finish active agent turns and save
   edits to the files you want to review. Use a terminal for individual
   hunks, unresolved conflicts, a detached HEAD, hidden paths, new
   executables and binary changes. Before the first commit, Git must
   support `show-ref --exists`.

Axio stages and commits only what it can show you in full. A line over
1,000 bytes appears shortened, so a file with one, such as minified
code, needs a terminal. So does a file whose later pages are hidden
because it may contain credentials. Changes says why a file cannot be
staged in place of its button, and why Staged cannot be committed beside
**Commit staged changes…**. It names the file, or the first one and how
many more there are.

Only confirm in repositories you trust. Confirmed actions use Git's
normal settings. Filters, hooks and signing programs can run, change
the result or refuse the operation. Interactive signing may require
a terminal. Credential detection can miss secrets or flag ordinary
code. Check the patch yourself.

Axio checks the selection before confirmation and the Git state again
before writing. Other programs can still make changes while Git runs.
If Git times out or the result is uncertain, check `git status` and
`git log` before retrying. Axio never retries a write automatically or
removes an existing lock.

### See a pull request

Axio uses GitHub's own program, `gh`, and your sign-in there. Install it
from [cli.github.com](https://cli.github.com) and run `gh auth login` in a
terminal first. If you are signed out, **Sign in in the terminal…** opens
a new tab with the command typed, and you press Return. On Windows, Axio
shows the command with **Copy** instead, for a terminal outside Axio, since
its own tab lacks what `gh` needs there. Axio never reads or keeps the
token. A sign-in that exists only as `GH_TOKEN` or `GITHUB_TOKEN` does not
count, because Axio passes neither on.

The first row of **Changes** names your branch. Choose **Open pull
request…**. Nothing in the project asks GitHub anything before this click.
Axio then finds the remote, asks `gh` who is signed in and reads what
GitHub has. If several remotes are possible, choose one. A pull request
that is already there shows in the row. If there is something to push or
open, Axio [shows it to you first](#push-and-open-a-pull-request) and
sends nothing yet.

The row shows the pull request, its state, its checks and what stands in
the way, for example "#12 Fix the tide table · Open · 1 check failing on
1a2b3c4d5e · Changes requested". The checks belong to the commit named
there. The failed checks are named below it. **Open in browser** opens the
page of that pull request, and the buttons for failed checks open pages of
the same repository. A check with a page anywhere else is named without a
button. If GitHub has commits that you lack, the row says so.

The same actions are in **Commands**. **Read pull request again** asks at
once, and so does Axio after a push that did not go to the end. On its own
it reads the state at most once a minute for all your projects together,
only while its window is in front, and less often when nothing changes or
GitHub does not answer. If you switch to a branch that goes somewhere
else, it asks nothing until you click again. Closing the project or Axio
ends a question to GitHub that is still open.

A host alias from your SSH settings is not recognised as GitHub. Axio
leaves a remote alone if it is a mirror, has several addresses, reads from
one repository and pushes to another, or has an address with unusual signs
before the server's name.

### Push and open a pull request

1. Choose **Open pull request…** in the first row of **Changes**, or
   **Push 1 commit…** if the branch has a pull request already.
2. Read what would leave this computer: from which folder and branch, to
   which repository and whether it is public, the exact commit, the
   commits that go out, the branch they should be merged into and the
   changed files that stay behind. A commit counts as going out unless
   your branch or the main branch on GitHub has it right now. If this
   computer lacks the newest commit there, the number says "at least". In
   a fork, the pull request opens in the repository yours was forked from.
3. For a new pull request, edit the title and text, which come from your
   commits. It opens as a draft unless you turn off **As a draft**. Then
   choose **Push and open…**, or press ⌘↩ (Ctrl+Enter). Escape goes back
   and keeps what you typed until you close the project.
4. Answer the question. The keyboard starts on **Cancel** there, so Space
   or Return alone sends nothing.

Axio pushes your branch up to the commit you reviewed, never a later one,
to a branch of the same name. Push options and signing from your Git
settings stay out of it. It never forces, deletes or pushes tags, and it
does not push the branch that pull requests go into. If GitHub has commits
that you lack, it changes nothing and says so. Merging, closing and
commenting stay on GitHub.

If a `pre-push` hook would run, the review names it, because Git runs it
with all your rights. That includes one in a folder set with
`core.hooksPath` and one from your Git settings. Git's own sign-in and SSH
programs, such as those in `credential.helper` and `core.sshCommand`, run
with your rights too, already when Axio reads the remote, as with any
`git push`. The review doesn't name them.

Right before the push, Axio looks once more. If the hook, the branch or
the remote changed after the review, it pushes nothing and asks you to look
again. The same goes if `gh` uses another account by then, or if GitHub
says something else about the repository: whether it is public, its default
branch or the one it was forked from.

A push can take up to 10 minutes, and **Stop** ends it. After a stop or an
error, Axio asks the remote whether the commits arrived, and GitHub
whether the pull request was opened. If it cannot tell, it says so. **Look
again** starts over with what GitHub has. If the commits arrived and only
the pull request is missing, **Try again** looks for one first and then
opens it, without a second question unless you changed the words. Commits
and new agent turns in the project wait for a push, and so does closing
the window.

SSH and HTTPS remotes work if `git push` needs no question in a terminal.
For HTTPS, `gh auth setup-git` sets that up.

## Ask about a project

Open a folder and type in the composer, or write on the scratchpad and
choose **Move draft to project**. If the project already has a draft, the
scratchpad keeps yours. Opening a folder never sends a prompt.

**Default model** follows the CLI configuration. If that names none, Axio
opens the model menu when you send and keeps your draft. Open the menu
yourself to search the CLI's offline catalogue for this chat. Each row says
whether the model uses your ChatGPT plan or an API key. Those you can use
at once come first. For an unlisted model
enter a complete `openai:ID`, `anthropic:ID` or `opencode-go:ID`. Use
**Reasoning** to choose a supported level. Unknown models use their
default. Choosing a model sends nothing. The buttons under the
prompt show the choice for the next turn, and so does the confirmation.

Axio remembers the last model and reasoning level you chose, also after you
quit. The next project you open starts with them. A new chat, or a saved one
that you open again, starts with those of the chat you were in. Choose
**Default model** or **Clear saved preferences** in Settings to go back.
Only the model's name and the level are kept, in Axio's data folder. If the
model needs a key or a sign-in that is gone, Axio says so when you send.

If a folder you open is not in Git, Axio tells you, because nothing there
can bring back what a command changes. Choose your project's own folder.

The helper uses the CLI's settings, credentials
and session storage. Run `axio doctor` in the terminal to check setup.
Axio finds the [tools you installed](#find-your-developer-tools) for
commands and Git hooks.
The conversation shows retries, compaction, token counts and estimated
cost when the engine reports them. Estimates are not a billing record.

Click **Send** or press **⌘Return**. The first time in a chat, review the
project and model. Later prompts [send straight away](#choose-what-the-agent-may-do).
The provider may receive the prompt, previous conversation, instructions
and saved files, including hidden files that the editor omits. Usage may
incur charges. Only use folders you trust. Unsaved buffers and terminal
output are not attached automatically.

### Sign in with ChatGPT

Models that start with `chatgpt:` use your ChatGPT plan or credits. No
other model does. Choose **Sign in with ChatGPT…** in the model menu, or
**ChatGPT sign-in…** in Settings, then **Open browser**. Approve access on
OpenAI's page and return to Axio. It says whether the sign-in worked and
opens the model list. You type no command, and Axio never sees your
password. Signing in sends nothing to a model.

Axio waits up to five minutes. **Cancel sign-in** under the prompt ends the
wait, and so does closing the app. Axio also asks when you send to a plan
model without a sign-in, and keeps your draft. A turn that failed because
of the sign-in shows **Sign in with ChatGPT…**.

The dialog says whether you are signed in and offers **Sign in again**,
**Use another account** and **Sign out**. It also says how Axio keeps the
sign-in. On macOS, a new data folder uses private files, which programs
running as you could read. To use Keychain, [choose it in a
terminal](../../README.md#sign-in-with-chatgpt) before you sign in. Desktop and
the `axio` command share the sign-in if they use the same data folder.

### Save a provider's key

Models that start with `openai:`, `anthropic:` or `opencode-go:` need that
provider's API key, which it bills separately from a ChatGPT plan.
Copy the key from the provider's page. Then choose **OpenAI key…**,
**Anthropic key…** or **OpenCode Go key…** in Settings and choose **Save
from clipboard**. You do not need a terminal. Axio also asks when you send
to a model whose key is missing, and keeps your draft. A turn that failed
for want of a key shows **Save a key…**. For an OpenAI model, the dialog
also offers **Use ChatGPT plan…**.

The dialog says whether a key is saved and offers **Remove saved key**.
If the provider's variable, such as `OPENAI_API_KEY`, was set when Axio
started, that key comes first. Desktop and the `axio` command share the
same saved key: in the Keychain on macOS, in Credential Manager on
Windows and in a private, unencrypted file on Linux. Axio never shows a
key and checks nothing with the provider when you save one. The key stays
on your clipboard until you copy something else.

An endpoint from your own settings reads the variable you named there.

### Add unsaved text to your question

To include an unsaved excerpt, select text in a file and choose
**Add selection** in the file footer or **Add file selection to draft**
from Commands. Axio appends the project-relative file name, starting
line and exact selection. Undo removes it in one step. The whole draft
must fit in 64 KiB. Axio skips likely secrets, but detection is imperfect.
Read the draft before sending.

### Send pictures

Copy a screenshot or another picture and paste it into a project prompt.
You can also drop picture files onto the prompt, click **+** or choose
**Add picture to prompt…** in Commands. If you copied text together with
a picture, as from a spreadsheet, Axio pastes the text.

The pictures wait above the prompt with a small preview, their size and a
button to remove each one. A message takes up to five and needs a few
words as well. Axio reads PNG, JPEG, WebP, BMP and TIFF, and the first
picture of a GIF. Each file can have up to 50 MB and 50 million pixels.

Axio never sends the file itself. It writes a new PNG or JPEG file of at
most 1,568 pixels on the longer side and 1.5 MB, and says **Made smaller**
if yours was larger. Small text in a tall screenshot can get hard to read
that way, so cut out the part that matters. The new file has no camera
data and no location. See-through parts become white. The preview shows
what the model gets, so look for passwords and names in it. Axio cannot
find those in a picture.

The first question in a chat says how many pictures go to which provider.
If Axio does not know that the chosen model reads pictures, it sends
nothing and keeps your draft. That includes models of your own endpoint
and of OpenCode Go. A model of your ChatGPT plan gets pictures if OpenAI
documents that the model of that name reads them.

- The conversation names the pictures of each question with their size.
- Later questions in the chat send the newest pictures again, up to 20 of
  them. They count as input each time. Older ones are left out.
- A message with a picture can't wait in the queue.
- Pictures in a draft stay in this window. A recovery copy keeps the text
  without them, and closing says so.
- Sent pictures stay in Axio's data folder, in `blobs`, readable only by
  you, until you [delete the chat](#delete-a-chat). If the file of one is
  missing later, the chat goes on without it.

### Let a chat search the web

**Web search off** under the prompt, or **Search the web in this chat…** in
Commands, lets the model use its provider's own web search. Axio first says
what that means. The button then shows **Web search on** until you switch
it off or close the project. A new chat starts without it.

- The model decides when to search and writes the words. They go to your
  provider and can contain something from the chat or your project.
- One message leads to at most 5 searches. With an API key, OpenAI and
  Anthropic charge about $0.01 for each, on top of the tokens. The line
  under the reply counts them.
- With your [ChatGPT plan](#sign-in-with-chatgpt), searches use up the plan.
  OpenAI does not say how much. They read OpenAI's saved copies of pages,
  which can be out of date. Only Axio counts them there, so within one reply
  it can stop a sixth search only after it has started. The reply then ends
  unfinished, and Axio says why. Opening a page counts as a search too.
  The reply links the pages it cites. They are not listed under each search.
- What a search finds counts as tokens too, and can count again at each
  further step of the same answer. Later messages do not send it again:
  they keep the answer and its links, not the pages.
- Every search shows all its words in the conversation, with links to the
  first three pages it found. **Show all** lists up to 20 with their titles.
  A link asks before it opens. A character that you could not see shows as
  `�`, and `…` marks words cut after 4,000 characters. A page that the model
  opened shows its whole address. A chat you open again shows the words and
  how many pages there were.
- A web page can try to make the model do something. So a chat that works
  without asking cannot search. If you change a chat to **Work without
  asking**, its web search goes off and Axio says so. While search is on,
  Axio also asks before each command that you allowed in the chat.
- If you change from a model on your plan to one with a key, or back, web
  search goes off, because what you agreed to no longer fits.
- If a reply breaks off after a search, Axio does not send your message
  again by itself, since the search was billed. It says so, and the cost
  shows as unknown.
- It works with an OpenAI or Anthropic API key and with your ChatGPT plan.
  On the plan, Axio allows it only for models that OpenAI's documentation
  lists for web search. It does not work with OpenCode Go or your own
  endpoint, and some models or accounts may not offer it.

With an API key this has not been tried with a real provider yet. On the
plan, one search was tried on 30 December 2026, without Axio's own tools.

### Choose what the agent may do

- **Read only** blocks file changes and shell commands. A blocked step
  says so, and **Change what this chat may do** below it opens this choice.
- **Review actions** asks you about each proposal.
- **Work without asking** lets the agent change files in the project
  folder and run commands until the turn ends.

Axio remembers the choice for this chat and for new chats in the same
folder until you close the project. Later prompts then go straight to
the agent. Axio asks again if you change provider or open a saved chat.
To change it, use the button under the prompt or **What this chat may
do…** in Settings. That sends nothing.

A question that gives an agent rights, sends something, or deletes a chat,
a file, edits or saved copies opens inside the window. The keyboard starts
on the button that does nothing, so Return, Space or a key you hold down
gives, sends and deletes nothing. Tab moves to the other answers, and a
short press of Space or Return chooses one. A click on one of them counts
once the question has been on screen for a moment. A double click chooses
none, so it cannot answer two questions in a row.

**Work without asking** runs commands with your account permissions.
They can change files outside the project and use the network. Deny rules
in your settings still apply. The turn pauses for you if it wants to
change a file with unsaved edits, and goes on once you save them. Hidden
paths, background processes and commands over one line are refused. A
long change is not, though the agent cannot change files over 8 MiB. One
reply holds up to 256 KiB, so a longer new file takes several changes.
**Review this turn** can undo its file edits but not the effects of its
commands. For work you may want to throw away,
[send the prompt in a new worktree](#send-a-prompt-in-a-new-worktree).

If such a turn has to wait for you and its change is longer than 1 MiB,
**Review part** opens the beginning and says how many lines are not
shown. **Apply…** then asks a second time, because it also applies what
you have not seen.

With **Review actions**:

- A short command or change shows in full above the buttons, and one
  click on **Run once** or **Apply once** approves it. Any other shows
  **Review command** or **Review change** first, which opens the whole
  text and says why. A change then takes one click on **Apply once**. A
  command asks once more after **Run…**, because it cannot be undone.
- The whole text opens first if it does not fit above the buttons or has
  letters outside plain ASCII. So does a command that may run more than
  one, with `;`, `&`, `|`, a backtick, `$(`, `<(` or `>(` anywhere in it,
  or one with two spaces in a row. That includes `cargo test 2>&1` and a
  sign in quotes.
- A click counts once the text has been on screen for a moment. Coming
  back to the window starts that moment again. A double click, a key you
  hold down or a press that began on the question before approves nothing.
- **Apply once** writes the change to disk. Save any unsaved edits to
  that file first. A changed base requires a fresh proposal. Hidden
  paths and links are refused.
- You can only approve a change that you can read in full. The full view
  takes up to 1 MiB of diff. Axio refuses a longer one, asks the agent to
  make it in smaller parts and tells you why it was blocked.
- **Run once** runs the command from the project folder with your
  account permissions. It can read or change other files and use the
  network. The command runs outside the manual terminal. Only
  single-line foreground requests up to 4 KiB are offered. Output can go
  to the provider.
- **Allow in chat…** is for a command that comes back often, such as your
  tests. It shows the whole command and asks once more. After **Allow** the
  command runs, and Axio doesn't ask again when the agent wants it in this
  chat. Only the same text counts, down to the last space. The chat marks
  each such run with **Allowed in this chat**. The command can do something
  else once the files it uses have changed, so read the changes you apply.
  While [web search](#let-a-chat-search-the-web) is on, every command asks.
  To take it back, choose **Ask before every command again** in Commands or
  make a new choice under **What this chat may do…**. It also ends when you
  archive the chat, change provider or close the project, and Axio never
  saves it. File changes always ask.
- **Chat** returns to the conversation without deciding. **Decline**
  skips only that action. **Declined** records your choice. **Blocked**
  identifies a refusal by Axio. A deny rule in your settings also stops a
  command that you allowed in this chat, and an allow rule in your settings
  cannot skip review. **Stop**
  asks to interrupt the turn.
- To suggest an alternative, choose **Note…** (the pen in a narrow
  pane) or **Decline with note…**
  in the command palette. Write one line, choose **Review note…** and
  confirm **Decline and send**. Cancel keeps the request pending. The
  action cannot run on that decision. Your provider receives the note
  as part of the tool result and the session keeps it. Avoid secrets.
  Desktop rejects likely credentials, invisible characters and notes
  over 1,024 UTF-8 bytes. Some long paths can trip this check too.
- Command results show their output with [likely secrets
  hidden](#what-is-hidden-in-output). It can miss some. **Finished with
  errors** means a tool failed during the turn, even if a later retry
  succeeded. Check each result.

Axio refuses commands, paths and changes containing invisible formatting
controls, fillers or variation selectors. Even a legitimate emoji can
include a variation selector. For a file change, the step says so and the
agent is asked to write it without them. Check the original text before
making such a change by hand.

Two read-only turns can run in separate chats in the same open project.
Each uses a separate session and can
incur provider charges. A turn that can change files needs the project
to itself until the engine exits. You can type a follow-up while waiting.
**View run** returns to the only running chat. With two turns running,
use **Activity** to choose one.
Choose **Stop** and confirm to interrupt that turn and keep the partial reply visible.
An action that you or Axio allowed at the same moment then does not run and
shows **Skipped**. One that was already running is ended.
The prompt grows to fit up to eight lines, including wrapped text. It
scrolls sooner if space is tight. **Use prompt again** fills an empty
composer without sending. Undo removes the inserted prompt in one step.
If a follow-up is already in the composer, **Queue draft and reuse prompt**
moves it to this chat’s queue first. A full queue leaves the draft intact.
Queued messages need their own recovery setting to survive closing.

While Axio checks the model before sending, you can still stop or
decline work in another chat. If the check finishes after you switch
chats or edit the prompt, Axio keeps the draft and explains why it did
not send. **Outcome unknown** means a tool result never arrived. Check
the project before retrying an action that may have partly run.

A failed turn says why in one line, such as a missing model, sign-in or
an unreachable provider. **Show details** reveals the engine's error
output with credentials, keys, tokens, email addresses and home folder
paths removed, up to 24 lines or 2,000 bytes. Removal relies on
patterns, so read the text before you share it. **Check setup in the
terminal** opens the terminal. On macOS and Linux, Axio types the full
path of its bundled `axio` and `doctor` at an idle prompt, then waits for
you to press Return. The full path matters because your startup files can
put another installed copy first. If this app has a data folder of its own,
the command names that too. If the shell is busy, check again once
it is free. On Windows, type `axio doctor` yourself.

### Find your developer tools

An app opened from Finder or a Linux launcher starts with only the
system folders on PATH. When that happens, Axio starts your own shell
once in the background as the app opens and asks for its PATH. Agent
commands and Git hooks then find the tools you use in a terminal, such
as those from Homebrew, Cargo or mise.

- This runs your shell's startup files as an interactive login shell,
  with no input and no terminal. Axio takes only PATH from them. No other
  variable they set reaches the agent or a hook.
- The window opens without waiting. A prompt you send first waits for
  the answer, and so does a confirmed Git change.
- Axio ignores relative and empty PATH entries. Git hooks also skip
  folders inside the project.
- After five seconds, or if the shell gives no answer, Axio stops it and
  uses the usual folders for Cargo, mise, Homebrew and local programs.
- An app started from a shell keeps that shell's PATH and asks nothing.
  Windows also keeps the PATH it was given.

Axio asks once each time it opens. Restart it after you change PATH.

### Insert a file path

In a project prompt, click **@**, press **⇧⌘M** on macOS or
**Ctrl+Shift+M** on Windows and Linux, or choose **Insert file path
into prompt** in Commands. Search by name and press Return or click a
result. Escape cancels. Undo restores the previous text in one step.

You can also type a prefix such as `@mai:2` before using the shortcut.
Choosing `src/main.rs` replaces that prefix with `src/main.rs:2` in
backticks. A selection takes precedence over a prefix. Typing an @
alone never starts a scan.

You can also drop up to 16 files from this project onto the prompt text
area. If all of them are pictures, they [go with the
message](#send-pictures) instead. Desktop inserts their relative paths at
the caret or replaces the selection. It keeps the first occurrence of each
name in drop order. Undo restores the whole selection in one step. If a
file is outside the project, missing, hidden, linked or looks like a
credential, the whole drop is refused. Folders and files under
node_modules, target, build and dist are excluded. If your file manager
does not deliver a drop, use the picker instead.

The picker uses Quick Open’s list and filters likely credential names.
Untracked and Git-ignored files may appear. Check the name before
sending. The path is editable text and stays as written if the file
moves. Inserting it does not read the file contents, attach unsaved
edits or send the prompt. Once you send a turn, the agent can read
the saved file. Use **Add selection** for an unsaved excerpt.

## Read a reply

Replies render Markdown, including headings, emphasis, lists, quotes,
tables and code. Select any part of the conversation and copy it with
**⌘C**. **Copy** beside a reply or a code block copies just that text.
Long code lines wrap. Tables are simplified to plain rows of text, and
HTML in a reply is shown as text.

A turn shows its text and tool steps in the order they arrived, while it
runs and afterwards. Each step has a line that names what it acted on,
such as the file it read or the pattern it searched for, up to 80
characters.

- More than five finished reads and searches in a row share one line,
  such as **Read 9 files, searched 2 times**. Choose **Show** to list
  them. Changes, commands and any step that did not end as **Done** keep
  their own line.
- A command's output belongs to its step. It stays folded behind **Show
  output** if the command succeeded and is open if it failed.
- Output of more than 24 lines or 2,000 bytes shows its first 8 and last
  16 lines, or less if they are long, and says how many lines are left
  out between them. **Show all** opens the rest, up to 2,000 lines and
  64 KB. **Show less** beside the step closes it again.
- A web search shows its words and links up to three of its pages. **Show
  all** lists the others. See [Let a chat search the web](#let-a-chat-search-the-web).
- Likely secrets in output are replaced with `[redacted]`. See
  [what is hidden](#what-is-hidden-in-output).
- Nothing folds while you read further up, select text or use Find. It
  waits until you are back at the end. Opening or closing a line leaves
  the rows above it where they are.
- A turn lists its first 128 steps and says how many more followed.
- Find looks only at output that is open.

A file inside the project is shown as a link. A link to a file in the
project opens it beside the chat. A web link asks first and shows the
full address. Any other link is refused. In the conversation, Tab and
⇧Tab walk its links and Return follows the selected one. VoiceOver
announces when a reply finishes.

### What is hidden in output

Desktop judges a command's whole output before it shortens it. It hides:

- the rest of a line after a name such as `password`, `DB_PASS`, `token`
  or `api_key` with `=` or `:`, also with a space before it, and what
  follows `Bearer` or `Basic`
- the rest of a line after an option such as `--password` or `--token`,
  and after `-u` or `--user` with a `user:password`
- keys and tokens of known services, whole private keys and any word
  with an `@`
- any other run of 32 letters, digits, `_`, `-`, `+`, `/` or `=`, or of
  20 with both letters and digits. That includes hexadecimal keys and
  base64.

These show, because they tell why a command failed:

- a path that starts with `/`, `./`, `../` or `~/`, or ends like a file,
  if nearly all of it is spelled in words. A slash alone is not enough,
  and an address with `://` never counts as a path.
- the 40 digits of a commit straight after the word `commit`
- the name of a test after `::`, if it is made of words
- a line number after the name of a source file, such as
  `src/token.rs:12`, and what a compiler says there after `error:`,
  `warning:`, `note:` or `help:`. The text of that line, as a search shows
  it, stays hidden if the file is named like a secret.
- the missing name after `KeyError:`
- lines that only divide, and spaces, so a marker such as `^^^^` stands
  where it belongs. Your home folder shows as `~`.

What Desktop cannot tell from a secret stays hidden. That can hit a path
with a long number or hash in it. The opposite can happen too. These can
show:

- a short password with no name beside it, or after a name with neither
  `=` nor `:`, since it looks like any other word
- a value on the line after its name
- a key or token that is split over two lines
- a password after an option that does not name it, such as `-p`

### Keep your place

Scroll up to read while a reply arrives. Switch chats or projects and
return to the same line and selected words. Desktop keeps your place
in memory while the project stays open. If the text changes, Desktop
checks the words again and drops a selection it can no longer identify.
Choose **Jump to latest reply** to follow new replies again. An action
review opens at its beginning and keeps its selection separate from chat.
If you open Find while a saved chat loads, the chat opens in the
background and Find stays with the conversation you were reading.

## Move a draft to another chat

Open the destination chat once, then return to your unsent prompt. Press
⇧⌘P or Ctrl+Shift+P and choose **Move draft to another chat…**. On wider
windows you can also choose **Move draft…** from the chat title menu.
Only idle, unarchived chats with empty prompts in this project appear.
Type a name or select a row with the arrow keys and press Return. You
can also click a chat. Escape leaves the prompt where it was.

The destination opens with the text and cursor ready for editing. Nothing
is sent. The draft's undo history replaces any undo history in the empty
prompt. Each chat keeps its messages, model settings and queued follow-ups.
To move the text back, repeat the command. Moving a recovered prompt
doesn't extend its expiry. Its recovery copy names a saved chat only
while that chat is on screen and you have chosen to
[open where you left off](#open-where-you-left-off).

## Return to a chat

Choose **New chat** to keep a separate draft. In an empty prompt, ↑
recalls the last question in this chat. Keep pressing ↑ for older prompts
or ↓ to return to a newer one and then the empty draft. Editing exits
recall. Each step is undoable. Recall uses the last 64 nonempty prompts
from the conversation, collapsing consecutive repeats. For saved history
Axio keeps up to 64 KiB of whole recent questions for recall. Browsing
earlier pages keeps the same recall order.

**Search chats** (⌘K) filters by title, project path and questions in
loaded conversations. Return opens the first matching active chat. If a
question matches, Find selects the text in the conversation. To search
the current project's saved prompts, type a phrase and choose **Search
saved**. The phrase travels to the bundled CLI over a pipe. Results
include questions on any branch, even when the title differs. Replies
are excluded. Open a ready result to jump to the first matching question
on the active branch. Find can then step through replies too.

Choose **Include saved replies** for a single search of questions and
replies on the active branch. Results show the speaker and a short
excerpt around the first match. Replies can quote files or command
output. Redaction can miss secrets. Tool records and hidden reasoning
are excluded. Opening a result takes you to its page. Find highlights
matches in visible text. Saved search uses the original Markdown.
A phrase split by markup may only match in Find. Text in a link address
or across a page break
may have no selectable match. Closing the search drops the excerpts.

Use the title menu to pin, rename or archive a chat. Clear a custom
name and choose **Reset** to use the original title again. Choose a row
in **Archived chats** to restore it. Archiving leaves the saved session
intact. To remove it from your device, [delete the chat](#delete-a-chat).

Axio keeps these choices for the next launch, for up to 1,024 chats in
each folder. A new chat is included once its first turn has a saved session.
Only the names you enter, pins and archive choices are kept, never unsent
text, generated titles or messages. On macOS and Linux they are private,
unencrypted files in the Axio data folder. On Windows they are encrypted
for your account. Avoid secrets in names. Axio skips some sensitive names
and says so, but cannot detect all of them.

They don't expire. Once a folder has 1,024, the next one replaces the
oldest choice for a chat that Axio can no longer find, or else for one that
is only archived. Names and pins of the other chats are never replaced. To
delete all of them for a project, choose **Settings → Names and pins…** and
**Delete**. Open chats keep theirs until you close the window.

Pinned chats are listed as soon as you open their folder. Choose **Load
saved chats** for the others. Search by a custom name or open **Archived
chats** to find a hidden chat.
Use **Older chats** and **Newer chats** to browse this folder's history
or saved search results in pages of 50. Pins from other pages can add
rows. Open and archived sessions count toward the page size and are
hidden from the saved list. If chats
move between pages, use **Refresh history** or repeat the search.
Choose a ready chat to read its redacted history and continue it. In a
long chat, use **Show earlier messages** at the top or **Show newer
messages** at the bottom. **Jump to latest** returns to the end when
several newer pages remain. Each page shows its number and the total.
Scrolling through pages leaves your draft alone. A long message that
spans pages appears as plain text with a continuation label.

Use **Find** and Return for questions and replies across pages of the
open chat. Use **Search saved** for questions or **Include saved replies**
for questions and replies across saved chats in this project. Each read checks that the saved
conversation still matches. If another writer changes the earlier
history, Axio keeps the current page. Use **Refresh saved chat** in
the command palette to read the latest saved messages and update prompt
recall. Your draft, queue and chat settings stay in place. This command
is available for a restored chat until an agent turn runs in this window.
After that, preserve your drafts and reopen the project to refresh
the saved history. Chats in use, damaged logs and
newer formats cannot be opened here. Loading history sends no prompt.

To continue in the CLI, choose **Copy ID** from the title menu and use
`axio --session ID` in the same folder. The CLI uses its own permission
settings when you resume there.

## Delete a chat

Open the chat and choose **… → Delete…**, or **Delete chat…** in Commands.
Axio looks at what the chat holds and asks first. **Keep chat** is the
default. The question names:

- its turns, pictures and saved command output,
- an unsent message and queued follow-ups, which go too,
- the files in which Axio can still undo a change of this chat. It can't
  afterwards. The files in your project stay as they are.

This can't be undone. Axio also forgets the chat's name, pin, draft and
queue copies and its place in the lists of recent and saved chats. A
picture or file version that another chat uses stays. Your provider can
still have a copy of what you sent, and so can your own backups.

Stop a chat that is at work first. If the chat changed after you were
asked, or another program uses it, nothing is deleted. If your computer
stops in the middle, the chat is either still there or gone. A chat that
is still there can have lost its name, pin, draft and queue copies. Axio
removes what is left of one that is gone the next time it starts.

A damaged chat can't be opened here. Delete it with
[`axio sessions delete ID`](../../README.md#sessions). A name, draft or
queued follow-ups that Axio Desktop keeps for a chat stay when you delete
it that way. If the chat is still open here, **Delete…** clears them.

## Queue follow-ups

While a turn runs, write the next prompt and choose **Queue**, or press
⌘Return or Ctrl+Enter, which queues while this chat works. Axio
sends it when the turn finishes, then sends the rest in order, one per
turn. This goes on while you work in another chat or project, and your
current draft stays where it is. Each message uses the model and
permission set for its chat at that moment.

The queue pauses when a turn fails, you stop it or an action is declined
or blocked. It also pauses if Axio cannot tell whether an action ran, or
if a message cannot be sent. A tool error that the agent worked past does
not pause it. Messages wait while an action needs your review, a dialog
is open or another turn is using the folder.

**Pause** or **Stop** keeps back a message that is waiting or about to
send. Choose **Send next** beside the prompt to start a paused queue, or
**Send next queued follow-up** in the command palette. The row shows
whether the queue is paused. After a pause, the next turn you send that
finishes also starts it again. If the chat has not yet asked what the
agent may do, **Send next** asks first.

The command palette also offers **Queue follow-up in this chat** while
idle. That message waits for the chat’s next turn or **Send next**. If a
turn in another chat is using the folder, it goes once the folder is free.

Keep up to eight prompts per chat, each up to 64 KiB. **Load next**
returns the first to an empty composer for editing. The rest wait until
you send that message, or queue it again to put it back in its place.
Clearing it pauses the queue.

To choose another, click the queued count or open **Review queued
follow-ups**. Search within this chat’s queue and select a message.
Return loads it into an empty composer. **Make next** (Shift+Enter)
moves it to the front and leaves your draft alone. To discard one follow-up, select **Remove…**
(⇧⌘⌫ on macOS or Ctrl+Shift+Delete elsewhere) and confirm. Axio checks
the selection again and keeps the message if it cannot update queue
recovery. Finish the queue before archiving the chat.

Queues stay in this window by default. To keep copies for this project,
choose **Settings → Follow-up recovery… → Keep follow-ups**. This choice
is separate from draft recovery. Axio updates the copy when you queue,
reorder, remove or load a message, and before it sends one. A draft
copied before queueing can remain in the previous draft snapshot until
the next successful save.

When you reopen a project, choose **Recover follow-ups…**. Each queue
returns to its saved chat when that chat opens. **Load saved chats**
shows the queued count beside each available matching chat. Settings
shows how many follow-ups are still waiting. Unsaved chats get
separate new chats. **Open in new chats** can recover pending messages
if the original saved chat is unavailable. Axio keeps the current draft.
A queue with recovered messages stays paused until you choose **Send
next**. If adding older messages would
exceed eight, make space before trying again.

Copies use the [same storage protections](#opt-in-to-project-recovery)
under `desktop/queues`. Each expires seven days after queueing. Reordering
does not extend that time. Check Settings for skipped items or save
failures. Secret detection can miss sensitive text. With both recovery
options on, Axio saves a loaded draft before removing its queue copy.
If the draft cannot be saved, the message stays in the queue. With draft
recovery off, loading removes the queue copy and keeps the text in memory.
**Turn off and delete** removes queue copies and keeps open queues.

## Check on a running turn

A chat has one state, with the same mark and word in the sidebar, in
**Activity** and in Commands. If several are true, the first in this list
shows, and a screen reader hears them all:

| State | Mark | Meaning |
| --- | --- | --- |
| **Needs you** | filled circle | An agent waits for your answer |
| **Failed**, **Errors** or **Blocked** | square | How the last turn ended, and you have not seen it |
| **Done**, **Stopped** or **Declined** | filled circle | The same for a turn with no problem to solve |
| **New** | filled circle | Something else you have not seen, such as a queued message that was not sent |
| **Can’t tell** | empty circle | Another version of Axio ran the turn, so this one cannot read it. Or Axio could not check whether the turn has ended |
| **Running** | filled circle | An agent is at work |
| **Waiting** | empty circle | The next queued message goes once the folder is free |
| **Draft** or **2 queued** | none | Your own words that are not sent |

Once you have seen how a turn ended, a finished one shows nothing. Any
other keeps its word in grey, without a mark.

Open **Activity** (⇧⌘A) from the sidebar or from Commands to see the
latest agent turn in each open, unarchived chat across this window. It is
a page in place of the chat, with one list in groups: **Needs you**,
**Can’t tell**, **Failed**, **Running**, **Waiting** and **Done**. A group
without chats is left out, except that the page always says whether
anything needs you. In each group, unread results come first and then the
newest turns. A row names the chat, its project, the time of the turn and
what else is known, never the text of a draft or a queued message.

Move with the arrow keys, Home and End, and press Return to open a chat.
You answer a question in its chat, not on the page. Press Escape or ⇧⌘A
again to close the page. The chat, its draft and the open panes are as you
left them, and the keyboard goes back to where it was. While the page is
open, ⌘Return doesn’t send the draft behind it. It only closes the page.

The sidebar shows the most urgent count, also for collapsed projects.
Press ⌥⌘A (Ctrl+Alt+A) to cycle directly through pending proposals. This
only opens a preview. Approving or declining still takes a separate action.

To search, choose **Search…** on the page or press ⌘F there. Filter by
**Running**, **Needs you**, **Unread**, **Failed** or **Queued**, or use the
Activity commands in the command palette. Running includes turns
waiting for review, but none that Axio can’t read. Failed shows chats
whose latest turn failed, was blocked or finished with errors, even after
you read the result. Stopping a turn or declining a request keeps it out
of Failed. Results are in the order of the table above.
Search for a phrase in the project name or chat title, then press Return
to open that chat. Changing filters keeps your search. These results stay
in order as statuses update. Both lists show elapsed time and what a running
turn does. After 15 seconds without an engine event they also show how
long the turn has been quiet. A quiet turn may still be working.
Press ⌥⌘U (Ctrl+Alt+U) to jump to the next unread reply, including
in a collapsed project. Returning to the chat clears its unread mark.
Stop still asks for confirmation and checks the selected turn.

The window title counts chats with unread results or pending reviews
without including names or text. A collapsed project also shows how
many unread turns failed or were blocked, and how many messages its other
chats have queued. When the window is inactive, Axio asks the desktop to
draw attention to new reviews and unread results. The signal depends on
your window manager. Switch off **Signal background reviews and replies**
in Settings to keep just the counts. Save preferences to carry that choice
to new windows.

### Get a notification when an agent needs you

The system can show a short notification while you look at another app or
another chat. Choose when in **Settings**. All three are off at first:

- **Tell me when an agent needs me**
- **Tell me when an agent fails**, which includes one that was blocked or
  finished with errors
- **Tell me when an agent is done**

Once you leave Axio while an agent works, or choose **Keep working** when
you close it, Axio offers this once at the foot of the window.

A notification says only that an agent needs you, failed or is done. It
never names a project, chat, file or command and never quotes an agent,
because it can lie on a locked screen. News from several agents within two
seconds shares one, such as “2 agents need you”. You get none for the chat
you are looking at, for a turn that somebody stopped, or twice for the same
question or turn. When Axio starts, what a turn did before that is listed in
**Activity** and not told, and what it does from then on is.

Click a notification to open its chat. If the question was answered or the
chat archived meanwhile, or the notification stands for several agents,
**Activity** opens. A click never answers a question or changes a chat. It
also ends nothing that you do in Axio: while Axio asks you something, or you
dictate, search with Find or type in a list, such as a commit message, the
click waits until you are done. If you click several, the last one counts.

On a Mac, a notification goes away once you have answered or seen what it is
about. One for several agents goes with the first of them. Closing Axio
takes away the rest as far as the system allows: macOS gets a moment to do
it, and the next start removes what an Axio that ended abruptly left behind,
unless all three are off by then.

macOS asks whether Axio may show notifications the first time you switch one
on, and never at another time. If you say no, the row reads **Blocked: open
System Settings** and choosing it takes you there. It also says so if you
answer much later or take the permission back. Allow Axio under
Notifications and come back. An app that you build yourself can count as a
new one after each build, so macOS may have to ask again. The row then reads
**Choose again to be asked**.

On Linux, notifications go to your desktop's own service over the session
bus. Axio can't take one back there, and cannot tell if no service listens.
Without a session bus the rows read **Not available**, as they do on a Mac
if Axio does not run as an app.

On Windows, Axio can't show notifications yet. You can't switch one on
there, and the rows always read **Not available**.

Axio has to be open. Nothing is shown for agents that work on after you
close it. With all three off, Axio looks at no chat for this and asks the
system nothing. It only stays ready to receive a click.

Your choice is saved at once in `desktop/notifications` in Axio's data
folder. **Clear saved preferences** switches all three off. Axio never
changes a file from a newer version, and replaces a damaged one only when
you choose again. If your choice can't be saved, the row reads **On until
Axio closes**.

## Keep agents working after you quit

Close the window or quit while agents work, and Axio lists them with their
projects and asks what to do. With more than eight it names eight and
counts the rest. Your answer covers all of them:

- **Keep working** lets each turn finish after Axio closes.
- **Stop them** ends each turn now and saves its chat.
- **Cancel** keeps Axio open and changes nothing.

Axio asks each time. If you would lose unsaved work, it asks about that
first. Open terminals always stop. With **Keep working**, Axio first reads
what your agents have written so far. If that takes longer than about a
second, it stays open and your agents go on as before. Try again in a
moment.

While Axio is closed:

- **Read only** turns run to the end.
- **Review actions** turns stop at their next proposal and wait, for as
  long as it takes. Nothing is approved because nobody answered.
- **Work without asking** turns go on changing files and running
  commands. Your deny rules and the limit on requests still apply. A
  question that was open when you closed Axio still waits for you, also
  after the next launch. Axio no longer knows about unsaved edits in your
  open files, so save them first. If a turn changes a file that has a
  recovery copy, the file on disk and the copy both stay, and opening the
  copy shows the conflict.
- Queued messages are not sent.
- Nothing appears on screen, not even a
  [notification](#get-a-notification-when-an-agent-needs-you), and Axio
  does not keep the computer awake.

The next launch opens **Activity** with every turn that went on or ended
meanwhile: finished, waiting for your answer, stopped, or cut off. If the
chat on screen already asks you something, Axio leaves it there and only
says what happened. The list includes a turn that ended while Axio was
still asking you. A turn that was cut off during an action says that it may
have partly run. Axio never runs it again by itself. Choose a turn to open
its project and chat. Earlier messages in that chat appear once the turn
ends.

If Axio crashes or is forced to quit, nobody has chosen what happens next.
A turn that works without asking then finishes its reply and waits before
its next change. The next launch says so. Choose **Go on without asking**
or **Stop** in its chat. Going on counts from the next question. One that
already waits comes to the front and still needs your answer.

Logging out or restarting the computer ends every turn, including one
you left working. If the system ends Axio without giving it time to ask,
its agents stop too. The next launch lists them.

In a terminal, `axio runs` lists these turns and `axio runs stop ID`
stops one, whether or not Axio is open. You answer questions only here.

On Windows this passes the automated tests, but nobody has tried it by
hand yet. There an agent can end with Axio if the program that started
Axio ends its children too, and one that ends with a log-out may not save
its result. Stop your agents before you quit if their work matters.

After an update, a turn that is still working stays on the version that
started it. If the new version cannot read it, Axio says so and can only
stop it.

Sometimes Axio cannot check whether a turn from an earlier window has
ended, for example after its files were moved or copied. It then keeps
looking, deletes nothing and does not say that the turn ended. You can
still stop the turn or quit. A few seconds after you stop it, the chat says
**May still be working**. Check the project before you send another
message. The next launch lists the turn again.

Each turn keeps its prompt, events and answers in `runs` under the Axio
data folder until Axio has shown the result. On macOS and Linux only your
account can open it. Axio does not check that on Windows. It is
**unencrypted text**. File tools cannot reach it. A command
you allowed could, and so approve a later action without you.

## Review this turn

After an approved file edit, choose **Review this turn** below the latest
reply or in Commands. The preview shows the net changes from that turn’s
file tools, including new files. It works outside Git too. Inspect the
diff, then choose **Undo file edits…** to see which files Axio will restore
or delete. Cancel leaves them alone. A confirmed undo writes to disk.
It leaves folders, staged changes and command effects alone.

The preview belongs to the latest turn in the open chat. Starting another
turn clears the shortcut. Saved chats opened from history have no undo
button. The preview needs a complete saved record and readable versions
of the files. It accepts up to 32 files, 32 KiB of visible paths and diffs
and a 32 MiB session log. It can show file contents, so review privately.

Save or resolve edits to the same files before undoing. **Refresh**
checks the files again. Axio refuses the group if a file has changed,
a recorded command touched it, a command scan was incomplete, or the
session changed. Each restore is atomic for one file. A disk error or
a concurrent write after the last check can leave a partial result.
Check the files before continuing if Axio cannot verify the outcome.

After a turn writes a file, **Review all changes** in its reply opens a
fresh comparison of all saved files, new ones included, with HEAD. This
can include edits from other sources. The link expires when another turn
starts in that chat.

## Terminal and shortcuts

**Terminal** starts your own shell in the project folder on macOS and
Linux, and cmd.exe on Windows. Commands
run with your user permissions and can change files and access the network.

On macOS and Linux it is a normal interactive login shell. It loads your
startup files, so your prompt, aliases and tools work, and it saves
command history the way you set it up. Startup files run as programs and
can set any variable, including API keys, in that shell. Axio itself
passes on only your user name, home folder, language, temporary folder,
the locations of your shell settings and your SSH agent. With the agent,
`git push` over SSH works as it does in other terminals, and any program
you run there can use the keys the agent holds. API keys, display
variables and everything else in the app's environment stay out. The
bundled `axio` starts first on PATH, but your startup files can put
another copy ahead of it.

For a clean shell, turn off **Load shell startup files in the terminal**
in Settings. New terminals then use zsh with `-f` on macOS or Bash with
`--noprofile --norc` on Linux, a plain prompt, no saved history, no SSH
agent and a short fixed PATH with the bundled `axio` first. Use this if a startup
file stops the shell from opening. Save preferences to keep the choice
for new windows. Shells that are already open do not change.

On Windows the shell also gets a minimal environment, and `/D` disables
AutoRun. Hiding or expanding the pane keeps the shell alive.

Use **+** or **New terminal** in Commands to open up to four shells
per project. Choose a numbered tab or **Switch to terminal** in
Commands. Each shell keeps its own output, scroll position and
selection. Switching leaves jobs running in the other tabs. The
down arrow hides the panel. The **×** next to the tabs closes only
the current shell and asks first if it is running. **Restart** replaces
an exited shell. Closing a project or quitting stops its shells.
Terminal sessions are never restored on startup.

Choose **Rename terminal** in Commands for a short tab name such as
“Server”. Clear the field and press Return to restore the number.
Names survive a shell restart and disappear when you close the tab.

To watch a server while running tests, choose **Split terminal** in
Commands to start a second shell. To use an existing shell instead,
search Commands for **Show terminal** and choose the other tab. Click
inside a pane or choose **Focus other terminal pane** to switch input.
Only the selected shell receives keys, pasted text and **Interrupt**.
Scroll either pane without changing focus. Find shows a snapshot of
the selected shell. Return to the live view to see both again.

If the window gets too narrow, only the selected shell is visible.
Widen the window or hide the sidebar to see both. **Unsplit terminal**
keeps both tabs running. Opening a new tab or switching to a third
one also leaves the split view. Closing a pane selects its partner.

Composed text stays in the terminal input preview until committed.
Moving focus away cancels the composition. At a Unix shell prompt,
Ctrl or Alt with ← or → moves by word. In a foreground program,
Alt+Enter sends a modified Return. Programs that request the extended
keyboard protocol on Unix can also distinguish Shift+Enter. At a shell
prompt both shortcuts can submit a command. Windows passes AltGr text
through instead of using it as an app shortcut.
On Windows, Axio queues early keystrokes until the first command prompt
appears. Type the setup command yourself because the console cannot
prove that the shell is idle later. Stopping a Windows agent terminates the
specific child process and may leave a partial session.

Drag the terminal’s top edge or press ⌥⌘↑ or ⌥⌘↓ to change its
height. Double-click the edge to reset it. Drag over text to select it,
or double-click a word. ⌘C copies the selection, even after you scroll
away or new output moves it into history. With nothing selected, ⌘C
copies the visible screen. If the selection changes, leaves history or
is lost on resize, Copy leaves the clipboard alone. Select text again or
click once to return to copying the screen. For a stable snapshot, press
⌘F in the terminal or click **Find**. In a narrow pane, look for
the magnifying glass beside **Interrupt**. The snapshot includes scrollback
and joins wrapped rows. ⌘A in the grid selects the entire snapshot.
The shell keeps running. The live terminal exposes the visible screen
as its accessibility value. Use **Refresh** for newer snapshot output, or press
Escape to return to the live shell. ⇧Page Up and ⇧Page Down scroll a
page. ⌘↑ and ⌘↓ jump to the oldest retained row and back to the prompt.

### Open a location from terminal output

In the live terminal, hold ⌘ on macOS or Ctrl on Windows and Linux
and point at `src/main.rs:12:4`. A hand cursor marks a recognized
location. Click to open line 12, column 4. Release the modifier or
drag away before releasing the button to cancel. Axio checks the
project path and line when you click.

The location must lead the line, optionally after `--> `. Soft wraps
can span several visible rows. If the output changes, a resize may
have cut off part of a path, or the line extends outside the view,
select the exact location yourself. Direct clicks are unavailable
on the alternate screen used by full-screen terminal programs.

Drag across a location and choose **Open location**
in the terminal header. In a narrow pane, use the location icon. The
shortcut is **⇧⌘K** on macOS or **Ctrl+Shift+K** on Windows and Linux.
You can also use terminal Find to select a location and press the
shortcut. Use [Back and Forward](#browse-files) to retrace the jump.

Select a path with a line number and an optional column. Axio understands
`file:12`, `file:12:4`, `file(12,4)` and `file#L12`. You can select a
whole line like `src/main.rs:12:4: error: missing argument` or
`--> src/main.rs:12:4`. Only the leading location is used. If a tool
prints a match count as `file:count`, Axio reads it as a line number.

Relative paths start at the **project folder**, even after you change
directories in the shell. Absolute paths must point inside that project.
Axio uses the current editor text, including unsaved edits. Lines and
columns start at one and each composed character counts as one column.
Some tools count bytes instead. If the column is outside the line, select
just the path and line number. An unavailable location leaves your file
and terminal search open. Opening a location never runs the selected text.

### Add terminal output to a draft

Select the lines you want to ask about and choose **Add to draft** in
the terminal header. In a narrow pane, use the chat bubble. You can also
press **⇧⌘J** on macOS or **Ctrl+Shift+J** on Windows and Linux. To do
this entirely from the keyboard, open Find in the terminal, choose the
match you want and press the shortcut. A snapshot uses only its own
selection, even if the shell has printed new output. If Find shows no
matches, change the query or clear it before adding text.

Axio appends the selection under **Terminal output**, returns to the
prompt and leaves the shell open. Undo removes the addition in one step.
Adding output never falls back to the screen, uses the clipboard or
submits the draft. The whole prompt must fit in 64 KiB. If a selection
is lost, select the text again.

Check the draft before sending. Axio screens the selected text and the
surrounding lines for likely credentials and hidden characters. This can
miss secrets or refuse harmless output. The excerpt follows the same
[recovery settings](#keep-a-draft-across-restarts) as the rest of the draft.

### Shortcuts

| Action | Shortcut |
| --- | --- |
| Open a project | ⌘O |
| Quick Open or search commands | ⌘P or ⇧⌘P |
| Switch back to the previous open tab | ⌘P then Return |
| Go to a line and optional column | ⇧⌘O |
| Go to a symbol in the open file | ⌘R (Ctrl+R on Windows and Linux) |
| Go back or forward in the editor | ⌘[ or ⌘] (Alt+← or Alt+→ on Windows and Linux) |
| Next or previous project result | F4 or Shift+F4 |
| Jump to the latest reply | ⇧⌘L |
| Recall older or newer prompts from an empty draft | ↑ or ↓ |
| Start a new chat or search chats | ⌘N or ⌘K |
| Focus the prompt or the open file | ⌘L or ⇧⌘E |
| Move to the next or previous control | Tab or ⇧Tab |
| Browse projects, chats or files | ↑, ↓, Home or End, then Return |
| Make text larger, smaller or return to 100% | ⌘+ or ⌘=, ⌘−, ⌘0 |
| Follow the link selected in the conversation | Return |
| Move to the next or previous region | ⌃Tab or ⌃⇧Tab |
| Close the open pane, or the window | ⌘W or ⇧⌘W |
| Toggle Files or Changes | ⌘1 or ⌘2 |
| Switch Git worktrees | ⇧⌘X or Ctrl+Shift+X |
| Send a prompt, or queue it while this chat works | ⌘Return |
| Open or close Activity | ⇧⌘A |
| Visit the next chat that needs you | ⌥⌘A |
| Visit the next unread reply | ⌥⌘U |
| Open Settings | ⌘, |
| Create a file | ⌥⌘N |
| Switch to the previous or next file | ⇧⌘[ or ⇧⌘] |
| Close or reopen a file | ⌥⌘W or ⇧⌘T |
| Find in a file, review, conversation or terminal | ⌘F |
| Use selected file or review text for Find | ⌘E |
| Find in project | ⇧⌘F |
| Preview replacements in project results | ⌥⌘F |
| Review replacements, then apply | ⌘Return, then Return |
| Find and replace in the editor | ⌥⌘F |
| Indent or outdent selected lines | Tab or ⇧Tab |
| [Move lines up or down](#edit-whole-lines) | ⌃⌘↑ or ⌃⌘↓ on macOS, Alt+↑ or Alt+↓ on Windows and Linux |
| Duplicate lines | ⌘D |
| Toggle line comment | ⌘/ |
| Next or previous match | ⌘G or ⇧⌘G |
| Ask to stop this chat’s turn | ⌘. |
| Insert a file path in a project prompt | ⇧⌘M or Ctrl+Shift+M |
| Show or hide the terminal | ⌘J |
| Add selected terminal output to the draft | ⇧⌘J or Ctrl+Shift+J |
| Open selected terminal location in the editor | ⇧⌘K or Ctrl+Shift+K |
| Interrupt a command or exit an idle shell | Ctrl+C or Ctrl+D |
| Copy the selection or visible terminal screen, or paste plain text | ⌘C or ⌘V |
| Save or save a separate copy | ⌘S or ⇧⌘S |
| Save all edited project files | ⌥⌘S |
| Undo or redo in the focused editor | ⌘Z or ⇧⌘Z |
| Toggle edit review or reload from disk | ⇧⌘D or ⇧⌘R |
| Toggle the sidebar or adjust its width | ⌘B or ⌥⌘← / ⌥⌘→ |

Every control can be reached and used without a pointer. Tab follows
reading order through the sidebar, header, conversation, prompt, side
pane and terminal, and Return or Space activates the focused control.
A light ring marks it. Tab indents in a file you are editing and goes to
the shell in the terminal, so use ⌃Tab to leave either. The regions are
the sidebar, chat, side pane and terminal. ⌘W hides the terminal when
it has the keyboard, then the side pane, then a terminal that is still
open, and only then the window. When the side pane fills a narrow
workspace, hiding the terminal returns keyboard focus to that pane.
With no file open, ⇧⌘E opens **Files**.

Some buttons go away when you use them, such as **Refresh** while it
compares. The keyboard then moves to the open file, or to the prompt if
no file is showing, so shortcuts keep working. It stays where it is while
the control you used is still there.

⌘S saves the file in the editor. An edited file is also saved while
Changes, Files or the chat covers it, and a message names it. Without
unsaved edits there, ⌘S offers to save your prompt as a new file.

On Linux, confirmations open with the safe choice focused. Tab and
Shift+Tab move between choices. Enter or Space picks the focused one.
Escape cancels and returns to the previous control. Read long details
with the arrow keys, Page Up, Page Down, Home and End.

Errors stay in a red strip below the workspace, above any open
terminal, until you choose **Dismiss**. VoiceOver announces them. A short
window can show a status message beside the error. Scroll either message
to read it in full. The status message clears at your next action.

Use **Restart** after shell exit. Refresh **Files** to see new files.
Multiline paste and tabs require bracketed paste support. The terminal
converts CRLF to line breaks and rejects lone carriage returns, escape
codes and other control characters. Finish composing text before pasting.
The terminal keeps
2,000 scrollback rows. Resizing can truncate earlier lines. Terminal programs
cannot receive mouse events. Detached processes and
jobs that ignore hangup may survive closing the window.

## Limits

- Each chat displays up to 100 new turns, with a 4 MiB limit per message
  or event. A longer event ends the turn as **Event too long**. A chat
  lists up to 128 tool steps per turn with up to 2,000 lines and 64 KB
  of output each. Failure details read the first 16 KiB of the engine's
  error output. Each page of saved history displays up
  to 200 parts and 128 KiB of text. The CLI still reads the log for each
  page. A read taking over 20 seconds times out. To keep drafts across
  restarts, save copies, opt in to project recovery or choose to open
  where you left off.
- Replies show images as links and never load them. Nested lists stop
  indenting after seven levels.
- Files shows up to 500 entries per folder, 32 expanded folders and
  2,000 tree rows per project. It inspects up to 20,000 names per folder
  and skips hidden paths and symbolic links. **Partial list** marks a
  limit or a folder that could not be refreshed. Collapse other folders
  to make room or try Quick Open. The editor handles UTF-8 text up to 1 MiB
  and refuses files with multiple hard links. Disk operations can pause
  the UI.
- Each file and each chat draft keeps its own undo history while the
  window is open, for the 64 most recent files and the 64 most recent
  drafts. Reloading a file from disk or sending a draft starts a new
  history.
- For very large changes, draft and Git comparisons use a faster
  alignment that can group nearby insertions and removals together.
- Save checks for external changes before replacing a file. If it detects
  a conflict, use **Save copy** before **Reload**. A simultaneous write
  can still race the replacement. Mode bits are preserved, extended
  attributes and custom ACLs are not. Use disposable projects for evaluation.

## Check the build

Run `./apps/desktop/check.sh` from the repository root after fetching dependencies.
It runs formatting, Clippy, builds
and tests, also with the voice controls. macOS also verifies the
development signature and the licences of the app's dependencies, and
runs the portable text and voice tests in a second round. Linux and
Windows test that interface themselves, so `--shipped` leaves the round
out. The tests use real local shells
and a scripted provider with isolated settings.
They need no sign-in or live call.

Every form of the command builds in `apps/desktop/target`, like `build.sh`, and
keeps it. The next run compiles only what changed, not the dependencies and
the speech engine again. This also replaces the app there, and the window
trials leave a variant for tests in its place, so run `./apps/desktop/build.sh`
before you open it. Run one check at a time in a checkout. A build folder
outside the checkout is refused, for the reason that the
[local checks](../../CONTRIBUTING.md#local-checks) give. Only GitHub's jobs use
one. The folder takes gigabytes: run `cargo clean` in `apps/desktop` when the
work is handed off.

This command also lints the code of the window trials, since `--window`
and `--voice-window` only build and run it. On Linux and Windows the
voice trial is linted with `--voice-local`. Every call that covers the
[dictation crate](dictation/src/lib.rs) selects the whole workspace,
because Cargo would otherwise build the speech engine twice.

Run `./apps/desktop/check.sh --window` in a graphical session for editor
interaction tests. [One script](tests/window/trials.py) starts the app
for each and fails unless it says that the trial passed. Name one or more
to run only those, as in `./apps/desktop/check.sh --window agents history`. A
wrong name lists the right ones. They dispatch
keyboard and pointer events to hidden GPUI windows with disposable
projects. The navigation test runs with
the portable editor and, on macOS, also with AppKit text views. It
checks early Return, cancellation, stale clicks, page keys, typing as
Find opens, replacing the selected occurrence and undoing that change.
Both editors receive synthetic file drops into a selected draft. The
trial checks path order, Undo, a refused group and a later draft edit.
It also checks scrolling and selecting words across chat and project
switches, inserted tool steps, streaming replies and Find jumps.
It clicks buttons that go away, such as **Refresh**, **Combine separate
edits** and **Hide sidebar**, and saves by shortcut after each. It checks
that a refresh never takes the keyboard from the prompt, the terminal, a
picker or a button that is still there.
It signs in to ChatGPT with a made-up tool in place of the browser: called
off, declined, approved and still open when the app ends.
The trial switches between two disposable worktrees, checks separate
drafts and edits, compares with a local branch and rejects stale choices.
It walks the chats of a project and its worktree by keyboard, folds their
heading and starts chats in both folders. The portable trial then closes
all of them after one question.
It also reviews a past commit, checks that Git writes are unavailable
and measures the History controls in a narrow split at two text sizes.
The portable trial cancels and confirms creation from the selected
branch, and checks which committed files appear. It opens four terminals,
checks naming, pane focus, marked input, independent scrolling and
zoom, observes a background exit, restarts a tab and checks that old
controls cannot act on its replacement. The portable window also checks confirm
and cancel for opening a worktree and closing a running shell. It
removes Git's records of two worktrees whose folders are gone, one of
them with staged work, and checks that Return and a folder that comes
back each keep the record. It also removes a worktree with work of its
own, and checks that Return, an unsent message, a late file and a project
that cannot close each keep the folder. A folder of the trial stands in
for the Trash. It puts a removed folder back and checks that Axio says
how it becomes a worktree again. Where Axio removes nothing, as on
Windows, it checks that Axio says so instead. It sets up new worktrees
with a copied file and a command, and checks that a prompt waits for
both, stays after a failure, a cancel, a switch of the branch and an
agent that can't start, and never pulls you back from another chat. It
also checks that the list marks a set-up that did not finish.
In a disposable terminal, the trial exercises the shortcut and clicks
the rendered buttons to add live and snapshot selections. It verifies
focus and Undo, then checks refusals for unsafe and stale selections.
The portable suite checks two separate
edits in review, returns to the draft and undoes them. It searches
changed lines, undoes a patch insertion, filters Activity, visits an unread reply,
switches between two scripted reviews, rejects a stale decision, declines
both edits and checks the original files. A follow-up waits through a
pending review and a declined edit until manually loaded. Two more send
themselves in order while another chat is open, without changing either
draft. A refused action pauses a queue until **Send next**. The trial also
checks queue ordering, stale selection, the read-only shortcuts list,
Settings focus and all changes after a simulated write. It changes text size
with a selection, a filtered list and a running shell. On Unix it compares
the shell’s reported dimensions with the visible grid and verifies a
composed input reaches the shell once. A quit and reopen test checks that
the last edit survives in recovery without writing the file. A separate process
checks that recovery waits for a choice, restores the layout and drafts,
then browses 100 chats and more than 100 files. It checks pointer
and keyboard folder navigation, Quick Open, refresh during a collapse
and a removed row. It switches between open tabs, preserves a manual
selection during a scan, steps through project results, discards stale
clicks and checks search isolation across projects. It follows jumps
back and forward, checks undo after returning to a selection and clicks
the line and column control at 150% text size. Both editors test
symbol jumps by mouse and keyboard, stale choices after an edit
or tab switch, selection history and Undo. The trial checks the toolbar
in a narrow pane, searches a Unicode selection and changes a file
while typing, reviewing and switching tabs. On Unix delayed shell
commands create a file and update an open file while the terminal
keeps focus. Each process must finish all its assertions and emit its
completion marker for the window check to pass. The editor trial saves
two files by shortcut, changes wrapping and text size between tabs and
reopens a closed tab. Both text renderers combine alternating edits,
check a Unicode selection across Undo and Redo and protect a newer
disk edit before saving. The project replacement trial checks file
selection, stale confirmations, changes to a background tab, UTF-8
signatures and undo across several open tabs without saving. The
editor trial also checks a combined edit,
a background save, a refresh and recovery. It checks keyboard focus
after Save and Replace all, rejects stale close decisions and repeats
36 save or discard cycles
with a separate chat draft. The interaction trial exercises the Linux
confirmation view on each platform. It checks keyboard and pointer
input, focus restoration, scrolling and cancellation. It deletes a file
during project and workspace decisions and checks that a second
confirmation can proceed once the warning covers the missing file.
It also checks terminal selection during small trackpad movements and measures the
controls in a 470-pixel-high window at three text sizes.
The native macOS Quit test uses a disposable
window that first refuses and then accepts a system quit request.
Another process sends made-up pictures in two chats and deletes both, by
way of a kept chat, a turn at work and a chat that another program uses. It
then searches everything Axio saved for what the first one held.
Two launches without project arguments test recent
projects, recovery, delayed chat loading, file focus and forgotten shortcuts.
Another process pages through 53 sessions made with the bundled CLI,
searches and opens an older chat, then pins, names and archives chats.
A subsequent process checks these choices after restart, resets a name,
leaves the archive during a restore, reopens a chat and deletes the
settings. It also follows message links, searches for a question on a
different page, checks recall and discards a late page after switching
chats. Return and ⇧Return visit matches across pages, skip hidden link
addresses and count a new reply once. The trial changes the query during
a search, checks cancellation and compares all session logs byte for byte.
Six launches in a row quit and start the app with two projects. They
check the choice, the order, the open saved chat, tabs, file edits and
drafts, then end one process without closing it, remove a folder, start a
second copy, start with a folder and delete the copies.
Another lets an agent write while Changes is open, reads three edits in a
file of 3,000 lines, stages and commits them, and checks the reason shown
for a file with a line that is too long.
Six more leave agents at work. They cancel the question, keep two agents
working while both programs are replaced, end the app in the middle of a
turn, stop an agent and let the platform end the app. The script checks
between launches which files the agents made.
On macOS and Linux another trial starts the app with only the system
folders on PATH, sends a prompt whose command needs a tool that a
disposable startup file adds, then opens a terminal with and without
startup files.
The trial also verifies that a saved reply appears only when requested,
that opening it selects the right page and that closing the search
clears the excerpt.
On macOS the trial requests its own accessibility tree to check Send,
list positions, folder depth and expansion, and terminal text. It leaves
the system clipboard alone and uses in-memory paste text. On Linux
without a desktop,
use `xvfb-run -a ./apps/desktop/check.sh --window` with Xvfb, xauth, fonts and
a Vulkan driver such as Mesa's software renderer. On macOS this command
exercises the Rust views separately from the regular AppKit checks.

Another trial dictates. It asks for the speech model, receives a made-up
one of four bytes, holds the key with made-up sound and scripted words
and removes the model again. It uses no microphone and no network.

Run `./apps/desktop/check.sh --voice-window` in a graphical session to run
[the voice trials](tests/window/voice_trials.py). They test switching
between the agent and local voice controls and saving voice preferences
in a hidden window. The trial uses synthetic component
paths, checks that an ordinary sample conversation offers no interruption
switch, closes the setup dialog and changes playback settings without
starting audio.

Use `./apps/desktop/check.sh --voice-local` to also build and check the trial,
including portable input, cancellation and audio format checks. On macOS
this also tests recognition of generated audio, a local follow-up, rejection
of synthesized reply fragments, an interruption at speaking speed and
synthesis into memory. These need English speech recognition, and the
follow-up also needs the on-device model. A trial that lacks one prints
`Skipped`, the other checks still run, and the command fails at the end.

For just the Swift speech and conversation checks, run
`./apps/desktop/check.sh --speech`. The overlap test plays a zero-volume
reply, feeds generated speech at its original speed and checks when
the synthesizer pauses and when recognition confirms the interruption.
It repeats with 100 ms input batches and a 24 ms polling interval.
These checks exclude the physical audio route and its echo cancellation.
No test requires microphone access. The CLI's separate `just check` stays independent of the macOS toolchain.
