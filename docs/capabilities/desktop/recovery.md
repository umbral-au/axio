# Projects and recovery

These acceptance points belong to [AUT-037](README.md). See the [shared checks](verification.md) for points 1 to 32.

- **11.** Ask before keeping local recovery copies for one project. Restore
      prompts without sending and file edits without saving. Respect
      external changes and let the user remove copies or close a project.

- **15.** Let the user opt into tab and pane recovery separately from draft
      copies. Keep pending agent reviews reachable across projects.

- **24.** Offer per-folder shortcuts only by request. Resume a project and
      its selected saved chat without starting work or replacing a draft.
      Allow forgetting a shortcut separately from deleting recovery data.
      Item 65 is a separate choice that covers every open project.

- **29.** Close a project without removing shortcuts or recovery copies. Keep
      presentation preferences, draft recovery and queued messages under
      independent controls. Restore queues paused, without overwriting
      a draft. Resolve a missing editor file without replacing new content.

- **65.** Offer one choice, off by default, to open each launch where the
      last window stopped. Return the open projects in order with their
      saved chat, tabs, layout and unsent drafts, and list the other open
      chats with how each ended and whether it was read. Start no work and
      write no project file. Say what is kept, where and for how long, and
      offer to delete it. Offer the choice again when closing would lose
      work that it can copy. Survive a crash, skip and name a folder that
      does not open, and leave the list to the first window.
- **Verification for 65.** [Place tests](../../../apps/desktop/src/drafts/place/tests.rs)
  cover consent, the lease, expiry, altered lists, order, skipped folders,
  a clock that moves back, the link between a draft and its chat, and
  deletion. The
  [window trial](../../../apps/desktop/tests/window/place.rs) starts the app
  six times across a quit, a crash, an interrupted launch, a missing
  folder, a second copy and an explicit folder. It sends before a chat
  has loaded, quits with a draft that is not copied and turns the choice
  off both ways, also for closed projects. [Another
  one](../../../apps/desktop/tests/window/restarts.rs) launches while a saved
  chat cannot be read, finds it in the list once it is back and opens it. Then
  it removes a project, ends the process at once and launches without it.
  Folders that hang rather than fail have no automated test.
