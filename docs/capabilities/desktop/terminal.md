# Terminal tabs and shells

These acceptance points belong to [AUT-037](README.md). See the [shared checks](verification.md) for points 1 to 32.

- **3.** Run, resize and interrupt a separate manual terminal in each project.

- **8.** Resize the terminal, select output and search a stable copy of
     retained rows without typing into the shell.

- **32.** Route composed input to the focused shell once. Verify the local
      archive against its build and open an unpacked app with its own CLI.
      The app must draw its first window and keep running.

- **35.** Keep a terminal selection with its text in scrollback. If it is
      lost, leave the clipboard unchanged. Keep controls within a short
      window and let keyboard users read and answer Linux confirmations.
- **Verification for 35.** [Terminal tests](../../../apps/desktop/src/terminal/session/tests.rs)
  cover output during a drag, wide characters, fixed rows, full history
  and replaced text. The [interaction trial](../../../apps/desktop/tests/window/interaction.rs)
  exercises small scrolls and the Linux dialog in a hidden window, tests
  cancelled file decisions and checks the drawn layout at minimum height.

- **40.** Add selected live or frozen terminal output to the current chat
      draft in one undoable step. Keep the selection separate from
      clipboard operations. Refuse a missing, lost or stale selection,
      likely credentials, invisible formatting and oversized prompts.
- **Verification for 40.** [Terminal tests](../../../apps/desktop/src/terminal/session/tests.rs)
  cover wrapped and wide text, scrollback, evicted rows, partial credential
  selections, blank cells, hidden characters and byte limits.
  The [output trial](../../../apps/desktop/tests/window/output.rs) exercises
  keyboard and pointer input in both renderers with a disposable shell.
  It checks the exact draft, focus, Undo, a changed live screen, a
  refreshed snapshot, a changed Find query, a chat switch and a pending
  confirmation. The tests use synthetic output.

- **41.** Open a selected terminal location from the grid or a Find snapshot.
      Support a modifier click on a leading diagnostic in the live grid.
      Check the painted text and reject stale or clipped locations.
      Validate the file and position before leaving the current editor.
      Preserve the draft, file edits, Undo and editor navigation history.
- **Verification for 41.** [Project tests](../../../apps/desktop/src/project/diagnostic.rs)
  cover diagnostic formats, Unicode columns, unsaved content, unavailable
  positions, linked files and project boundaries. [Terminal tests](../../../apps/desktop/src/terminal/session/tests.rs)
  exercise wrapped and evicted selections, resizing, erased history and
  Unicode positions. The [window trial](../../../apps/desktop/tests/window/output.rs)
  checks direct clicks, pointer movement and changed terminal output.
  It opens a location from an expanded shell, checks the visible row, uses
  Back and Forward and opens a snapshot match while the live selection
  points elsewhere. It checks Undo and clicks both controls at 150%
  text size in a 730 × 470 window. It checks that the buttons fit
  and leave room for the longer Windows shell name.

- **50.** Keep up to four terminal tabs per project. Drain hidden shells,
      count all running shells when closing and confirm before stopping
      a running tab. Reject actions for a replaced or inactive shell.
      Holding Return to choose a terminal in Commands does not run a line
      that was pasted there.
- **Verification for 50.** The [terminal trial](../../../apps/desktop/tests/window/output.rs)
  exercises selection, background exit, restart, stale controls, marked
  input, closing and the four-tab limit. The [trial of held keys](../../../apps/desktop/tests/window/shell_keys.rs)
  holds Return after a paste, composed text, **Interrupt**, the choice of
  a terminal in Commands and a visit to another project. It simulates the
  paste, the input method and a visit to another app, that one only with
  marked repeats.

- **57.** Name terminal tabs and show two shells side by side. Scroll either
      shell and send input to the selected shell only. Keep both tabs
      alive when the window narrows or the user leaves the split.
- **Verification for 57.** [Tab tests](../../../apps/desktop/src/terminal/tabs.rs)
  check name validation, shell identity, restart, focus order and close.
  The [terminal trial](../../../apps/desktop/tests/window/output.rs) checks
  naming, pointer focus, marked text, scrolling and narrow layouts.
