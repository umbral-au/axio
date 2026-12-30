# Editing and navigation

These acceptance points belong to [AUT-037](README.md). See the [shared checks](verification.md) for points 1 to 32.

- **12.** Navigate to a one-based line and column from the editor, Quick
      Open or a file link. Count composed characters. Return to earlier
      selections across tabs within a project, including intact lines
      shifted by edits elsewhere. Reject stale or ambiguous locations
      without switching files. Filter declarations and headings in
      the open buffer, including unsaved edits. Select the symbol by
      keyboard or mouse and refuse choices from an earlier revision.
      In the Rust editor, move and
      select across wrapped rows, group consecutive typing and deletion,
      and keep paste and dictation separate in the undo history.

- **25.** Check edited files for conflicts before saving the batch. Combine
      separate edits in memory and preserve undo. Keep unsaved tabs during
      bulk cleanup. Let users switch wrapping and colour common source tokens.

- **34.** Save or explicitly discard an edited tab on close. Reject stale
      decisions. Keep Find open on save, replace only a selected match
      and return focus to the file for Undo after Replace all. Protect
      unsent questions when a turn fails to start.
- **Verification for 34.** The [editor trial](../../../apps/desktop/tests/window/editor.rs)
  switches focus, undoes a bulk replacement, changes a file during a
  close decision and repeats save and discard. [Draft tests](../../../apps/desktop/src/drafts/tests.rs)
  recover a failed question and a newer draft separately. The
  [macOS Quit test](../../../apps/desktop/tests/Quit.m) routes system quit
  requests through a window that can refuse to close.

- **36.** Combine several separate edits on either side without writing.
      Undo and redo the result together with its selection and disk
      version. Recognize identical external saves without rewriting.
      Protect files that become unavailable during close or removal.
      Preserve reading position across tabs and respect code and line
      boundaries in the portable editor.
- **Verification for 36.** The [editor trial](../../../apps/desktop/tests/window/editor.rs)
  checks scrolling, double-click selection, word deletion, Undo, Save All
  and draft recovery. The [native undo test](../../../apps/desktop/tests/TextViewUndo.m)
  checks the disk version after switching files, typing, Undo and Redo.
  The [interaction trial](../../../apps/desktop/tests/window/interaction.rs)
  deletes files during three kinds of confirmation and checks the
  workspace keeps the last copy.

- **45.** Move, duplicate and comment source lines in the current file.
      Follow the selected text through Undo and Redo without changing
      disk. Reject stale choices and respect composed characters, local
      line endings and the boundary at the start of the next line.
- **Verification for 45.** [Line edit tests](../../../apps/desktop/src/project/lines.rs)
  cover mixed endings, comment styles, selection direction and size.
  The [window trial](../../../apps/desktop/tests/window/lines.rs) checks shortcuts,
  Commands, Find, review and unsaved edits in both editors.
  [Native](../../../apps/desktop/tests/TextViewUndo.m) and
  [portable](../../../apps/desktop/src/portable/model.rs) tests cover composition,
  indentation and undo history.
