# Git worktrees

For reviewing and committing work in the current folder, see [Changes](changes.md).

## Switch worktrees

Open the top folder of a Git working tree, then press ⇧⌘X on macOS or
Ctrl+Shift+X on Windows and Linux. You can also choose **Switch worktree**
in Commands or the branch button in Changes. Search by branch, folder
or the first four or more characters of a commit ID. An exact branch
name comes first. The list includes up to 128 usable entries and shows
up to 80 matches at a time.

**Current** stays here. **In window** switches to an open project with
its own tabs, drafts and terminals. **Open project…** shows the folder
for confirmation. Check the path before accepting. Return alone cancels.
Axio checks that the entry still belongs to the same repository and
still points to the selected commit before opening it. Refresh the list
if it changed.

This uses Git with support for `worktree list --porcelain -z`. It skips
unusable entries and refuses network share paths. A worktree whose folder
is missing is listed as **Folder is gone**, and choosing it only offers
to [remove Git's record](#remove-the-record-of-a-missing-worktree).
Switching doesn't create, remove or check out branches, run project setup
or start an agent.

### Remove the record of a missing worktree

Git keeps a record of each worktree in the repository, also after its
folder is gone. In **Switch worktree** or **Remove worktree…**, choose the
one that says **Folder is gone**. Axio reads the record, changes nothing
yet and then asks.

- **No work is only there.** One question removes the record.
- **Some work isn't saved.** The record can hold commits that no branch,
  tag or remote branch has, staged changes, an unfinished merge or rebase
  and Git settings of this worktree alone. Axio lists them with counts and
  the first names. **Show all names** lists up to 1,000 of a kind in full.
  If there are more, the button is called **Show more names**. Removing
  the record takes a second question and deletes that work for good.
- **Axio can't tell**, for example on a network share. It says why, and
  shows the command for a terminal.

Return alone always keeps the record. The branch and stashes stay. Keep
the record if you moved the folder, or if it is on a disk that isn't
connected. Axio never removes the record of a worktree that is locked,
that Git is changing or that holds the history of a submodule.

After your answer Axio reads everything once more and keeps the record if
anything changed or something is at the old place again. Otherwise it
sets the record aside, compares every byte with what it has just read and
only then deletes it. If Axio or the computer stops in between, the next
list of worktrees puts the record back or finishes deleting it. No hook
or filter of the repository runs. On Windows Axio doesn't remove records
yet.

### One project with several worktrees

A linked worktree appears under the project it belongs to while the
project's main folder is open in this window. The sidebar has one heading
for them. Its chats are in one list, pinned ones first and then the
newest. A chat that works in a worktree shows its branch on a second line.
Without a branch it shows the folder's name and **(detached)**.
Search and archived chats cover all of them. So do saved chats while one
of these folders is on screen. A search for the branch finds the
worktree's open chats. A folded heading sums up every chat below it.

The same names appear in Commands, **Activity**, questions about closing
and turns that went on after Axio closed: the project, the branch and the
chat. The button below the prompt shows the branch a chat works on, so
you can check it before you send. **New chat** always starts in the main
folder. To start one beside a worktree's chat, choose
**New chat in this worktree** in Commands. In the same folder a new chat
may do what the chat on screen may. In another folder Axio asks again when
you send.

While a worktree is open, a chat that was never used leaves the list when
you move on. It stays if its folder has unsaved edits, an open terminal or
copies to recover and no other chat leads there. Axio takes back what a
chat without a row was allowed to do.

Each folder keeps its own files, Changes, terminals, drafts and follow-ups.
Agents can work in several worktrees at once. In one folder, only one
agent may change files at a time.

**Close project…** in the main folder closes its worktrees too. Axio asks
once, says how many worktree chats close with it and names each folder
with unsaved work. If an agent works, a terminal is open or Axio still
uses Git in one of them, all stay open and a message names it. In a
worktree's chat, **Close project…** closes that worktree alone. Folders
and branches stay on disk. **Remove Project…** applies to one folder.

Axio reads this from Git's own records right after a folder opens and when
its branch may have changed. On a slow disk the worktree has a heading of
its own until then. Axio doesn't save this, and it never opens a folder
because of it. If the main folder isn't open, or the records don't
belong to the folder, a worktree appears as a project of its own. So does
a submodule.

## Start a task in a worktree

From the top folder of a trusted Git project, choose **New worktree…**
in Changes or **New task worktree…** in Commands. Choose the current
commit or a local branch. Type a new branch name, such as `fix-menu`.
Use up to 100 ASCII letters, digits, dots, hyphens and underscores.
Start with a letter or digit. Git and Windows naming rules also apply.

Review the branch, starting commit and folder. Return alone cancels.
**Create worktree** creates the branch and a new folder with the same
name beside your project. It opens in this window, [under the same
project](#one-project-with-several-worktrees). Your staged files, edits,
drafts and running terminals stay in the original folder. Only committed files go into the new worktree. That
includes the project's own Axio ask and deny rules, which apply there at
once.

Creation requires Git with support for checking attributes against a
commit (`git check-attr --source`). Use a terminal instead if the project
needs checkout filters, custom hooks, a partial clone or setup scripts.
Axio checks for repository programs before writing. It uses local Git
without system and global configuration, so line endings may differ.
Submodule folders stay empty. Axio copies an ignored file or runs an
install only if you [asked for it](#set-up-new-worktrees). To start an
agent with a prompt you have written,
[send it in a new worktree](#send-a-prompt-in-a-new-worktree).

Axio locks the new worktree until Git finishes checking out the files.
If Git stops early, look for **Incomplete checkout** in **Switch worktree**
and inspect `git worktree list`. Check the index and any files before
unlocking it in Git. Switching to an incomplete checkout is blocked.
Axio does not delete the folder or branch.

### Send a prompt in a new worktree

Write a prompt in an idle chat, then choose **Send in a new worktree…**
in Commands. Where there is room, the branch button beside **Send** does
the same. Other chats in the project can keep running.

Axio checks the model and Git, then shows one review:

- The new branch, the current commit it starts from and the new folder.
  Axio suggests a free branch name from the first words of the prompt,
  without paths, links or addresses. It uses `task` if the prompt has no
  usable words or looks like it holds a credential. **Change name…** lets
  you type another name and review again.
- What the agent may do in the new folder. It follows what this chat may
  do. If the chat has no choice yet, or you changed its provider, pick
  one here. Other chats keep their own choice.
- A warning if the project has uncommitted changes or unsaved edits.
  They stay here and the agent will not see them.

Return alone cancels. Confirming creates the worktree, opens it and
starts the turn there. The [limits above](#start-a-task-in-a-worktree)
apply. If you chose files or a command for
[new worktrees](#set-up-new-worktrees), the review names them, and the
agent starts only when all of that has worked. If the folder is already
open in Axio, the turn gets a separate chat when you’ve named, pinned
or set up the current one, even if you haven’t sent a prompt there.

If the prompt came from this chat’s [queue](queues.md#queue-follow-ups), sending
it this way pauses the messages behind it. Choose **Send next** to go on.

The prompt stays in its chat until the agent starts. If the name is
taken, Git stops, the project does not open or the agent does not start,
you are back at the prompt and a message says what was created. If you
move to another chat or project while Axio works, it does not pull you
back and sends nothing.

The project's committed ask and deny rules apply in the new folder too.
Its other `.axio` settings wait until you run `axio` there and trust it.
Settings files that Git ignores, or that you have changed since the last
commit, stay behind. The review says so and always asks what the agent
may do. Axio checks again once the folder exists, and sends nothing if
its settings differ in a way the review did not state. If [draft recovery](recovery.md#opt-in-to-project-recovery) is on for the
project, the review says that it turns on for the new folder too.

### Set up new worktrees

A new worktree has only committed files. If your project needs more,
choose **Set up new worktrees…** in Commands, once per project:

- **Files.** Pick from the single files that Git ignores, or type the
  path of another one, such as `config/dev.local`. Axio copies up to 64
  of them, 64 MB together, from the main folder. It copies only ordinary
  files that Git ignores in both folders, never follows a link and never
  replaces a file. A copy gets its name only when it is complete. If Axio
  crashes in that moment, a part can stay beside it, with a name that
  starts with `.axio-copy-`.
- **One command.** Type it, such as `npm install`. It runs in the new
  folder through your login shell. It cannot ask you anything: a question
  gets an empty answer. It has 15 minutes. What it leaves running ends
  with it. If Axio itself crashes, the system tells the command and its
  programs to stop, as when a terminal closes. A program that ignores
  that, or left the command's session, goes on. Axio does not run
  commands on Windows yet.

Axio keeps the names and the command in its data folder. It never keeps
what the files hold, refuses a command that seems to hold a password or
a key, and never takes either from the repository.

The review before **New worktree…** and **Send in a new worktree…** names
every file and the command. Axio copies a file only if it still holds
what it held then. A list then shows each step and the last
lines of the command, with likely secrets hidden. You can close it and go
on working. Commands opens it again under the name of the branch.
Meanwhile Axio creates and removes no other worktree, and asks you to
wait or cancel before it closes.

If a step fails, the worktree and your prompt stay. Try again from that
step, start the agent anyway or leave it. If you were in another chat
when it finished, your prompt waits until you choose **Start the agent
now**. Before each step, and before the prompt goes out, Axio makes sure
that it is still the same folder on the same branch and commit, and that
the project's own Axio settings are the same there and in the main
folder. If not, it sends nothing. Open the folder and send your prompt
there if you want it as it is. Your prompt leaves the draft only when the
agent's turn has begun. While a set-up waits for your decision, Axio sets
up no other worktree.

If Axio closes before you decide, **Switch worktree** and **Remove
worktree…** mark the worktree with **Set-up not finished**. Axio doesn't
run the command again by itself. The mark goes when you open the
worktree. Axio keeps no path for it, only numbers that tell one folder
from another.

After you cancel, the folder goes to the Trash only if it is still the
one that Axio made, nothing was written into it, it is not open and no
program of yours works in it. If the system can't say which programs do,
it stays. On Windows it always stays. So does the branch, everywhere.

## Remove a worktree

Choose **Remove worktree…** in Commands or at the end of **Switch
worktree**, then pick one. **Remove this worktree…** takes the one on
screen. Axio moves the folder to the Trash and never deletes it.
Afterwards it says how large the folder was. Emptying the Trash frees
that space. On Windows Axio removes nothing yet, also not the record of a
worktree whose folder is gone.

Axio first reads the whole folder and changes nothing. Any other command
cancels that check. It ends in one of three answers:

- **No work is only here.** Every commit is on a branch, a tag or a
  remote branch, and every ignored file is the same in the main folder.
  One question moves the folder and names the ignored files that go.
- **Some work isn’t saved.** Axio lists it with counts and the first
  names: changed, deleted, staged and new files, ignored files, files
  that Git was told to pass over, an unfinished merge or rebase, Git
  settings that only this worktree has, separate repositories, and
  commits that nothing else holds. **Show all names** lists every name in
  full, up to 1,000 of a kind. If there are more, the button is called
  **Show more names**. Moving the folder takes a second question.
- **Axio can’t tell.** It says why, and shows the command for a terminal.
  This happens on a network share, in a repository that uses filters such
  as Git LFS, with more than 500,000 files or after a minute.

Not all of it is in the folder. Git keeps a record of each worktree in
the repository, and Axio removes that too. Commits that nothing else
holds, staged changes, an unfinished operation and the worktree's own Git
settings are only there. The second question lists them apart from the
rest, because the Trash doesn't keep them.

Return alone always keeps the worktree. The branch always stays, and so
do stashes. A commit that you amended or reset on the branch stays in the
branch's own history on this computer, so it does not count as lost. Two
kinds of ignored folder need no second question, and Axio names them with
their size: one that holds a valid `CACHEDIR.TAG`, as many build tools
write, and `node_modules` beside a lock file. A build or an install may
not bring back everything in them, such as your own changes. Those are in
the Trash until you empty it.

Axio never removes the main folder, or a worktree that is in use: while
an agent works in it, a terminal runs in it, a file has unsaved edits or
a message waits there. The same goes for a worktree that is locked, that
holds another worktree or a submodule, or in which another program of
yours runs. If the project is open in this window, it closes first. Its
saved chats stay in Axio’s data folder, but a chat opens only in the
folder it belongs to.

After your answer Axio reads everything once more. If anything changed or
a program works in the folder now, nothing is removed. The folder then
moves in one step. What a program writes into it at that moment is in the
Trash too. If another folder took its place just then, Axio puts that one
back. On Linux Axio uses the Trash of your home folder if it is on the
same disk, and otherwise the one at the top of that disk. It has to be an
ordinary folder of your own. If the folder can't go to the Trash, it
stays where it is and Axio says why. No hook or filter of the repository
runs.

Git's record goes last, as it does for [a worktree whose folder is
gone](#remove-the-record-of-a-missing-worktree). Axio looks at it once
more and keeps it if anything in it changed, if work is only there that
you didn't agree to lose, or if it can't tell.

If Axio or the computer stops halfway, the folder is either still there
or in the Trash. If it is in the Trash, only Git's record is left, and
you can remove that like any other missing worktree's.

### Get a worktree back from the Trash

Put the folder back and open it in Axio. All its files are there, but Git
has no record of it any more, so it shows no changes and can't commit.
Axio says so and shows one command that makes it a worktree again.
**Copy command** puts it on the clipboard. Axio doesn't run it. The
command changes none of your files. What was staged is not staged
afterwards.

The folder gets the branch and commit it had. If that branch is in use
elsewhere, has other commits now or is gone, the command makes a new
branch at the old commit instead and leaves the other one alone. Axio
knows this from two lines that it keeps in the repository's
`axio-worktrees` folder, next to Git's own records. For a folder whose
record something else removed, it takes the branch that has the name of
the folder. If there is none, it says so and shows no command. On Windows
it never shows one. **Get this worktree back…** in Commands shows it all
again.
