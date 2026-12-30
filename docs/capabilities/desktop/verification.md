# Shared Desktop verification

These checks cover several [AUT-037 acceptance points](README.md) together.

- **Verification.** For 29–32, [queue recovery tests](../../../apps/desktop/src/drafts/queues/tests.rs)
  check restart, conflicts, expiry and deletion. [Preference tests](../../../apps/desktop/src/storage/preferences.rs)
  cover the separate settings file. [File tests](../../../apps/desktop/src/project/manage.rs)
  check moves, links and changed destinations. [Model tests](../../../apps/desktop/src/models/choice/tests.rs)
  and [agent tests](../../../apps/desktop/src/agent/tests.rs) exercise the offline
  catalogue and result stream. [Terminal tests](../../../apps/desktop/src/terminal/session/tests.rs)
  cover keys and shutdown. The window trial checks quit before a recovery
  tick, composed input on Unix and focus changes. [Archive tests](../../../apps/desktop/tests/test_package.py)
  check contents and launchers, and the launch check against made-up apps
  that hang, end early, crash, say something else or leave a child behind.
  [Report tests](../../../apps/desktop/src/first_window.rs) cover when the app
  reports its first window and in which words. The [Desktop workflow](../../../.github/workflows/desktop.yml) runs
  the window and development package checks on desktop changes, after
  each merge and before a release.
  For 24–28, [window trials](../../../apps/desktop/tests/window/resume.rs)
  start without a project, resume both kinds of shortcut, keep file focus
  during delayed history loading, reject forgotten entries and hold a
  follow-up through a scripted review. They also exercise shortcut lookup,
  Settings focus and queue selection. [Shortcut tests](../../../apps/desktop/src/picker/shortcuts.rs)
  check coverage of the active keymap and [Activity tests](../../../apps/desktop/src/activity/list.rs)
  the exclusion of unsent words. [Transcript tests](../../../apps/desktop/src/transcript.rs) gate the
  comparison link on a successful write and the editor trial
  checks the resulting Git view. [Recovery tests](../../../apps/desktop/src/drafts/tests.rs)
  cover process loss, retention, queue exclusion and delayed writes after
  a newer save or a change of recovery mode.
  [Editor trials](../../../apps/desktop/tests/window/editor.rs) exercise wrapping,
  bulk save, reopening and undoing combined edits. [File tests](../../../apps/desktop/src/project/open_files.rs)
  cover preflight failure, [project tests](../../../apps/desktop/src/project.rs)
  identical external saves and [chat tests](../../../apps/desktop/src/chats/chat.rs)
  queue bounds.
  [Combination tests](../../../apps/desktop/src/project/merge.rs) cover moved
  blocks, repeated lines, conflicting insertions and mixed line endings.
  The [navigation trial](../../../apps/desktop/tests/window/navigation.rs) checks
  selection, Undo and Redo and a second disk change in both editors.
  [Syntax tests](../../../apps/desktop/src/syntax.rs)
  check offsets in Unicode source. [AppKit tests](../../../apps/desktop/tests/TextViewUndo.m)
  check that temporary styling and wrapping preserve selection and undo.
  For 23, [chat tests](../../../apps/desktop/src/chats/choose.rs)
  protect drafts, pictures, queues, recordings, names, turns, saved agents,
  model and reasoning choices, web search and pending reads.
  [Group tests](../../../apps/desktop/src/worktrees/group.rs) check the folder,
  order and permissions. The [navigation trial](../../../apps/desktop/tests/window/clicks.rs)
  clicks **New chat**, uses its shortcut and checks focus and pending dictation.
  The [rights trial](../../../apps/desktop/tests/window/rights.rs) tries both
  while a question is open. The [history trial](../../../apps/desktop/tests/window/history.rs)
  opens a new chat during each of two successive transcript reads.
  The [opening tests](../../../apps/desktop/src/chats/automatic/tests.rs)
  check that 2,000 chats wait for a worker, folded projects wait for
  expansion and late replies cannot restore a removed chat. They check
  slow reads, retry, refresh and deletion with 51 chats. [History tests](../../../apps/desktop/src/chats/history.rs)
  distinguish a damaged chat from a failed listing in another project.
  [Sidebar tests](../../../apps/desktop/src/chats/sidebar/recent.rs) check
  the five newest across worktrees, pinned and left-open chats, search
  and archives. The
  [session tests](../../../apps/cli/tests/cli/sessions.rs) put a damaged
  file between readable chats. The [reopening trial](../../../apps/desktop/tests/window/place.rs)
  checks each returning project. The [history trial](../../../apps/desktop/tests/window/history.rs)
  checks **Show more** by keyboard with three projects, scrolling,
  a pinned name beyond page one, resetting the name, leaving
  the archive during a restore, reopening a chat and deleting the
  settings. [Storage tests](../../../apps/desktop/src/drafts/tests.rs) cover
  isolation, a full list, an incomplete answer from the engine, a clock that
  moves back, conflicts, deletion and sensitive names.
  For 22, [line comparison tests](../../../crates/axio-git/src/lines.rs)
  reconstruct both versions after distant edits. The
  [native review test](../../../apps/desktop/tests/TextViewReview.m) checks
  source text, margin marks, line endings, search and private pasteboard
  output. The [window trial](../../../apps/desktop/tests/window/reopen.rs)
  checks selection, the read-only review and undo after switching back.
  For 21, the [history trial](../../../apps/desktop/tests/window/history.rs)
  browses 53 sessions by keyboard and checks stale queries, draft
  preservation, a 410-part conversation, paging through a split reply,
  finding an older question and recalling recent prompts. It also
  checks Find across styled replies, keyboard focus, cancellation and
  a new reply. [Navigation tests](../../../apps/desktop/src/find/pages.rs)
  check wraparound across empty pages and new turns. The
  [history reader tests](../../../apps/desktop/src/saved/tests.rs) check a bundled
  engine export above 4 MiB, page boundaries, identity, roles and format
  changes. [Rendering tests](../../../apps/desktop/src/transcript.rs) keep
  fragments inert and reject stale links.
  For 19–20, the [window trial](../../../apps/desktop/tests/window/reopen.rs)
  exercises zoom, selection, undo, picker focus, layout recovery,
  long lists, nested folders, pointer activation and folder-aware file
  creation. [File tree tests](../../../apps/desktop/src/project/tree.rs) check
  listing limits, folder removal, links and collapsed edits. Unix window
  runs check the actual shell grid and a delayed file creation.
  macOS runs inspect the fixture’s accessibility tree for Send, row
  position and terminal contents. [Editor tests](../../../apps/desktop/tests/TextViewUndo.m)
  and [reply tests](../../../apps/desktop/tests/TranscriptView.m) cover native text sizing.
  For 17, [adapter tests](../../../apps/desktop/src/agent/tests.rs)
  run two scripted engine processes, check separate sessions, reject
  overlap with reviews and interrupt only one child.
  [Activity tests](../../../apps/desktop/src/activity/list.rs) keep the selection and
  query when the list changes. For 18, [navigation tests](../../../apps/desktop/src/changes.rs)
  cover stale and dirty files, Unicode line breaks and incomplete previews.
  For 15–18, the [window trial](../../../apps/desktop/tests/window/reopen.rs)
  exercises Settings, simultaneous reviews, stale decisions and file
  creation, filters Activity, undoes an inserted patch, jumps to a
  changed line and checks recovery in a second process.
  [Layout tests](../../../apps/desktop/src/drafts/tests.rs) cover opt-in, stale
  updates, malformed records, expiry, disk changes and linked files.
  A [Git test](../../../apps/desktop/src/changes.rs) separates staging from later
  edits. [Others](../../../crates/axio-git/src/changes.rs) check ignore rules and
  verify the index stays unchanged.
  For 13, the [engine tests](../../../apps/cli/tests/cli/desktop.rs)
  and [adapter tests](../../../apps/desktop/src/agent/tests.rs) cover decisions,
  stale files, interrupted reviews, failed commands and default denials.
  Both sides reject invisible controls in commands, diffs and paths.
  The engine tests also check a hunk of exactly 1 MiB, a longer one and
  the reason for each refusal. [Turn tests](../../../apps/cli/tests/cli/runs.rs) check
  a longer change in a turn that works without asking, alone and while it
  waits, and that a stop wins over a yes
  (`a_stop_wins_over_a_yes_that_comes_with_it` and
  `a_turn_that_decides_alone_allows_nothing_once_it_is_stopped`).
  [Record tests](../../../apps/desktop/src/agent/run/tests.rs) read the
  longest hunk with every byte escaped, refuse part of one in a reviewed
  turn and end a turn whose event is too long. The
  [window trial](../../../apps/desktop/tests/window/agents.rs) reads a shortened
  review, cancels it and approves it with the second question. It also
  allows a command, which runs again without a question until that is taken
  back. The adapter tests repeat it with one more space, inside a longer
  command, as text of a file and against a deny rule.
  For 14, the [window trial](../../../apps/desktop/tests/window/reopen.rs) checks
  selection and undo. [Saved history tests](../../../apps/desktop/src/saved/tests.rs)
  check prompt search, export and folder scope.
  Run `./apps/desktop/check.sh` on each desktop platform.
  Use `--voice-local` for the optional offline adapter. The
  [scripted agent tests](../../../apps/desktop/src/agent/tests.rs),
  [editor tests](../../../apps/desktop/src/project/open_files.rs) and
  [PTY tests](../../../apps/desktop/src/terminal/session/tests.rs) cover 1–3.
  [Windows console startup tests](../../../apps/desktop/src/terminal/session/conpty.rs)
  check that the terminal answers a split device query before delivering
  queued input and drops that input if the shell never reaches a prompt.
  On Windows the PTY tests also launch a host with redirected streams
  and check that shell input, output and errors stay in the project console.
  The [native undo test](../../../apps/desktop/tests/TextViewUndo.m) checks that
  each file and draft keeps its own undo and redo across review and
  chat and file switches, and that only the focused editor changes.
  It also checks undo after prompt reuse, recall and growth as text wraps.
  For 7, the editor and native tests check tab order, dirty buffers,
  missing files, recovery limits, stale edits, Unicode replacement
  and undo. For 5 and 7, the [editor trial](../../../apps/desktop/tests/window/editor.rs)
  checks selection search, concurrent typing, conflict review, a tab
  closed over a changed file and a delayed shell write on Unix.
  For 8, PTY, layout and native tests check selection,
  wrapped rows, scrollback and read-only output. For 9, picker and
  agent tests check ordering, exact chat targeting and elapsed time.
  For 10, [project search tests](../../../apps/desktop/src/search/scan.rs)
  and the native undo test cover edited text, Unicode, file boundaries,
  indentation, rendering and undo. The [window trial](../../../apps/desktop/tests/window/reopen.rs)
  steps through results across tabs, checks stale clicks and deleted
  files, switches projects and exercises Quick Open during a scan.
  [Quick Open tests](../../../apps/desktop/src/files/open.rs) check late matches beyond
  the display limit. For 11, [recovery tests](../../../apps/desktop/src/drafts/tests.rs)
  cover reopening after process exit, conflicting edits, expiry, unsafe
  stores, late writes and project removal. For 12, run
  `./apps/desktop/check.sh --window` in a graphical session. The
  [window test](../../../apps/desktop/tests/window/editor.rs) drives the Rust
  editor with a disposable project, including Back, Forward and the
  line and column control at 150% text size.
  The [symbol trial](../../../apps/desktop/tests/window/symbols.rs) checks
  keyboard and mouse choices, unsaved text, Unicode selections,
  duplicate names, stale rows, Back and Undo in both editors.
  The [scanner tests](../../../apps/desktop/src/symbols.rs) cover declarations,
  literals, incomplete input, Markdown headings and size limits.
  [Location tests](../../../apps/desktop/src/project/navigation.rs) check the
  history limit, closed tabs and changed or missing files. The
  [native undo test](../../../apps/desktop/tests/TextViewUndo.m) checks selection
  restoration and rejects invalid text boundaries. The
  [native editor test](../../../apps/desktop/tests/TextViewReview.m) and
  [Rust model tests](../../../apps/desktop/src/portable/model.rs) verify Unicode
  positions and out-of-range jumps. The scripted agent tests
  exercise repeated simultaneous turns and cancellation in two folders.
  [Navigation tests](../../../apps/desktop/src/picker.rs) cover path matching
  and keyboard selection for 6, and [file list tests](../../../apps/desktop/src/files/quick.rs)
  the exclusions. The editor tests cover prompt
  matching. The native tests cover line offsets and jumping to the end.
  The [native review test](../../../apps/desktop/tests/TextViewReview.m) checks
  review colours and, with the [native conversation test](../../../apps/desktop/tests/TranscriptView.m),
  Unicode matching, wraparound and stable streaming selections for 5. A
  [layout test](../../../apps/desktop/src/ui/room.rs) keeps room for the composer
  beside an open terminal as the prompt grows to eight lines.
  [Shortcut tests](../../../apps/desktop/src/keys.rs) cover the key table, where
  Tab moves focus instead of being typed, region order and what ⌘W
  closes. [Colour tests](../../../apps/desktop/src/theme.rs) hold each text and
  focus ring pairing to a contrast minimum.
  [Saved chat tests](../../../apps/desktop/src/saved/tests.rs) cover listing, exact
  identity, stopped turns and folder boundaries for 4. Check restart by
  reopening the same folder, checking its list and continuing a ready
  one. [Snapshot tests](../../../apps/desktop/src/changes.rs) cover tracked
  changes separately from unsaved drafts.
  [Markdown tests](../../../apps/desktop/src/markdown.rs) cover rendering,
  replies that are still arriving, hostile input, markup shown as text
  and which links may lead where. They check table alignment with wide
  characters, links and styles inside cells, and the limit on padding
  in wide tables with many empty cells. They follow a reply one character
  at a time across the 80-column boundary and check the final row with
  and without a line break.
  [Saved search tests](../../../apps/desktop/src/saved/matches.rs) find wide
  characters and emoji in tables. [Reading tests](../../../apps/desktop/src/transcript/reading.rs)
  check the top row and selections across cells, rows and the header
  divider when a later row widens a column.
  [Conversation tests](../../../apps/desktop/src/transcript.rs) cover the blocks
  each chat shows. The [native conversation test](../../../apps/desktop/tests/TranscriptView.m)
  checks that the conversation is selectable and read-only, that a
  growing reply leaves earlier text, a selection and the reading
  position alone, that the view follows new text only from the end,
  and that Tab walks links in order and Return follows one. A
  [sidebar test](../../../apps/desktop/src/chats/sidebar.rs) gives chats with the
  same title distinct names for assistive technology. The agent tests
  also cover the target each tool step names and which targets link to
  project files, the cause a failed turn gives, removal of synthetic
  credentials and home folder paths from engine output, and an engine
  that can still be interrupted when the app ignores interrupts.
  A [snapshot test](../../../apps/desktop/src/changes/stale.rs) covers what marks the
  changes snapshot out of date. A [panel test](../../../apps/desktop/src/terminal/panel.rs)
  covers that the setup check is typed without a line ending, and a PTY
  test that it waits for an idle prompt. A [window test](../../../apps/desktop/src/main.rs) keeps errors until
  dismissed while confirmations clear.
