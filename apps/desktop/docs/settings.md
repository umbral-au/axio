# Settings and accounts

For the full list of key bindings, see [Shortcuts](terminal.md#shortcuts).

## Navigate from the keyboard

Press ⇧⌘P on Mac or Ctrl+Shift+P on Windows and Linux to open **Commands**.
The first row is **Open project…** on the scratchpad and **New chat**
in a project. Type to search all commands, including those beyond the first
80 results. With no matches, Escape takes you back. Fields where you
write a name or a message show what Return does, such as **Rename**
or **Review staged files**. Use ↑ and ↓ to select a result, Return to run it or Escape to
go back. Tab and ⇧Tab also
step through the results. Page Up and Page Down move by a page and
stop at either end of the list. Shortcut hints appear next to the commands.

The list shows what you can do when you open it. For example, **Save all files**
appears when you have unsaved edits and **Actual size (100%)** appears
when you change the text size. A shortcut still works when its row is
hidden. Older names such as “Toggle sidebar” still find the new row.
Commands can select an action that sends, deletes or removes something
when you type at least two letters from the start of its name. For **Delete
names and pins…**, typing the whole word “names” or “pins” also works.
If no result is selected, press ↓ to choose one before pressing Return.

A click on a result that brings Axio back from another app only shows the
window. Click it once more to run it. A result that stops something, such as
**Stop pull request work**, runs at once. While a turn runs, choose
**Stop turn…** to see the same question as the menu. Escape cancels.

The row that Return takes is clearly lit. The one under the pointer is
only a little brighter than the others.

Over Settings and Activity a list leaves the page where it was, dimmed.
Until you close the list, nothing in the page answers to a click, the
wheel, a key or a screen reader. Then you are back at the same place.

## Find a setting

Press ⌘, on Mac or Ctrl+, on Windows and Linux. Type in the search field
to look across every section. Press ↓ or Return to focus the first match,
then Return or Space to use the focused setting. ⌘F or Ctrl+F brings you
back to search. In **Commands**, text size, **Show sidebar** and **Hide sidebar**
take effect immediately. **Wrap editor lines** changes wrapping directly
when the editor is visible. Otherwise it takes you to the setting in **Look**.
**Reset window layout** restores the default pane sizes,
sidebar and text size immediately. Start your search with “reset” to select
it by default. **Reset settings…** takes you to Settings.
Keyboard shortcuts, worktree setup, recovery, names and
pins open there too. Other settings take you to their row.

A row shows what a press on it does. A switch goes on or off. An arrow
opens a list, a page or a question. A value without an arrow changes to
the next one. **Text size**, **Sidebar width** and **Terminal height** have
minus and plus beside their value. The way back, such as **Back to 100%**,
is there only while there is something to go back to. Tab goes from one of
these buttons to the next, and ↑ and ↓ go to another row. In Commands each
step is a row of its own, such as **Larger text**. Quick clicks on minus or
plus go on with the same step, even if larger text moves the button.

Return in the search goes to what you searched for. If that has nothing to
do now, such as **Actual size** at 100%, you stay in the search.

Return changes nothing in the first 700 milliseconds after it took you to
a row, so pressing it twice is safe. The same goes for Return and Space
right after a list or question above Settings closes or you come back to
the window, and for a key you were already holding. A press that begins
too early never counts. A click that only brings the window to the front
changes nothing either.
A button that can't go further is grey and stays in its place, such as
plus at 150%.

Use Tab to reach the sections, ↑ and ↓ to move and Return to choose.
In a narrow window the sections sit above the rows. Changing line wrapping
or a voice switch keeps your search and shows the new value. Escape closes
a list above Settings first, then returns you to the same chat, draft and
place in the conversation. If the Send shortcut closes Settings or
Activity, release it and wait 700 milliseconds before sending. Axio says
so if you press it sooner.

A row can open a list or a question above Settings. Once you choose or
cancel, you are back on that row and see its value. If the row is gone by
then, the keyboard is in the search field. Only **Resume** leaves
Settings, as it shows the project. After **Forget**, the row for the next
project moves up to the same place. For 700 milliseconds no key and no
click counts there, so a second quick press forgets nothing else, also if
you go through the search field. The list of models takes a moment to
open. It doesn't open any more if you leave Settings, press ⌘F or Ctrl+F
or go to another chat meanwhile. Opening Settings again doesn't bring it
back.

Settings opens at the first section that has something to choose. Without
an open project that isn't **Chat**, which then only says what is missing
and offers **Open project**.

- **Chat** shows which chat the model, reasoning, permissions and web
  search apply to. You can change them between turns.
- **Look** has text size, line wrapping and the window layout.
- **Notifications** has background signals and system notifications.
- **Voice** has dictation and, in voice builds, spoken replies.
- **Projects** has recovery, names and pins, new worktree setup and
  remembered projects. Check the project name above the rows.
- **Terminal** has startup files on Mac and Linux and height controls
  while a terminal is open.
- **Sign-in and keys** opens the account and provider dialogs below.
  Choose **Check…** to see the current status in the dialog. Opening
  Settings alone does not read your keys.
- **General** has keyboard shortcuts, what Return does in the message
  box, the choice to reopen projects and chats on launch and
  **Reset settings…**.

## What Axio keeps

Axio keeps each choice as you make it, wherever you make it, and uses it
the next time it starts. That is so for text size, the sidebar, pane
sizes, line wrapping, what Return does in the message box, background
signals, terminal startup files and dictation. Voice builds also keep
mute, reply length and whether to wait through playback. An edge that you
drag counts once you let go. A window that is already open doesn't change
because of another one. If you change the same setting in both, the last
choice stays.

Until your first choice, a project with a saved layout still brings its
own text size, sidebar and pane sizes back. From then on your choices
count in every project. When Axio shows the sidebar by itself, such as
when you open a project, that is no choice of yours.

If Axio can't read or write its data folder, it names each setting that it
couldn't keep. Your choice then counts until you close Axio. Axio doesn't
write it later by itself, because you may have chosen something else in
another window since. Choose it again to keep it. Axio never changes
settings that a newer version saved in another format. If only one value
is unknown, Axio says at the start what it uses instead and leaves the
value as it is until you choose again.

**Reset settings…** in **General** asks first. It takes the choices above
back to their defaults, also in the open window, and forgets the last
model and when to notify you. Chats, drafts, keys, sign-ins, dictation
words, names and pins stay.

The Save button of 0.1.0-alpha.3 and earlier writes all of these at once
and drops what it doesn't know, such as what Return does.

Open **Keyboard shortcuts** from General, Commands or the macOS Help menu.
Search by action, key or where the shortcut works. Try “terminal find” or
“save all”. This guide shows bindings for the current build. Return never
runs a command here. Escape restores focus.

Use ⌘+ or ⌘− to change text size from 85% to 150%. ⌘= also zooms
in. ⌘0 returns to 100%. On Windows and Linux use Ctrl in place of ⌘.
The editor, conversation, review, controls and terminal resize together.
Zooming keeps the current selection, undo history and search text.
It also changes the number of rows and columns the shell can use.

The project list and Files each take one Tab stop. Use ↑ and ↓ to
browse, Home or End to reach the first or last control and Return to
open the focused item. Moving focus leaves the open file and chat alone.

### Names and keys of buttons

Rest the pointer on a button that shows only a picture, or on one with keys
that its text doesn't name. Axio shows what the button does and which keys do
the same. It leaves the keys out where they do something else, such as Ctrl+J
in a shell on Windows and Linux. A screen reader says both. While the message
box is empty, **Send** says which keys send and make a new line there, unless the
same words stand beside it. Once you typed something, only a screen reader
says it, so nothing covers your draft.

In a narrow sidebar the keys beside a name go before the name is cut.

The sidebar slides when you show or hide it. If you ask your Mac to reduce
motion, or turn off animation effects in Windows, it doesn't. Axio reads the
setting when you return to its window. On Linux nothing slides.

## Sign in with ChatGPT

Models that start with `chatgpt:` use your ChatGPT plan or credits. No
other model does. Choose **Sign in with ChatGPT…** in the model menu, or
**ChatGPT sign-in…** in Settings, then **Open browser**. Approve access on
OpenAI's page and return to Axio. It says whether the sign-in worked and
opens the model list, unless you are in Settings or Activity. You type no
command, and Axio never sees your password. Signing in sends nothing to a
model.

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
