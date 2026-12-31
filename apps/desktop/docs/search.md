# Search and replace

For opening files by name or line, see [Browse files](editor.md#browse-files).

## Find in project

Press ⇧⌘F to search for a phrase in the current project. Axio looks
in unsaved edits first. Use **Aa** and **Word** to [narrow the matches](#narrow-a-search).
Use ↑ and ↓ to choose a line and Return to open it. The first matching
occurrence on that line is selected. You can press Return before the
search finishes, and right after ⇧⌘F. If you opened the search in another
way, Return waits [a moment](chats.md#return-in-a-list-that-just-opened).
Changing either filter cancels a pending choice and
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

Results show up to 80 matching lines. The scan uses Quick open’s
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
   edits and files. Press Return to apply, which works once that has been
   on screen for 0.7 seconds. Escape takes you back to the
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
Tab goes through the field and the buttons of Find and starts again, and
Escape closes Find from each of them. ⌘F on a button goes back to the
field. A growing reply updates the count without scrolling to newly
arriving matches. Press ⇧⌘L to jump to the latest reply.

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
