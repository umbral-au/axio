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

The [project prompt](../../../apps/desktop/src/picker/paths.rs) accepts file names
from a file picker or a drop. AppKit intercepts file drags before the
text view can insert an absolute path. The portable view checks the
release position even after keyboard input. During a file drag, metadata
checks wait for the drop. A worker validates the list, then the window
rechecks the project, chat, editor revision and selection before a single
undoable replacement. No content enters the draft from these files.
