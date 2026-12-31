# The Desktop terminal

For how to open the window, see [Build and open](../README.md#build-and-open).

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
file stops the shell from opening. Shells that are already open do not change.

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

Holding Return to choose a terminal in Commands does not run a line that
you pasted there. Let go and press Return again to run it.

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
shortcut. Use [Back and Forward](editor.md#browse-files) to retrace the jump.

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
[recovery settings](recovery.md#keep-a-draft-across-restarts) as the rest of the draft.

### Shortcuts

| Action | Shortcut |
| --- | --- |
| Open a project | ⌘O |
| Quick open or search commands | ⌘P or ⇧⌘P |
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
| Send a prompt, or queue it while this chat works | [Return](chats.md#choose-what-return-does) or ⌘Return |
| Make a new line in a prompt | ⇧Return or ⌥Return |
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
| [Move lines up or down](editor.md#edit-whole-lines) | ⌃⌘↑ or ⌃⌘↓ on macOS, Alt+↑ or Alt+↓ on Windows and Linux |
| Duplicate lines | ⌘D |
| Toggle line comment | ⌘/ |
| Next or previous match | ⌘G or ⇧⌘G |
| Stop this chat’s turn | ⌘., then ⌘. again |
| Insert a file path in a project prompt, also from the editor | ⇧⌘M or Ctrl+Shift+M |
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
the sidebar, chat, side pane and terminal. In
[Find](search.md#find-in-a-file-review-or-conversation), Tab stays among
its fields and buttons until Escape closes it. While you write a note for an
agent or a commit message, ⌃Tab does nothing, so your text stays.

⌘W hides the terminal when it has the keyboard, then the side pane, then
a terminal that is still open, and only then the window. When the side
pane fills a narrow workspace, hiding the terminal returns keyboard
focus to that pane. With no file open, ⇧⌘E opens **Files**.

Some buttons go away when you use them. After a click on one such as
**Hide sidebar** or **Dismiss** you go on typing where you were. If the
keyboard was on the button itself, it moves to the conversation, or to
the window if no conversation is showing. Shortcuts keep working there,
and Return and Space do nothing. The same happens when something else
with the keyboard goes away, such as a chat in the sidebar. The keyboard
never moves into a shell that way, and into an open file only from Find
or a button above the text. **Refresh** and **Save all files** in **Changes**
leave it in that pane.

**Dismiss** also leaves an open list, a name in the sidebar and Find as
they are. **Hide sidebar** and most of the other buttons close a list
first. As after Escape, the keyboard is then back where you opened the
list, and that can be a shell.

⌘S saves the file in the editor. An edited file is also saved while
Changes, Files or the chat covers it, and a message names it. Without
unsaved edits there, ⌘S offers to save your prompt as a new file.

Questions open with the safe choice focused. Tab and Shift+Tab move
between choices. Return or Space picks the focused one. Escape cancels
and returns to the previous control. Read long details with the up and
down arrows, Page Up, Page Down, Home and End. Any other key puts the
keyboard back on the safe choice.

Errors stay in a red strip below the workspace, above any open
terminal, until you choose **Dismiss**. VoiceOver announces them. A status
message can appear in the chat header if all of it fits, or beside the
error in a short window. There, scroll either message to read it in full.
The status message clears at your next action.

Use **Restart** after shell exit. Refresh **Files** to see new files.
Multiline paste and tabs require bracketed paste support. The terminal
converts CRLF to line breaks and rejects lone carriage returns, escape
codes and other control characters. Finish composing text before pasting.
The terminal keeps
2,000 scrollback rows. Resizing can truncate earlier lines. Terminal programs
cannot receive mouse events. Detached processes and
jobs that ignore hangup may survive closing the window.
