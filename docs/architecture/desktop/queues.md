# Follow-up queues

For how a turn starts and ends, see [agent turns](agent-turns.md).

Each open chat can hold eight follow-ups of up to 64 KiB each in memory.
The [list of follow-ups](../../../apps/desktop/src/turns/queue.rs) searches only the open chat’s
entries. Each mutation replaces a shared identity token. Loading or
reordering checks that token and the visible result before changing the
chat. Removal rechecks the selection after confirmation and rolls back
if updating the recovery file fails. Retry links identify the latest
unfinished turn by its run ID. Loading also requires an empty draft.
Activity can filter on queue
presence without indexing pending messages.

The work loop [sends the first follow-up](../../../apps/desktop/src/work/queue.rs)
of a chat after a turn that finished, on screen or not. A failed or
stopped turn, a refused action or one with an unknown outcome pauses the
queue. So does Stop while a message waits, or any reason one cannot go.
Before sending, Axio checks the model off the main thread, then rechecks
the queue, folder, open dialogs and the permission agreed for that
provider. It never asks for or widens a permission in the background.
The message leaves the queue and its recovery copy before the engine
starts, and returns to both if the engine cannot start. After a crash it
can be lost but not sent twice. A message loaded for editing holds back
those behind it.

[Follow-up recovery](../../../apps/desktop/src/drafts/queues.rs) has separate consent,
a separate lease and a seven-day lifetime per item. A saved session hash
associates pending messages with their chat. Recovery checks capacity
before merging, leaves the composer alone and keeps the queue paused
until the user starts it. Unsaved queues return in new chats. Draft
snapshots exclude the queue.
