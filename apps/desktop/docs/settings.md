# Settings and accounts

For the full list of key bindings, see [Shortcuts](terminal.md#shortcuts).

## Navigate from the keyboard

Press ⇧⌘P to search common workspace commands. Use ↑ and ↓ to select
a result, Return to open it or Escape to go back. Tab and ⇧Tab also
step through the results. Page Up and Page Down move by a page and
stop at either end of the list. Shortcut hints appear next to the commands.
A click that brings Axio back from another app only shows the window.
Click a result once more to run it.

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

## Sign in with ChatGPT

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
terminal](../../../README.md#sign-in-with-chatgpt) before you sign in. Desktop and
the `axio` command share the sign-in if they use the same data folder.

## Save a provider's key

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

## Find your developer tools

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
