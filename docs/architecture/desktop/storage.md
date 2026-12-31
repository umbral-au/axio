# Desktop storage and recovery

For the separate store for follow-ups, see [queues](queues.md).

[Draft recovery](../../../apps/desktop/src/drafts/recovery.rs) is off by default. When enabled,
it [stores unsent prompts and unsaved file edits](../../../apps/desktop/src/storage/drafts.rs)
separately from CLI sessions. [Restoring a copy](../../../apps/desktop/src/drafts/restore.rs)
opens an unsent draft or an unsaved buffer. Optional
[layout metadata](../../../apps/desktop/src/storage/layout.rs) shares the same lease,
atomic write and deletion rules. It expires independently and contains
relative paths, positions, pane dimensions and text size. Restoring
a layout cannot start a command. Restoring clean
tabs rechecks them against the open project. See the
[recovery guide](../../../apps/desktop/docs/recovery.md#opt-in-to-project-recovery) for retention,
storage protections and deletion. A sequence number assigned at capture
keeps a delayed worker from replacing a newer recovery snapshot, even
when the layout preference has changed back to its previous value.
An unacknowledged prompt has a separate recovery slot so a new draft
cannot replace it. The native macOS editor routes system Quit through
the workspace window's close check before AppKit begins termination.
Window close and application quit flush the latest capture. Closing a
project keeps the stores, while removing it erases the local project
records. [Presentation preferences](../../../apps/desktop/src/storage/preferences.rs)
are written one by one as somebody chooses them. That changes only the
chosen names in the document on disk, so what another version keeps there
stays. A choice that can't be written isn't tried again later, because
another window may have kept a newer one. A mark in the file says that
its sizes count and no longer those in a project's layout. The choice that
adds the mark also writes every size as it is on screen. Those are the
defaults if the file couldn't be read at the start, even over sizes that
an earlier version saved. The file contains no paths, credentials,
transcript or microphone grants.

[Recent projects](../../../apps/desktop/src/storage/recent.rs) keeps at most eight
explicitly requested paths and optional saved session hashes for seven
days. This separate index uses the same protected store under
`desktop/recent/index`. Listing reads only the index. Selecting a shortcut
rechecks membership, expiry and the canonical path before opening the
folder. Existing recovery keeps its scope. History loads through the
bounded saved-session protocol. A delayed result cannot replace a draft,
take focus from a file or start an agent.

[Opening where the last window stopped](../../../apps/desktop/src/drafts/place.rs)
is one separate opt-in. The file under `desktop/recent/open` is the
choice, and holds the ordered open projects, what to keep for each and up
to 64 of its open chats: a hash of the session, how the last turn ended and
whether that was read. Those chats are listed again from their session
hashes, and only a click opens one. So is a chat that the launch could not
read, while an empty one stands in for it. A chat that nobody opens keeps its
place in the list for seven days. Closing the window offers the same choice when
it would lose work that a copy can keep.
Its lease lasts as long as the window, so a second copy can neither read
nor replace it. Drafts and layouts stay in the draft store. While the
choice is on, every opened project joins that store, and the draft of the
selected chat records a hash of its session. That link and the text are
one atomic write, so a draft can only return to its own chat. At launch
each project gets its slot first. One thread per folder lists it and
reads its kept files before the window opens it, and the window waits at
most ten seconds. A skipped folder keeps its entry until it expires.
Removing a project writes the list at once, and Axio says so if that fails. A
flag written before opening and cleared by the next save stops a project
that crashes the app from doing so at every launch.
