# Desktop development

Start with [Build and open](../README.md#build-and-open) for the tools each system needs.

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
  alone and the sidebar lists only sessions from that folder.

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
[release workflows](../../../docs/alpha.md) around the `axio` that `AXIO_ENGINE`
names, with the [licences](../../../docs/alpha.md#licences) of the software
inside. Its signature is local too, so it is not a release.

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
[local checks](../../../CONTRIBUTING.md#local-checks) give. Only GitHub's jobs use
one. The folder takes gigabytes: run `cargo clean` in `apps/desktop` when the
work is handed off.

This command also lints the code of the window trials, since `--window`
and `--voice-window` only build and run it. On Linux and Windows the
voice trial is linted with `--voice-local`. Every call that covers the
[dictation crate](../dictation/src/lib.rs) selects the whole workspace,
because Cargo would otherwise build the speech engine twice.

Run `./apps/desktop/check.sh --window` in a graphical session for editor
interaction tests. [One script](../tests/window/trials.py) starts the app
for each and fails unless it says that the trial passed. If the app times
out, the log shows its output so far. The other trials still run after a
failure, up to three, and the last line names each one, the first one
first. Later ones can fail because of it, since they share folders. The
navigation trial prints the elapsed time as each step begins. Name one or more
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
Another trial takes the control with the keyboard away: with the sidebar,
behind a list or a question, in Changes and above a file. Then it presses
Return over a shell with an unsent line and over an open file. It also
clicks buttons that go away while somebody writes, and types on.
A made-up agent asks to run a command and asks a question with choices.
The trial presses the buttons too early, right after they moved, with
a press from before the window was away, with one that began beside them
and with a key and the mouse at once, and expects no answer. The keys after
a press that was no answer when it began must not answer, send, save or run
anything either. On macOS it also moves the buttons beside AppKit text views.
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
[the voice trials](../tests/window/voice_trials.py). They test switching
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
On Linux and Windows `--part plain` and `--part voice` run its two halves
one by one: the second has only the tests that local voice adds or changes,
which `voice_tests` in the script names. The first and
`--shipped` build no app there, since no test starts it and GitHub builds
and opens it beside them.

For just the Swift speech and conversation checks, run
`./apps/desktop/check.sh --speech`. The overlap test plays a zero-volume
reply, feeds generated speech at its original speed and checks when
the synthesizer pauses and when recognition confirms the interruption.
It repeats with 100 ms input batches and a 24 ms polling interval.
These checks exclude the physical audio route and its echo cancellation.
No test requires microphone access. The CLI's separate `just check` stays independent of the macOS toolchain.
