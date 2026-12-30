# Worktrees

For the steps in the window, see [the worktree guide](../../../apps/desktop/docs/worktrees.md).

[Task creation](../../../apps/desktop/src/worktrees/repository/task.rs) runs only
after the user confirms a new branch, resolved commit and sibling
folder. It repeats the plan before writing, verifies the new Git
registration and fills the worktree separately. A Git lock marks an
incomplete checkout, including after a restart. Axio checks the lock
before unlocking a completed checkout. A late completion
cannot switch a different project. The picker and comparison never
create a checkout merely by selecting a branch.

Each open worktree stays a project of its own in the window, with one
folder, one writer and its own saved state. The
[group module](../../../apps/desktop/src/worktrees/group.rs) only says which open projects a
person sees as one. It reads Git's records without starting Git, follows
them back to the folder they were made for and compares the main folder
with those already open. The sidebar, the keyboard and the lists take
their order and names from there. Nothing saved holds the relation.

[Removing a worktree](../../../apps/desktop/src/worktrees/repository/remove.rs) starts
with a plan that only reads. It accounts for every file on disk against
Git's index, its status and the main folder, and for every commit that
the worktree's own records reach. The plan ends in a verdict and a digest
of all files and records. An ignored file counts as work unless the main
folder has the same one, which every plan compares anew, or its folder
says that a tool fills it again. A plan that cannot see everything has no
digest and is never carried out.

The removal makes the plan again and goes on only if both the verdict and
the digest are the same. It never deletes a file in the folder:

1. Axio looks for programs in the folder a last time. The folder then goes
   to the [system's Trash](../../../apps/desktop/src/worktrees/repository/trash.rs) in
   one move on the same disk. If that fails, everything stays. A write
   that arrives after the last look is in the Trash with the rest. Axio
   compares the identity of what it moved with the folder that it
   reviewed, and moves another one back.
2. Axio looks at Git's record of this one worktree again. It goes only if
   that look worked, blocks nothing and finds what the user agreed to,
   and if nothing is at the old place. Commits count by their full IDs,
   and everything in the record but the index by its bytes.
3. The record goes [aside](../../../apps/desktop/src/worktrees/repository/aside.rs) with
   one rename, into Axio's own folder beside Git's records. There Axio
   compares its bytes with the last look. If they differ it renames the
   record back, and otherwise it marks it as done and deletes it. `git
   worktree remove` would look for the worktree again and delete one that
   has just come back.

What only the record holds does not go to the Trash: commits that nothing
else reaches, staged changes, the worktree's own settings and an
unfinished operation. The second question names these apart.

A stop between the steps needs no journal. The name of a record that is
aside says how far it was, so the next list of worktrees puts it back or
finishes deleting it. If the folder is in the Trash and Git still lists
the worktree, Axio lists it as gone and offers to remove the record alone,
under the same checks.

Before a record goes, Axio notes its branch and commit in the same place.
If the folder comes back, its `.git` file names a record that is missing.
Axio [says so](../../../apps/desktop/src/worktrees/repository/lost.rs) and shows a
command that makes it a worktree again: Git registers a new worktree
without files, and its `.git` file goes to the folder. The command never
checks out a file, so none in the folder changes.

On macOS the move is a call to the system in the app's own Objective-C.
A portable build leaves that out, so it keeps the folder and says so. On
Linux Axio follows the freedesktop Trash specification and renames the
folder into the home Trash or the one at the top of its disk. Windows has
no such move yet, so Axio offers no removal there. Tests hand in a folder
in place of the Trash, and an assertion stops one that forgets to.

Axio makes the empty folder of a new worktree itself and fails if it
exists. Only then does Git fill it, so a folder that somebody else made
never counts as Axio's. Creating a worktree returns a
[record](../../../apps/desktop/src/worktrees/repository/made.rs) of it: the identity and
birth time of the folder and of Git's entry, the branch, the commit and
the project's own Axio settings, there and in the main folder. A set-up
compares it before each step and before the waiting prompt goes out. What
the set-up itself copied is the only change it accepts, and it copies a
file only if its size and hash are the ones from the review. A copy has a
random name until it is complete and then moves to its own without
replacing anything. The command starts in the folder that Axio opened and
compared, wherever its path leads by then. The agent starts by path, so
Axio compares the folder again right before that. A cancel
moves the folder to the Trash by itself only if the record still fits,
the plan is clean and the system can say which programs work there.

The [set-up command](../../../apps/desktop/src/worktrees/repository/setup/group.rs)
leads a session of its own. Its output goes through a pipe and its input
is empty. The session still has a controlling terminal, and Axio holds
the other end. The system therefore hangs up on the command's process
group when Axio is gone, however it ended. A program that ignores the
hang-up or has left the session goes on. Axio shows what a program writes
to that terminal and replies with an end of input, so that a question
fails instead of waiting. A cancel and the start of the command take the
same lock, and so do quitting and the start. Either the command never
starts, or it has started and is stopped.

Before the first copy, Axio [notes](../../../apps/desktop/src/storage/unfinished.rs)
in its own data that the set-up was begun, by the number and birth time of
the folder. The note goes when the set-up worked or the user decided to go
on, so whatever ended Axio in between leaves it for the lists of
worktrees. If the note can't be written, the set-up doesn't begin.

[Sending in a new worktree](../../../apps/desktop/src/worktrees/launch.rs) joins the
model check, task creation and the turn under one confirmation. The
source chat owns the prompt until the engine process has started, or,
after a set-up, until the engine has reported that the turn began. Each
step first checks that the same chat, model choice and prompt are still
open, and otherwise sends nothing. The turn uses the model that was
reviewed. The confirmed permission and provider belong to the new
folder's chat only. The project's committed ask and deny rules apply in
the new folder before it is trusted. A remembered permission is offered
only if the new folder will hold the project's own settings as they are
now. Desktop compares the files with the commit, because `git status`
can be told to pass over them. It compares again once the worktree
exists, before anything is sent. A difference it did not state, or a
file it cannot read, stops the send there.
