# Changes, commits and pull requests

For starting work in a separate folder, see [Git worktrees](worktrees.md).

## Work beside a chat

Use **Files** or **Changes** to open a pane beside the conversation. It
takes half of the space until you drag the divider. In a narrow window,
choose **Back to chat** to return to the conversation. **⌘L** focuses the
prompt and keeps the pane open when the window has room for both. **⌘W**
closes the pane.

If the window gets too narrow for both while you type in the chat, for
example because the sidebar opens, the chat stays in front and the pane
makes way. Files stay open with their edits, and the pane comes back once
there is room again, unless you opened another one meanwhile. If you are
working in the pane, that stays in front instead.

**Terminal** opens below the workspace and stays with the project.

Axio checks the visible file in the background when you return to
the window or project, close another project, reveal the editor, finish
an agent turn or submit a terminal command. If you have no edits, Axio
reloads changed text with a notice. The visible row and cursor follow
unchanged text when lines move. The cursor also follows changes when you
return to another tab.
If an edit spans the cursor, Axio uses the nearest available line and
column. A selection survives when the text changes entirely before or after it.
These checks run on events. A background write or a long-running
Windows command can finish later. Returning to the window checks again.

**Changes** separates two comparisons.

- **Unsaved edits** compares each draft with the last loaded or saved
  copy. You can review drafts even outside a Git repository. If a file
  with unsaved edits changes on disk, Axio keeps your edits and warns
  you. **Review** compares them with the changed version on disk.
  Choose **Save copy…** before **Reload** to keep both versions.
  Missing or unreadable files keep their last available text.
  In **Review**, the margin shows additions (+), removals (−) and
  **EOF** for a line with no final line break. Find and Copy use the
  displayed text without the margin. Selecting across a replacement
  includes both its old and new lines. Choose **Edit** to return to
  the draft with its undo history intact.
- In a Git working tree, **All changes** shows every file that differs
  from the last commit, new files included. Each row says **New**,
  **Changed** or **Deleted**. Expand a file to inspect its patch.
  Files that Git ignores are not listed. Neither is work that is already
  committed, also when an agent committed it. Find that in **History…**
  or **Compare…**.

Changes compares again by itself when you open it, when an agent
finishes a step that can write files, and when a turn ends. Your open
patch, page, scroll position and focus stay. If the file you are reading
changes again, you keep the patch you have, marked out of date, until you
close it or choose **Refresh**. The list is also marked out of date after
you save a file or submit a command in the terminal. Typing without
pressing Return leaves it alone. Refresh yourself after switching
branches or changing files elsewhere while Changes is open.

Choose what to review in Changes.

| View | What it compares |
| --- | --- |
| All changes | Tracked and new files on disk with HEAD, including staged deletions |
| Staged | The Git index with HEAD, even if later edits cancel out the staged change |
| Unstaged | Saved working files with the Git index |
| Compare… | Tracked files on disk with the commit shared with a local branch |
| History… | One saved commit with its first parent, or an initial commit with an empty tree |

**Review tracked files** and **Review untracked files** in Commands show
one half of All changes, for a list too long to read at once. A view you
choose stays until you choose another. A file that left the index but is
still on disk has two rows, one deleted and one new, as in `git status`.

Choose **Compare with branch…** in Commands to see the same comparison.
It includes your branch's commits and saved edits. Changes made only on
the other branch after the split stay out. Unsaved editor text stays
in its tab. Choose **All changes** to return to a comparison with HEAD.
Reopen the branch list if the chosen branch moves. Axio needs a single
merge base and up to 1,000 local branches with visible names.

