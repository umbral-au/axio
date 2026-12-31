# Projects and recovery

For messages waiting to be sent, see [Queue follow-ups](queues.md#queue-follow-ups).

## Open where you left off

Choose **Open where I left off…** on the start screen or in Settings.
After you confirm, each launch opens the projects you had open, in the
same order and with the same one on screen. Each returns to its open
saved chat, tabs, layout and unsent drafts. The other chats you had open
are listed in the sidebar as you left them. A mark and a word show how the
last turn ended here until you have read it. Click one to open it. The chat
on screen is among them if Axio could not read it. There is
nothing to set up per project. It is off until you choose it.

If you close Axio while this is off and would lose drafts or edits in a
project, the question also offers **Keep and quit**. That turns this on,
copies your work and closes. Axio asks again about anything it cannot copy.

Opening never sends a prompt, starts an agent or terminal, runs Git
writes or saves your edits. A draft in the chat on screen returns to that
chat. Drafts in other chats open in separate unsent chats. File edits
follow the [recovery rules](#opt-in-to-project-recovery).
[Queued follow-ups](queues.md#queue-follow-ups) keep their own choice.

This one choice turns on **Drafts + layout** recovery, with its limits
and expiry, for every project you open. Each worktree counts as one. If
the next window would leave a new worktree out, Axio says so before it
creates it. Axio also keeps a list of up to
32 open projects in `desktop/recent/open` under the Axio data folder. The
list holds folder paths, which project was on screen and when you last used
each one. For up to 64 open chats per project it holds a hash of the
session ID, how the last turn ended, whether you had read it and when the
chat was last open. The draft in an open saved chat records the same hash. Axio checks the list
every two seconds and saves it when it changes, and again when you quit.
A project that you remove leaves it at once. A crash can lose the latest
other changes.
A project leaves the list when you close it, or after seven days without
opening. So does a chat that you have not opened for seven days. The list has the same
[storage protections](#opt-in-to-project-recovery) as recovery copies,
which are **unencrypted text** on macOS and Linux.

Quitting no longer asks about drafts and edits that have a copy. A copy
lasts seven days from your last change to that draft, or from when you
queued a follow-up, so quitting still asks once one is three days old. It
also asks about the scratchpad, skipped drafts, follow-ups without a copy,
open terminals and [agents at work](agent-turns.md#keep-agents-working-after-you-quit).

- **A folder is missing, moved or slow.** The other projects open
  without it. After ten seconds at most, Axio names the folder it
  skipped. It tries again at the next launch, or when you choose
  **Open again** on the start screen.
- **You write before the saved chat has loaded.** Axio keeps the draft
  and won't send or queue it yet. It moves into the chat once that loads.
- **You start Axio with a folder.** That folder is on screen and your
  other projects open beside it.
- **Another copy of Axio is open.** The first window keeps your place.
  The second opens to the start screen and keeps no list.
- **Axio stopped while opening your projects.** The next launch waits on
  the start screen until you choose **Open again**.

To keep less for one project, use [Draft Recovery](#opt-in-to-project-recovery)
there. That choice lasts until you close the project. To stop, choose
the setting again. Either choice deletes the list and stops new copies.
**Turn off, keep copies** leaves the copies made so far, which you can
recover or delete with Draft Recovery in each project. Copying goes on
only where you chose Draft Recovery yourself since the project opened.
**Turn off and delete copies** deletes the drafts and layouts kept for
every project, open or closed, including any you turned on yourself. Open
work stays in the window either way.

## Resume a project

Use this to keep a shortcut to one project without
[opening everything where you left off](#open-where-you-left-off).

Open a folder and choose **Settings → Projects → Remember this project…**. Confirm
the folder and, if present, the current saved chat. On the start screen,
choose **Resume** or **All recent…**. The command palette also offers
**Resume recent project…**. Type a folder name in **Search recent projects**
to narrow the list. Selecting a shortcut opens the project and
restores existing draft and layout copies within their original scope.
Choose **Recover follow-ups…** separately for [queued messages](queues.md#queue-follow-ups).
Use [Drafts + layout](#opt-in-to-project-recovery) to return to your tabs
and cursor positions. No terminal or agent starts. A saved
chat can load while you edit a file. A new or recovered draft takes priority.
Recovered prompts open in separate chats. To continue an earlier conversation,
open that saved chat and [move the draft there](chats.md#move-a-draft-to-another-chat)
before sending.

**Resume all remembered projects** in the recent projects list opens valid shortcuts
together, most recent last. Each project can return to its remembered
chat while you work in another project. To leave a project without removing its
shortcuts, chat names and pins or recovery copies, finish its tasks,
exit its terminal and choose **Close project…**. Save work that recovery
does not cover first.

Remembering a folder is optional. The eight newest shortcuts contain
absolute paths, timestamps and, where applicable, a hash of the session
ID. They live in `desktop/recent` under the Axio data folder, with the
same [storage protections](#opt-in-to-project-recovery) as recovery copies.
The list opens without checking those folders. **Update recent project…**
refreshes the shortcut for seven days and replaces the chat reference
with your current choice. Axio prunes expired entries when it next reads
the list. **Forget** in Settings removes the shortcut alone.

## Keep a draft across restarts

Choose **File → Save Draft Copy…** to save your prompt or scratchpad
without clearing it, even while a file is open. For file edits use
**Save Copy…**. Pick a new, nonhidden `.md` or `.txt` file outside the
project if you want to keep it out of source control. These are plain
text files created with owner-only permissions. You control their
location and deletion. Automatic copies are off by default. To have every
project come back by itself, choose
[Open where I left off](#open-where-you-left-off).

Choose **File → Recover Draft…** in an empty prompt or **Recover File
Edits…** in an unmodified editor. Pick a regular UTF-8 text copy up to
1 MiB. Axio rejects symbolic links, empty files, and binary data. If
the destination changed while the picker was open, try again. Recovery
is an undoable edit. It never sends a prompt or writes to the open file.

### Opt in to project recovery

**File → Draft Recovery…** asks before keeping copies for the current
project in this window. Choose **Drafts only** for unsent prompts and
unsaved edits. **Drafts + layout** also records up to 16 visible file
tabs, their order, the active file and cursor positions. It also has
the sidebar, pane sizes and text size, which come back only until you
[choose one yourself](settings.md#what-axio-keeps). It keeps the active tab and the most recently opened
eligible tabs. Clean file contents stay out of the recovery copy.
When enabled, Axio checks for edits about every
two seconds and again on window close or application quit. Older background saves
cannot replace a newer recovery copy. A crash can lose the
latest changes. The sidebar reports failures and skipped drafts.
Axio shows reasons for up to three skipped items and counts the rest.
Sensitive-looking paths are counted without displaying their names.
An empty drafts-only snapshot can keep the recovery choice for seven
days even after a clean close. It contains no draft text or tab list.
Scratchpad, replies, undo history and terminal output stay out of these
copies. A submitted prompt can remain in the last snapshot until the
engine acknowledges it and the next check finishes. If a turn fails to
start, its unsent question and a newer draft can both be recovered as
separate drafts within the same storage limits.

Copies include relative file paths and live under `desktop/drafts` in the
[Axio data folder](../../../crates/axio-io/src/places.rs). On macOS and Linux,
Axio stores **unencrypted text** in owner-only folders and files. On Windows,
Axio uses DPAPI for the current user and refuses a plaintext fallback. Other programs running as
you and system backups may read them. Axio skips likely credentials
and sensitive filenames, but detection is imperfect. Ordinary source
code can also be skipped. For example, a long identifier or a field
named `token` can look like a credential. Axio recognises some of these
patterns in Rust code. Keep recovery off for sensitive work.
Each project can keep up to 128 drafts and 4 MiB
of text, with 64 KiB per prompt and 1 MiB per file.

Reopen the same folder and choose **Recover workspace…**. Restore
drafts alone, include the layout or delete the copies. Restoring a
layout reads clean tabs from disk again, skips unavailable files and
adjusts cursors to fit. It never restarts a shell or agent. Choosing
drafts alone discards any stored layout. Recovered prompts start in separate unsent chats. Recovered
file edits open in memory. If the recovered text already matches a file
you saved just before a crash, it opens clean. If the file changed on
disk, save a copy or reload it. If an open file has disappeared, save a
copy of the open tab first. Axio protects that text from replacement
during recovery and asks before you discard it, even without edits.
Copies expire seven days after the last change to that
draft. The layout expires separately after seven days without a
layout change. Axio removes expired copies while recovery is active or on the
next open of that project. They can remain on disk until then.

Choose **Draft recovery…** in Commands to open **Manage draft recovery**
and change whether the layout is included.
**Turn off and delete** removes the recovery copies and leaves your
edits open.
**File → Remove Project…** also discards the project’s open chats, edits,
follow-up copies, recent shortcut and the names and pins of its chats after confirmation. Finish active
work and exit its shell first.
Project files, manually saved copies and saved sessions stay on disk.
