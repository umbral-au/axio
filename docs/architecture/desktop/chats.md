# Chats and prompts

For messages waiting to be sent, see [queues](queues.md).

Each project owns its chats, file buffers and terminal. On request the
[history reader](../../../apps/desktop/src/saved/command.rs) runs the bundled CLI's
`sessions` and `sessions export` commands in that folder. It checks the
exact session ID and ready state before export. It checks the returned
ID, format, damage flag and message roles before display. The reader
keeps a 51st ID to check the boundary between adjacent 50-session pages.
It rejects a moved boundary or repeated ID and asks for a refresh.
[Conversation Find](../../../apps/desktop/src/find/pages.rs) initially searches
the visible messages in a paged chat. On an explicit step, a worker
reads the redacted page stream and counts matches on the rendered text
of each question, reply block and fragment using the platform matcher.
The query stays in Desktop. It retains only per-page counts while that
query is open. New turns follow the saved matches once, even though
the same new turns are visible below each page. Changing pages reads
the destination with the same snapshot. A changed query, different
chat, new review or cancelled search cannot navigate on a late result.
The [chat history](../../../apps/desktop/src/chats/history.rs) in the window gives
each result to the project that asked for it and drops a cancelled search.

## Saved pages and turns that came back

A turn that an earlier window started comes back from its folder, and the
saved chat has it too. The [page](../../../apps/desktop/src/chats/page.rs) above
it leaves out each part whose `turn` is the name of that folder, on every
page and in the counts of Find. Text is never compared, since the same
question can come from two windows. The page stays complete in memory, so
a turn that leaves the window, which keeps 100, is on the page again.

A part is left out only if its turn stands whole below, which
[`Answer::whole`](../../../apps/desktop/src/agent/report.rs) decides. The record
was read up to its result, the question is there, and no step, text or
word is missing. The items of a record count from 1 and each has a start
and an end. The result says how many items there were and how many
messages another agent got meanwhile, as the turn's process counted. So a
record that lacks a line of any of them is not whole, and neither is one
whose result does not say it. A turn of more
than 128 steps, one that was cut off before its result and a name that
two turns have stay on the page. In doubt a turn stands twice, as a
message that nobody sees is worse. So a part without a name always stays.
If an update of Axio falls into a turn that goes on, the engine from
before it wrote no name, and that turn stands twice until the window
closes.

A later turn from another window stands above the one that came back. It
is there once and whole, but not in the order of time.

The [project prompt](../../../apps/desktop/src/files/paths.rs) accepts file names
from a file picker or a drop. AppKit intercepts file drags before the
text view can insert an absolute path. The portable view checks the
release position even after keyboard input. During a file drag, metadata
checks wait for the drop. A worker validates the list, then the window
rechecks the project, chat, editor revision and selection before a single
undoable replacement. No content enters the draft from these files.
