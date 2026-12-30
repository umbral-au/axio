# Changes and commits

These acceptance points belong to [AUT-037](README.md). See the [shared checks](verification.md) for points 1 to 32.

- **18.** Jump from a patch to a matching saved line and add a complete
      preview to a draft as one undoable edit without sending.

- **22.** Review separate edits with the surrounding source intact. Keep
      markers in the margin, outside the searchable and selectable text.
      Preserve draft undo when returning to the editor.

- **28.** Offer a fresh comparison of all changes after the latest turn
      writes a file. Ignore links for old turns, pending writes or other
      chats.

- **48.** Quote an added or removed line in the current draft with its
      comparison, file and line number. Refuse stale choices, preserve
      Undo and require a separate send.
- **Verification for 48.** [Change tests](../../../apps/desktop/src/changes.rs)
  check the line and chat identity and screen the text.
  The [window trial](../../../apps/desktop/tests/window/reopen.rs) quotes both
  sides, rejects a hidden line and undoes the insertions without sending.

- **55.** Confirm staging or unstaging a whole file in its current comparison.
      Warn before replacing a separately staged version. Allow it for
      any file whose patch can be paged through in full, and otherwise
      say why in place of the button.

- **56.** Confirm a local commit after reviewing the staged paths, message,
      identity and branch. Leave other changes on disk and never push.
      Compare again just before writing. Name the first file that stops
      the commit and count the others, before a message is typed too.
- **Verification for 55 and 56.** [Staging tests](../../../crates/axio-git/src/changes/stage.rs)
  check path scope, partial staging, filters and stale plans. [Commit tests](../../../crates/axio-git/src/changes/commit.rs)
  check copied worktree records, hidden changes, hooks, diverging results
  and the file that a refusal names. [Review tests](../../../apps/desktop/src/changes/review.rs)
  stage and commit a patch of several pages, refuse it after a later edit
  on its last page and check the reason for each file that is refused.
  The [changes trial](../../../apps/desktop/tests/window/changes.rs) stages such a
  patch with its button and commits it.
  The [portable window trial](../../../apps/desktop/tests/window/worktrees.rs)
  cancels and confirms each action in a disposable checkout.

- **58.** Review file edits from the latest saved turn in an open chat.
      Confirm the listed restores and deletions, refuse a stale session
      or changed target and keep commands and staged changes separate.
- **Verification for 58.** [Engine tests](../../../apps/cli/tests/cli/desktop.rs)
  cover stale versions, later edits, a replaced folder, line endings
  and torn logs. [Agent tests](../../../apps/desktop/src/agent/tests.rs) check
  that a new turn expires the link. The [window trial](../../../apps/desktop/tests/window/editor.rs)
  checks preview, cancellation, a concurrent edit and confirmed removal.

- **60.** Search recent commits by title, date or ID. Inspect a commit
      against its first parent without changing the index or working
      tree. Keep historical patch and line choices bound to that commit.
- **Verification for 60.** [History tests](../../../crates/axio-git/src/changes/history.rs)
  cover merges, initial commits, missing parents, scoped history,
  executable bits, empty files and sensitive text. The [window trial](../../../apps/desktop/tests/window/worktrees.rs)
  checks stale choices, focus, patch context and unavailable Git writes.

- **61.** Read a long patch in pages of 400 lines. Keep an unchanged patch
      open at its page after a refresh and close a changed one. Limit
      line comments to the open page, and adding a whole patch to a
      draft to patches that fit on one page. Show only the first page of
      a file that may hold credentials. Compare a long file as exactly
      as a short one, within a fixed number of steps. Past that the
      patch may be longer but still leads from the old text to the new
      one.
- **Verification for 61.** [Comparison tests](../../../crates/axio-git/src/lines.rs)
  apply the shown change of thousands of made-up pairs to the old text,
  compare the counts of files of up to 20,000 lines with Git's and bound
  the steps for texts of 100,000 lines that are hard to compare.
  [Page tests](../../../crates/axio-git/src/changes/pages.rs)
  cover line numbers, page limits, credentials in either version and the
  same counts in every view of a long file. [Place tests](../../../apps/desktop/src/changes/place.rs)
  cover late choices and refreshed and moved files. The [changes trial](../../../apps/desktop/tests/window/changes.rs)
  opens three small edits in a file of 3,000 lines. The [window trial](../../../apps/desktop/tests/window/worktrees.rs)
  pages from the keyboard, refreshes and checks the rows drawn, scroll
  position and controls at 100% and 150% text size.

- **69.** Open Changes with tracked and new files in one list, and say of each
      whether it is new, changed or deleted. Count what the list leaves
      out and call a project unchanged only if nothing was. Follow an
      agent's writes without a timer or a second Git reader. Keep the open
      patch, page, scroll position and focus, and hold back a newer patch
      of the file being read.
- **Verification for 69.** [Snapshot tests](../../../crates/axio-git/src/changes.rs)
  cover new, deleted and unindexed files, hidden and withheld ones, a
  repository inside the project, full lists and the same screening as in
  the untracked view. [Page tests](../../../apps/desktop/src/changes/place.rs)
  cover a refresh under an open patch. [Agent tests](../../../apps/desktop/src/agent/tests.rs)
  cover which steps count as writes. The
  [window trial](../../../apps/desktop/tests/window/changes.rs) runs scripted
  turns with Changes open and checks the list during a turn, the row on
  screen, keyboard focus, a file that changes again and a view chosen
  during a refresh.