For new files, Axio skips its data folder and linked, binary, oversized or
sensitive-looking files. Hidden files stay out of every list. The view says
how many changes it leaves out and why. The green tick appears only when
nothing changed and nothing was left out. Secret detection can miss
sensitive text or hide ordinary files.
Use the command palette to switch comparisons from the keyboard.
**Open working copy** opens the file on disk. Browsing comparisons
leaves the Git index alone. [Stage and commit](#stage-and-commit)
require separate confirmation.

Expand a file to see old and new line numbers. Click a line with a new
number to open it in the editor. **Jump to line** (or **Jump to changed
line** in Commands) searches added lines by path, line number or text.
It searches the first 1,000 readable additions, using up to 160 characters
per line, and lists up to 80 matches. A jump requires the saved file to match
the right side of the comparison, with no unsaved edits. For a staged
patch, later edits on disk can prevent a jump.

To ask about one change, click the chat bubble on an added or removed
line. Axio quotes the text in your draft with the file, comparison and
old or new line number. Add your question, quote another line or undo
the insertion. Nothing is sent. Shortened lines have no button. Refresh
an outdated comparison first. Check the quote before sending because
sensitive text detection can miss things.

Choose **Add patch to draft** on an expanded file to append a labelled
snapshot of that file's patch, including deletions and context. Undo
removes it in one step. This requires a complete text preview with no
shortened lines and a draft under the 64 KiB limit. Refresh a comparison
marked stale first. The snapshot reflects the last comparison, even if
another program has since changed the file. Check for sensitive content
before sending. Axio can miss secrets.

The comparison only counts changed hidden files and can miss submodule
or mode-only changes. Unstaged ignores a difference consisting only of
CRLF conversion when the repository settings or text attributes explain
it. Other comparisons use raw bytes. Personal settings and filters can
make Git's own diff look different. Large comparisons may be partial.
The view lists up to 500 changes and says how many files are left out.
Binary files and files over 1 MiB have no text preview.

A long file shows only what changed in it, as a short one does. If two
versions have thousands of differences, the patch can be longer than it
has to be. It always leads from the old text to the new one.

A patch over 400 lines opens in pages. Use **Previous lines** and **Next
lines** above or below the patch, or **Next patch lines** in Commands.
You can comment on any line of the page you are reading. **Refresh**
returns to the same page if the file's patch is the same and closes the
patch if it changed. You can stage and commit a patch of any number of
pages. **Add patch to draft** still needs it to fit on one page. If
either version of the file may contain credentials, only the first page
is shown and **Jump to line** leaves out the rest. This check can miss
secrets or hide ordinary files.

### Review a commit

Choose **History…** in Changes or **Review a commit…** in Commands.
Search up to 100 recent commits by title, date or commit ID. Type part
of a title or move the selection, then press Return. You can also
click a result. Opening a subfolder limits history to that folder.

Changes shows the selected commit and its first parent. For a merge
this shows what the merge brought into the first parent. An initial
commit shows new files. If a shallow checkout lacks the parent, Axio
asks you to check the checkout. It never downloads history.

Expand a file to read its patch. **Add patch to draft** and line comments put
a labelled snapshot in the draft for review. Staged changes, later
edits and unsaved buffers stay separate. Choose **All changes** to return
to your working files. History never checks out a commit, stages a file
or creates a commit.

The picker hides long, sensitive-looking or misleading titles. The
preview skips hidden paths and screens both sides for likely secrets.
Review the text before sharing it. Detection can miss sensitive text.
If the selected commit leaves the recent list, reopen History.

### Stage and commit

1. In **Changes**, choose **Unstaged** for an existing file or **All
   changes** for a new one. Expand it and choose **Stage file…**. This
   takes the entire saved file, including a deletion. To undo staging,
   expand it in **Staged** and choose **Unstage file…**. Both actions
   leave your working copy alone. If the staged version has its own
   edits, either action can lose them. Cancel to keep that version.
2. Read **Staged** to see what would go into the commit. Choose
   **Commit staged changes…** and enter a one-line message of up to
   200 characters. Review the branch, identity and list of files. Return
   cancels at the confirmation and keeps your message. Choose
   **Commit locally** to proceed. A commit stays on this computer until
   you [push it](#push-and-open-a-pull-request).
3. These actions also appear in **Commands** in the same views.
   **Commit staged changes…** appears only when you can commit.
   Refresh after external changes. Finish active agent turns and save
   edits to the files you want to review. Use a terminal for individual
   hunks, unresolved conflicts, a detached HEAD, hidden paths, new
   executables and binary changes. Before the first commit, Git must
   support `show-ref --exists`.

Axio stages and commits only what it can show you in full. A line over
1,000 bytes appears shortened, so a file with one, such as minified
code, needs a terminal. So does a file whose later pages are hidden
because it may contain credentials. Changes says why a file cannot be
staged in place of its button, and why Staged cannot be committed beside
**Commit staged changes…**. It names the file, or the first one and how
many more there are.

Only confirm in repositories you trust. Confirmed actions use Git's
normal settings. Filters, hooks and signing programs can run, change
the result or refuse the operation. Interactive signing may require
a terminal. Credential detection can miss secrets or flag ordinary
code. Check the patch yourself.

Axio checks the selection before confirmation and the Git state again
before writing. Other programs can still make changes while Git runs.
If Git times out or the result is uncertain, check `git status` and
`git log` before retrying. Axio never retries a write automatically or
removes an existing lock.

### See a pull request

Axio uses GitHub's own program, `gh`, and your sign-in there. Install it
from [cli.github.com](https://cli.github.com) and run `gh auth login` in a
terminal first. If you are signed out, **Sign in in the terminal…** opens
a new tab with the command typed, and you press Return. On Windows, Axio
shows the command with **Copy** instead, for a terminal outside Axio, since
its own tab lacks what `gh` needs there. Axio never reads or keeps the
token. A sign-in that exists only as `GH_TOKEN` or `GITHUB_TOKEN` does not
count, because Axio passes neither on.

The first row of **Changes** names your branch. Choose **Open pull
request…**. Nothing in the project asks GitHub anything before this click.
Axio then finds the remote, asks `gh` who is signed in and reads what
GitHub has. If several remotes are possible, choose one. A pull request
that is already there shows in the row. If there is something to push or
open, Axio [shows it to you first](#push-and-open-a-pull-request) and
sends nothing yet.

The row shows the pull request, its state, its checks and what stands in
the way, for example "#12 Fix the tide table · Open · 1 check failing on
1a2b3c4d5e · Changes requested". The checks belong to the commit named
there. The failed checks are named below it. **Open in browser** opens the
page of that pull request, and the buttons for failed checks open pages of
the same repository. A check with a page anywhere else is named without a
button. If GitHub has commits that you lack, the row says so.

The same actions are in **Commands**. **Read pull request again** asks at
once, and so does Axio after a push that did not go to the end. On its own
it reads the state at most once a minute for all your projects together,
only while its window is in front, and less often when nothing changes or
GitHub does not answer. If you switch to a branch that goes somewhere
else, it asks nothing until you click again. Closing the project or Axio
ends a question to GitHub that is still open.

A host alias from your SSH settings is not recognised as GitHub. Axio
leaves a remote alone if it is a mirror, has several addresses, reads from
one repository and pushes to another, or has an address with unusual signs
before the server's name.

### Push and open a pull request

1. Choose **Open pull request…** in the first row of **Changes**, or
   **Push 1 commit…** if the branch has a pull request already.
2. Read what would leave this computer: from which folder and branch, to
   which repository and whether it is public, the exact commit, the
   commits that go out, the branch they should be merged into and the
   changed files that stay behind. A commit counts as going out unless
   your branch or the main branch on GitHub has it right now. If this
   computer lacks the newest commit there, the number says "at least". In
   a fork, the pull request opens in the repository yours was forked from.
3. For a new pull request, edit the title and text, which come from your
   commits. It opens as a draft unless you turn off **As a draft**. Then
   choose **Push and open…**, or press ⌘↩ (Ctrl+Enter). Escape goes back
   and keeps what you typed until you close the project.
4. Answer the question. The keyboard starts on **Cancel** there, so Space
   or Return alone sends nothing.

Axio pushes your branch up to the commit you reviewed, never a later one,
to a branch of the same name. Push options and signing from your Git
settings stay out of it. It never forces, deletes or pushes tags, and it
does not push the branch that pull requests go into. If GitHub has commits
that you lack, it changes nothing and says so. Merging, closing and
commenting stay on GitHub.

If a `pre-push` hook would run, the review names it, because Git runs it
with all your rights. That includes one in a folder set with
`core.hooksPath` and one from your Git settings. Git's own sign-in and SSH
programs, such as those in `credential.helper` and `core.sshCommand`, run
with your rights too, already when Axio reads the remote, as with any
`git push`. The review doesn't name them.

Right before the push, Axio looks once more. If the hook, the branch or
the remote changed after the review, it pushes nothing and asks you to look
again. The same goes if `gh` uses another account by then, or if GitHub
says something else about the repository: whether it is public, its default
branch or the one it was forked from.

A push can take up to 10 minutes, and **Stop** ends it. After a stop or an
error, Axio asks the remote whether the commits arrived, and GitHub
whether the pull request was opened. If it cannot tell, it says so. **Look
again** starts over with what GitHub has. If the commits arrived and only
the pull request is missing, **Try again** looks for one first and then
opens it, without a second question unless you changed the words. Commits
and new agent turns in the project wait for a push, and so does closing
the window.

SSH and HTTPS remotes work if `git push` needs no question in a terminal.
For HTTPS, `gh auth setup-git` sets that up.
