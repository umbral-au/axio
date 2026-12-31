# Worktrees and branch comparisons

These acceptance points belong to [AUT-037](README.md).

- **47.** Switch existing local Git worktrees, each with its own state.
      Confirm before opening another folder and recheck its repository,
      branch and commit. Keep drafts, tabs and running work in their
      folder.
- **Verification for 47.** [Repository tests](../../../crates/axio-worktrees/src/lib.rs)
  exercise Git records and changed destinations. The
  [window trial](../../../apps/desktop/tests/window/worktrees.rs) covers branch
  search, confirmation, cancellation and switching with unsaved edits.

- **53.** Let the user choose a local branch or current commit for a new
      task worktree. Confirm the exact branch, commit and destination.
      Recheck before writing. Leave the source checkout and index alone.

- **54.** Compare tracked files with the merge base of a chosen local branch.
      Keep each comparison in its project and refuse stale patch choices.
- **Verification for 53 and 54.** [Task tests](../../../crates/axio-worktrees/src/task.rs)
  cover collisions, changed plans, filters and dirty projects.
  [Branch tests](../../../crates/axio-git/src/changes/branches.rs) cover divergent
  histories and stale branches. The [window trial](../../../apps/desktop/tests/window/worktrees.rs)
  checks branch selection, cancellation and opening the confirmed folder.

- **64.** Send an unsent prompt in a new task worktree after one review of
      the branch, commit, folder and permission. Suggest a free name
      that holds no path or likely credential. Say when changes stay
      behind, or settings that may hold the project's own rules. Keep the prompt
      in its chat until the engine starts, and send nothing if the user
      moved on. If the destination is already open, use its current chat
      only if it is untouched.
- **Verification for 64.** [Task tests](../../../crates/axio-worktrees/src/task.rs)
  cover suggested names, names in use, uncommitted changes and settings
  that stay behind, also when Git is told to pass over them. [Review tests](../../../apps/desktop/src/worktrees/launch.rs)
  check the text, when a remembered permission is dropped and which
  chats a launch can reuse in an open folder. The
  [window trial](../../../apps/desktop/tests/window/launch.rs) runs a scripted
  engine through sending, cancelling, renaming, a name taken late, a
  missing engine, moving to another chat and a remembered permission
  whose rules stay behind. The [history trial](../../../apps/desktop/tests/window/history.rs)
  covers a failed model check.

- **72.** List a project and its open worktrees under one heading, in one
      order for the screen and the keyboard. Name a worktree's chat by
      its branch there, by project and branch in Commands, in Activity
      and in the question about agents at work, and show the branch
      beside the prompt before sending. Keep a row for a worktree with
      unsaved edits, an open terminal or copies to recover. Start new
      chats in the main folder unless asked otherwise. Only one in the
      same folder may do what the chat on screen may, and an unused chat
      without a row keeps no permission. Close the project with its
      worktrees after one question, or none of them. Read the relation
      from Git's records without starting Git, save nothing about it and
      open no folder because of it. Without its main folder, or with
      records that belong to another one, a worktree is a project of its
      own. Each folder keeps its own files, terminals, drafts and one
      writer at a time.
- **Verification for 72.** [Group tests](../../../apps/desktop/src/worktrees/group.rs) read
  records that Git wrote, for named, detached and nested worktrees and a
  submodule, and refuse copied, moved and altered ones and links to a
  name with hidden characters. They cover the order of the list, unused
  chats and what they may do, saved chats and writers in two folders.
  [Agent tests](../../../apps/desktop/src/agent/tests.rs) let the engine write in
  both at once. [Recovery tests](../../../apps/desktop/src/drafts/tests.rs)
  close a group whole or not at all, without stopping the worker that
  saves drafts, and [place tests](../../../apps/desktop/src/drafts/place/tests.rs)
  restore one from a list that says nothing about it and know when the
  next window is full. [Name tests](../../../apps/desktop/src/chats/names.rs) cover
  the names. The [window trial](../../../apps/desktop/tests/window/worktrees.rs)
  walks and folds the list, starts chats in both folders, checks that no
  permission comes back with an unused one and closes them.

