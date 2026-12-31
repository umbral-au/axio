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

Every follow-up belongs to the agent chosen when it was queued. No
agent ID means Axio. Changing agents invalidates any check under way
and pauses the queue. Choosing the original agent again still leaves
the queue paused. The user can choose **Send next** with the original
agent or load the message and send it to the current agent. Either
way the new send goes through the usual checks.

An older window can remove its recovery file even when it cannot read
it. [Queue storage](../../../apps/desktop/src/storage/queues.rs) keeps a
queue containing other agents’ messages in `agent-queues.json` under
the same lease as `queues.json`. It writes the new copy before removing
the previous one. After a failure the next save writes again, even
if the queue matches the last complete save. If both files exist,
recovery joins rows with the same saved chat ID, counting each
matching message once across the two copies by its text, time and
agent. For an unsaved chat, all the messages
in one row of `queues.json` must occur in a single unsaved row of
`agent-queues.json`, including repeats. Each row can match only once.
Otherwise both queues stay paused and separate.

Deleting a saved chat before recovery removes all its follow-ups.
If more than eight belong to that chat, each file keeps its own
messages under that chat’s ID. On recovery the first eight return
to the chat and the rest open in a separate paused chat. The two
files also stay separate while their combined count or size exceeds
one file’s limit.
If deleting a chat makes them fit in one file, Axio
keeps the original split in memory until deletion succeeds. That way
it can restore the copies if the chat stays. New copies wait for room.

An unreadable file stays untouched. If that file is
`agent-queues.json`, Axio can still save
its own follow-ups. Messages to other agents stay in the window and
count as unsaved.
