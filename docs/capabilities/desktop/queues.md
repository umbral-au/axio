# Follow-up queues

These acceptance points belong to [AUT-037](README.md). See the [shared checks](verification.md) for points 1 to 32.

- **26.** Queue follow-ups within a chat and require the usual review before
      sending a loaded draft. Filter Activity by queue presence. Search
      and reorder only within the current queue, reject stale choices and
      protect nonempty drafts. The click that brings the window to the
      front runs no row of a list and doesn't send, queue or resume. The
      [access trial](../../../apps/desktop/tests/window/access.rs) clicks
      **Send**, **Queue**, **Resume** and **Queue follow-up in this chat**
      in Commands that way.

- **33.** Keep drafts while retrying, confirm removal of a selected follow-up
      and refresh a saved transcript without replacing live turns. Keep
      reviews usable during model checks and identify missing tool results.
      Send nothing if the model or what the chat may do changes during a
      check or the question before a first message, and end a send that
      waits when the user sends again.
      Protect open copies of missing files. Rank abbreviated filenames
      and handle CRLF in bracketed paste.
- **Verification for 33.** [Window trials](../../../apps/desktop/tests/window/reopen.rs)
  check stale queue removal and retry while keeping a draft. The
  [history trial](../../../apps/desktop/tests/window/history.rs) checks refresh,
  switching chats, declining an action, changing what the chat may do and
  sending again during a local model check. The
  [access trial](../../../apps/desktop/tests/window/access.rs) changes it
  behind the question, and [model tests](../../../apps/desktop/src/models/list.rs)
  cover each such change.
  [Agent tests](../../../apps/desktop/src/agent/tests.rs) cover lost results after
  the visible step limit. [Recovery tests](../../../apps/desktop/src/drafts/tests.rs),
  [filename tests](../../../apps/desktop/src/files/rank.rs) and
  [terminal tests](../../../apps/desktop/src/terminal/session/tests.rs) cover the file,
  ranking and paste cases.

- **63.** Send queued follow-ups in order, one after each turn that finishes,
      also in chats off screen. Pause after a failed or stopped turn, a
      refused action, an unknown outcome or a failed send, and when the
      user stops a message that waits. Wait for
      reviews, dialogs, an edited message and other turns in the folder.
      Never widen a permission, change a draft or send a recovered
      message before the user starts the queue.
- **Verification for 63.** [Queue tests](../../../apps/desktop/src/work/queue/tests.rs)
  cover each kind of ending, edited and dropped messages, recovered
  queues, a busy folder and a chat without a permission. They also check
  that a message is in its turn's folder before it leaves the queue, and
  that this folder stays until the message is back in the queue's copy.
  [Agent tests](../../../apps/desktop/src/agent/tests.rs) cover a stop that comes
  too late and a refusal hidden by a tool error. The
  [window trial](../../../apps/desktop/tests/window/access.rs) sends off screen
  beside two drafts and from another project. It also covers Stop, an open
  dialog, a changed provider, a refused action and an engine that cannot
  start. The
  [history trial](../../../apps/desktop/tests/window/history.rs) keeps a message
  that is taken back or fails the model check.
  The queue tests also cover switching agents during a check, going
  back and keeping the first message after a failed start.
  [Recovery across versions](../../../apps/desktop/src/drafts/queues/tests/agents.rs)
  covers a missing agent ID, two recovery files, a chat with more than
  eight recovered messages and a restart with both files at capacity.
  It checks a crash between writes for unsaved chats, including repeated
  messages and partial matches, and saving Axio’s own messages with
  an unreadable file for other agents. A failed chat deletion restores
  the copies from both files with recovery on or off. Tests delete
  and restore queues of ten and sixteen messages before recovery.
  They also check that a partial save cannot bring back a sent message
  and that an unreadable copy still shows as **Copies found** after deletion.
  [Delivery tests](../../../apps/desktop/src/agent/start/tests.rs)
  keep the queue paused when delivery is uncertain and preserve a
  confirmed receipt if the next event cannot be read.
