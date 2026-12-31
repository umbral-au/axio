# Axio Desktop

Ask about your project, review proposed edits and run checks in one window.
This experimental source build includes the Axio CLI from the same checkout.
It leaves installed commands alone. There is also a
[Mac app to download](../../README.md#axio-desktop-on-a-mac). Its version,
`0.1.0-alpha.3`, has no [spoken replies, voice
conversations](docs/voice.md#local-voice-in-the-regular-app) or sample project, and it
can't [remove a worktree](docs/worktrees.md#remove-a-worktree) or [set up new
ones](docs/worktrees.md#set-up-new-worktrees). In its message box Return makes a new
line, and [Return sends](docs/chats.md#choose-what-return-does) only from
`0.1.0-alpha.4` on. This guide describes the newest source, which can have more.

| To try | Start here |
| --- | --- |
| Edit files, review changes or ask an agent | [Build the regular app](#build-and-open). Choose whether an agent only reads, asks before each action or works without asking. |
| Speak instead of typing | [Hold a key to dictate](docs/voice.md#hold-a-key-to-dictate). Every build from this source can do it, on your device and without an account. |
| Talk to a local model | [Build with voice](docs/voice.md#local-voice-in-the-regular-app) or use a separate trial with generated speech on [macOS](docs/voice.md#macos-local-voice-trial) or [Windows and Linux](docs/voice.md#windows-and-linux-local-voice-trial). |

## Desktop guide

| To work with | Read |
| --- | --- |
| A project | [Open projects and recover drafts](docs/recovery.md), [switch and manage worktrees](docs/worktrees.md) |
| Files | [Browse and edit](docs/editor.md), [find and replace](docs/search.md) |
| An agent | [Ask a question and read the reply](docs/chats.md), [queue follow-ups](docs/queues.md) |
| Running turns | [Check progress and leave agents working](docs/agent-turns.md), [choose notifications](docs/notifications.md) |
| Git | [Review changes, commit and open a pull request](docs/changes.md) |
| The shell | [Use the terminal and shortcuts](docs/terminal.md) |
| Speech | [Dictate a prompt or have a conversation](docs/voice.md) |
| Preferences | [Use the keyboard, change settings and sign in](docs/settings.md) |
| A development build | [Review the interface, package the app and check the build](docs/building.md) |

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
