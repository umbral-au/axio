# Activity and chat state

These acceptance points belong to [AUT-037](README.md). See the [shared checks](verification.md) for points 1 to 32.

- **9.** Show the latest agent turn per open chat, elapsed time and
     unread results. Opening activity never sends or stops a turn.

- **17.** Run two separately confirmed read-only chats per project. Keep
      reviewed actions exclusive, stop only the selected run and filter
      Activity by running turns, pending reviews or unread replies.
      Jump to the next unread reply across collapsed projects.

- **49.** Count chats needing attention in the window title. Signal new
      reviews and unread results when inactive, with an option to
      silence the signal. Count unread failures in collapsed projects.
      Filter Activity by failed or blocked turns, including read results.
- **Verification for 49.** [Attention tests](../../../apps/desktop/src/activity/attention.rs)
  cover transitions and title counts. [Preference tests](../../../apps/desktop/src/storage/preferences.rs)
  and the [window trial](../../../apps/desktop/tests/window/reopen.rs) exercise
  the setting. The desktop controls how a signal appears.

- **73.** Give a chat one state, with the same word, mark and colour in the
      sidebar, in Activity, in Commands and in the window's status. Show
      the most urgent one and speak all of them. Mark how a turn ended
      until it was seen, then keep only the word of one that did not
      finish. Say that Axio can't tell about a turn it cannot read, never
      that it runs or is done. Never show the text of a draft.
- **Verification for 73.** [State tests](../../../apps/desktop/src/activity/state.rs) go
  through every kind of turn with and without a draft, a queue and a busy
  folder. They cover seen and unseen failures, a turn from another version
  while it works and after it ended, and chats that the last window left.
  They fix the place, mark and colour of each state and count each chat
  once. [Agent tests](../../../apps/desktop/src/agent/tests.rs) check that a
  question ends with its turn and that a failure shows before the engine is
  gone.
  A [row test](../../../apps/desktop/src/activity/row.rs) compares Activity with the
  sidebar, and [theme tests](../../../apps/desktop/src/theme.rs) hold the marks to
  a contrast floor. No automated test looks at the drawn marks.

- **77.** Show Activity as a page in place of the chat, as one list grouped by
      what each chat needs. Open and close it with the same button or key,
      or close it with Escape, and leave the chat, its draft, its panes
      and the keyboard as they were. Never answer a question from it, never
      open it by itself over a question, and never send a draft that it
      hides. Keep search and filters one step away.
- **Verification for 77.** [Page tests](../../../apps/desktop/src/activity/page.rs)
  put every kind of turn in one group, include turns whose project is not
  open and keep the text of drafts and queues out of what is shown and
  spoken. [Key tests](../../../apps/desktop/src/keys.rs) cover Escape with and
  without a list above the page. The
  [window trial](../../../apps/desktop/tests/window/reopen.rs) opens the page over a
  draft, closes it in each way, moves through the list, searches, tries to
  send and opens the chat that waits. The
  [agents trial](../../../apps/desktop/tests/window/agents.rs) checks that a page
  restarts the time to read a question and does not cover one at launch.
