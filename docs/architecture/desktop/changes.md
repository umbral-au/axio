# Changes and comparisons

For how Desktop creates and removes worktrees, see [worktrees](worktrees.md).

The read-only [change inspector](../../../crates/axio-git/src/changes.rs) compares stored Git blobs
from HEAD or the index with each other or with files on disk. A
[branch comparison](../../../crates/axio-git/src/changes/branches.rs) instead reads
the tree at the single merge base of HEAD and a chosen local branch.
The branch and commit stay with each patch and line choice. The inspector
sizes index objects before fetching them and leaves Git filters disabled.
Changed hidden files are compared last, so they never use up a limit that
a listed file needs, and are only counted.

One [worker per project](../../../apps/desktop/src/changes/compare.rs)
reads Git for Changes. Opening the pane, a finished tool step that may have
written and the end of a turn mark the snapshot out of date and ask for
a refresh. No timer does. A request made during a read starts when it
ends, and a view chosen meanwhile replaces that read's result. A refresh
swaps the snapshot behind the list. The [Changes view](../../../apps/desktop/src/ui/changes_view.rs)
keeps the file being read in place. If that file's patch changed, the old snapshot stays,
marked out of date, and nothing in it can be staged or quoted.

[Commit history](../../../crates/axio-git/src/changes/history.rs) lists up to 100
commits reachable from HEAD and rechecks the selected full ID. For a
subfolder, both the log and the diff are scoped to that folder. A raw
commit header distinguishes an initial commit from a missing parent.
The reader compares the selected tree with its first parent using
object IDs and the inspector’s bounded blob reads. A historical patch
and its comments carry their commit identity. They have no working
file stamp and cannot become staging or commit targets.

The [Git confirmation flow](../../../apps/desktop/src/changes/review.rs) checks
a fresh comparison against the project, scope and file contents on
screen. [Staging](../../../crates/axio-git/src/changes/stage.rs) changes one index
entry. A [local commit](../../../crates/axio-git/src/changes/commit.rs) covers the
entire staged set, including paths the inspector could have omitted.
It refuses a set that cannot be shown. Both operations repeat their
checks on a worker before calling the [writer](../../../crates/axio-git/src/changes/write.rs).
No agent action or speech command can confirm them. Unlike comparison,
confirmed Git operations allow normal hooks, filters and signing.
These programs are trusted. Git takes its own locks after the final
check, so a concurrent edit is still possible. Check the result,
report uncertainty and never retry a write automatically.

The [patch navigator](../../../apps/desktop/src/changes/navigation.rs) maps Git's
line numbers to the editor's line breaks and verifies the file contents
before switching tabs. Adding an expanded patch to a draft checks the
project, chat, comparison, path and patch digest again before insertion.
**All changes** and the untracked view list nonignored new files with one
further Git call and read eligible local text through the same guarded
file reader. One function adds new files to either list, so both screen
them alike. Together the files of a combined list share the limits on
files and patch text. The snapshot counts what it leaves out, and only
an empty one that left nothing out counts as unchanged. Unsaved edits have
a separate comparison against the editor's last loaded or saved text.
It uses the same line alignment as Git previews. After trimming a shared
prefix and suffix, both compare at most two million pairs of lines in
the longest common subsequence calculation. For larger inputs a linear
pass preserves exact matches aligned from the start or end, choosing
the side with more matches. Draft review passes source text and line
markers separately to both editors. Copy and Find operate on the text.

The latest finished agent turn can link to all project changes after
a successful write. The conversation rechecks its run ID and opens the
existing project comparison on request, including other saved edits.
The [shortcut guide](../../../apps/desktop/src/picker/shortcuts.rs) renders the active
build’s GPUI bindings. The picker provides no executable choice in this
view.