- **75.** Remove a worktree without losing work. First account for every file
      and commit in it, and say whether all of it is saved elsewhere, what
      is only there, or that Axio cannot tell. Remove a saved one after one
      question, one with work of its own after a second that lists it, and
      never one that is in use, locked or unclear, or the main folder.
      Move the folder to the system's Trash and never delete it. Name
      apart what only Git's record of the worktree holds, since that goes
      for good. Count an ignored file as work, unless the main folder has
      the same one or its folder says that a tool makes it again. Show
      whole names on request, and never call a shortened list complete.
      Look again at the last moment and keep the folder if anything
      changed. Set Git's record aside, compare it byte for byte with that
      look and only then delete it. Keep the branch and run no program of
      the repository. List a worktree whose folder is gone, and offer to
      remove only its record while nothing is at its place. If a removed
      folder comes back, say that Git no longer knows it and show the
      command that makes it a worktree again, but don't run it. Windows is
      not covered yet, and there Axio removes neither folder nor record.
- **Verification for 75.** Tests for [folders](../../../crates/axio-worktrees/src/remove/tests/folder.rs)
  and [records](../../../crates/axio-worktrees/src/remove/tests.rs) use
  real repositories. They cover each kind of work that either can hold
  alone, folders that must stay, links that lead out, and a file,
  staged change, commit or other folder that appears at each step of the
  removal. They also cover a move that fails, a record that is left or set
  aside after a crash, and one whose commits, unfinished operation or
  settings change between two looks. Two tests kill a second process of
  Axio at each step and find every file and record whole. [Tests for a
  folder that comes back](../../../crates/axio-worktrees/src/lost/tests.rs) run the shown
  command with real Git, also when the branch is in use elsewhere, has
  moved on or is gone, and compare every file. [Trash tests](../../../apps/desktop/src/worktrees/repository/trash.rs)
  move folders into one that stands in for the Trash. One test calls the
  real system and runs only in CI.
  [Picker tests](../../../apps/desktop/src/worktrees/removal.rs) cover the questions
  and what this window still does in a folder. One
  [window trial](../../../apps/desktop/tests/window/worktree_trash.rs) removes a
  worktree and the record of another, and keeps them after Return, an
  unsent message, a late file and a project that cannot close. It also puts
  a removed folder back. The [other](../../../apps/desktop/tests/window/worktree_removal.rs)
  removes the records of two worktrees whose folders are gone. Both check
  the refusal where Axio removes nothing.

- **76.** Set up a new worktree as the user chose for the project: copy chosen
      files that Git ignores and run one command. Take neither from the
      repository, and keep names and the command but never what a file
      holds. Name all of it in the review, copy only what the review
      showed and show each step. Keep the chosen row of that list when a
      step ends, as long as the row is still there. Stop the command and its process group
      when it ends, on a cancel and when Axio quits, and have the system
      hang up on it if Axio crashes. Send the prompt only when all of it
      worked or the user says so, and only while the folder, branch,
      commit and project settings are the ones that were agreed to. Keep
      the prompt until the engine says that the turn began, and keep prompt
      and worktree after a failure. Let no new set-up replace one that
      waits for a decision. After a cancel, move the folder to the Trash
      only if Axio made it itself, nothing else was written into it and the
      system says that no program of the user works in it. After a restart,
      name a worktree whose set-up did not finish, and never run its
      command again unasked.
- **Verification for 76.** [Set-up tests](../../../apps/desktop/src/worktrees/repository/setup/tests.rs)
  copy between real worktrees and refuse links, tracked, large and existing
  files, and files that changed after the review. They run commands that
  fail, flood their output, ignore being stopped, leave children behind
  and ask on the terminal, one that was cancelled before or during its
  start and one whose app is killed. A command starts in the folder that
  was checked, also if another one has its name by then.
  [Task tests](../../../crates/axio-worktrees/src/task.rs) keep a folder
  that somebody else made a moment earlier.
  [Record tests](../../../crates/axio-worktrees/src/made.rs) cover a
  folder that was moved, replaced, switched, committed to or given other
  settings, there or in the main folder, and accept only what Axio copied.
  [Store tests](../../../apps/desktop/src/storage/setup.rs) cover private storage,
  two windows and secrets in a command. [Note
  tests](../../../apps/desktop/src/storage/unfinished.rs) tell a folder whose set-up
  did not finish from a later one at its place.
  [Picker tests](../../../apps/desktop/src/worktrees/setup.rs) cover the choices, the
  steps and what each state offers. The
  [window trial](../../../apps/desktop/tests/window/worktree_setup.rs) sends a
  prompt after a set-up, after one that failed and from another chat, but
  not into a folder on another branch or one that took its place, which it
  doesn't open either. It keeps the prompt when the engine cannot start,
  and cancels one set-up before and after it wrote a file. It cancels
  with Return right after an arrow key or letters, also when a step ends
  in between, and starts nothing when the set-up fails there. It finds the
  mark of an unfinished one in the list.
