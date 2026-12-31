# Files and editing

To look for text across files, see [Find in project](search.md#find-in-project).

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
one opened with Quick open. If the tree cannot show an active file or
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
If you press Return while Quick open is scanning, it waits for the
ranked list. Choose an open tab with the arrow keys to open it right
away. Editing the query, moving the selection or closing the list
cancels a pending Return.
Press Return without typing to switch back to the previous open tab. That
works right after ⌘P. If you opened the list in another way, Return waits
[a moment](chats.md#return-in-a-list-that-just-opened).
Repeat to switch between two files. Quick open remembers up to 32
recently visited tabs per project in this window. Visiting a file leaves
the tab order unchanged.

Type `src/clock.rs:42` to place the caret on line 42, or
`src/clock.rs:42:8` to jump to column 8 on that line. Quick open also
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
**Close other saved tabs** leaves the current file, unsaved edits and
conflicting or unavailable files open.

Choose **Settings → Look → Wrap editor lines** to switch between soft wrapping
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

Press ⌥⌘S or Ctrl+Alt+S, or choose **Save all files** in Changes. Axio checks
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

Quick open scans names in the background, skipping hidden paths, links
and folders named `build`, `dist`, `node_modules` or `target`. It inspects
up to 20,000 entries and displays up to 80 matches. If you move the
selection before the scan finishes, the same file stays selected.
**Partial list** means the scan hit its limit or could not read part of
the tree. Browse
**Files** to reach a folder Quick open skipped. The usual file checks
apply when you open a result.
