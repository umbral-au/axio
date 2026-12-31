# Search and replace

These acceptance points belong to [AUT-037](README.md). See the [shared checks](verification.md) for points 1 to 32.

- **5.** Find next and previous matches in a file, review or conversation
     without losing the reading position to a streaming reply. Start
     Find from selected text in the editor or review. Keep Tab and Shift-Tab
     among the fields and buttons of Find and Replace, so that no letter
     after them changes the file, and close both with Escape from each.
- **Verification for Tab in 5.** The [window trial](../../../apps/desktop/tests/window/find_bar.rs)
  reaches every control of Replace both ways, presses it, types a letter on
  it and leaves it with Escape. It goes round in the bars over a file, a
  review and a conversation. On a button the Find key goes back to the field
  with the same search and replacement, and the chat stays on screen when
  there is no more room for the file. From the field for a chat's name Tab
  goes on to Cancel and Save, which keep the name and their own Return.

- **6.** Search commands and open project files by name and line. Recall a
     question in its own chat without replacing an edited draft. Search
     loaded prompts and jump back to the latest reply.

- **10.** Find text across visible files and unsaved edits. Step across
      matching lines, resume the search per project and refresh stale
      results before switching files. Quick open revisits recent tabs
      and preserves a keyboard selection through the background scan.
      Show logical line numbers, indent
      selected lines and continue the current indentation on Return.

- **37.** Keep the chosen file and match through delayed scans, line and
      column edits and the switch from Find to Replace. Discard stale
      choices. Page through long lists using the keyboard.
- **Verification for 37.** The [navigation trial](../../../apps/desktop/tests/window/navigation.rs)
  runs with both the portable editor and native macOS text views.
  It checks Return during a scan, cancelling by editing or moving focus,
  mouse clicks on old rows, replacement across files, Undo and page keys.
  [Quick open tests](../../../apps/desktop/src/files/open.rs) check positions and ranking.
  [Project search tests](../../../apps/desktop/src/search/scan.rs) check the
  retained buffer after Undo, and [step tests](../../../apps/desktop/src/search/results.rs)
  the next match after an edit.

- **44.** Narrow file, review and project searches by case and whole words.
      Apply the same rules to counts, navigation and replacement. Cancel
      pending project choices when filters change and restore each
      search's filters when opening its results. Keep conversation and
      terminal searches independent.
- **Verification for 44.** The [window trial](../../../apps/desktop/tests/window/precision.rs)
  checks pointer and keyboard input, replacement focus, narrow layout,
  review, undo, stale clicks and pending project searches in both editors.
  [Project tests](../../../apps/desktop/src/search/scan.rs) cover unsaved edits
  and disk. [AppKit](../../../apps/desktop/tests/TextViewReview.m) and
  [portable](../../../apps/desktop/src/portable/model.rs) tests check Unicode,
  identifier boundaries, overlapping candidates and replacement size.

- **46.** Preview replacements on listed project search lines. Let the user
      exclude files and review the edit count before applying. Check all
      selected drafts and files again. Keep changes in unsaved tabs with
      per-file undo and a way to reverse the latest batch.
- **Verification for 46.** [Replacement tests](../../../apps/desktop/src/search/replace.rs)
  exercise stale and linked files, filters, Unicode, line endings and
  size limits. The [window trial](../../../apps/desktop/tests/window/project_replace.rs)
  checks keyboard and pointer input, changed previews, previous edits,
  undo and unchanged disk contents in both editors.
