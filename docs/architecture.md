# Axio architecture

This page records what is built. The [target architecture](target-architecture.md)
describes the proposed direction.

The `axio` package in `apps/cli` owns arguments, bounded stdin, output, signals
and exit codes. [axio-core](../crates/axio-core/src/lib.rs) owns the
turn, provider invocation, cancellation and outcome, and plans
compaction. The separate
[axio-openai](../crates/axio-openai/src/lib.rs) and
[axio-anthropic](../crates/axio-anthropic/src/lib.rs) packages own
offline wire encoding and decoding: OpenAI Responses and Chat
Completions, and Anthropic Messages. Both use
[axio-wire](../crates/axio-wire/src/lib.rs) to read server-sent events,
check fields and identifiers, and bound request and response sizes.
Completions, and Anthropic Messages.
[axio-models](../crates/axio-models/src/lib.rs) owns the model catalogue,
reasoning levels and usage. The runtime re-exports all three modules.
[axio-runtime](../crates/axio-runtime/src/lib.rs) owns the I/O thread,
the HTTPS transport, the Responses, Messages and Chat Completions
providers, the built-in
Completions, and Anthropic Messages.
[axio-io](../crates/axio-io/src/lib.rs) owns the I/O thread, the HTTPS
transport, the process door, the lock on a folder, the data folders and
the helpers for private files.
[axio-runtime](../crates/axio-runtime/src/lib.rs) owns the Responses,
Messages and Chat Completions providers, the built-in
file tools, the session store, the instruction file loader, the
settings files and trust record and the shell tool.

The [interactive CLI](../apps/cli/src/interactive.rs) uses
[axio-term](../crates/axio-term/src/lib.rs) for inline rendering and
terminal input. The CLI depends on Core and the runtime, and reaches
the codecs through the runtime's providers. Core depends only on
`serde_json` to check tool arguments. The workspace packages share one
`serde_json` to check tool arguments. All eight packages share one
`serde_json` to check tool arguments. All workspace packages share one
lockfile and set `publish = false`.
`serde_json` to check tool arguments. The packages of this workspace
share one lockfile and set `publish = false`.

[axio-agents](../crates/axio-agents/src/lib.rs) drives other coding agents
that a person has installed, which are Claude Code and Codex so far. It has
one module for each agent's protocol. A driver turns the agent's lines and
the person's commands into messages for the agent and events in Axio's own
words. It does no I/O and starts nothing: the caller owns the process and
its pipes, files and time limits, and is a [mode of the
CLI](#turns-of-other-agents). It depends only on `serde_json`. Its docs list
what the caller must do. A driver allows
nothing by itself and never lifts an agent's limits. It answers a request
with exactly what was shown, for one action. A request that the agent did
not describe in full cannot be allowed by hand. Claude Code goes only by
the person's own settings: hooks, rules, tool servers and skills that a
repository brings stay off until a person can agree to them. The project's
`CLAUDE.md` is not loaded either, nor what the person set for that folder
alone. A command that the person's own Codex rules allow, or the rules of a
project they trust in Codex, runs without a question and outside the
sandbox, in every mode, so Codex cannot promise to only read. Its
[tests](../crates/axio-agents/src/tests.rs) run whole turns from made-up
lines and start no agent.

[axio-files](../crates/axio-files/src/lib.rs) opens files without following a
link, and reads them within a limit. It knows which names and texts may
hold a credential, and names a text by its exact bytes. It never starts a
program and doesn't know where Axio keeps its data. Desktop uses it, and
its tests run with the Rust versions of both workspaces.

[axio-git](../crates/axio-git/src/lib.rs) reads what changed in a repository:
files on disk, the index, branches and history. It compares two texts line
by line and writes the patch that [Changes](#desktop) shows. The limits count
steps and not time, so the same texts always give the same patch.
[One file](../crates/axio-git/src/run.rs) starts Git, with an environment of
its own and within a time and a size. Desktop tells the package where Axio
keeps its data, so that no list shows it. Desktop also keeps what stages,
commits or removes something, and every question to the person. The engine
reads Git for a model in its own way, and the two don't know each other.

## Desktop

[Axio Desktop](../apps/desktop/README.md) builds in a separate Cargo workspace.
GPUI owns the window on all three platforms. macOS uses AppKit text
views. Linux and Windows share [Rust text views](../apps/desktop/src/portable/mod.rs)
for the composer, editor, review and conversation.

For each confirmed agent turn the [agent adapter](../apps/desktop/src/agent.rs) starts the bundled
CLI in the project directory and reads its versioned JSON Lines stream.
The CLI owns credentials, tool permissions and session storage. By
default the adapter denies `shell`, `write_file` and `edit_file`. It
checks the final result against the turn and process outcomes.

Each turn has a folder of its own, `runs/ID` in the data folder, as
private as the saved sessions. Desktop writes what to do in `about`, with
a format number, and starts `axio --print --json --strict --desktop-run
ID`, on macOS and Linux in its own process session. On Windows it first
unmarks its own output for child processes, so that nobody who reads that
output waits for the engine. The stream goes to the file `record` and
error output to `errors`. The
[engine](../crates/axio-runtime/src/runs.rs) refuses a folder of another
format and one that was used before, and on macOS and Linux one that
others can open. It then holds `lock` for as long as it lives. The system
releases a lock however its process ends, so a turn that died never looks
alive. Desktop [reads the record](../apps/desktop/src/agent/run/record.rs) from its
start, whether or not this app started the turn, and ignores a last line
that was never finished. It deletes the folder once it has read the
result and no other window is reading it.

Only a lock that was free, in a file an engine had written to, says that a
turn has ended. An error while opening or trying the lock says nothing. The
turn then counts neither as ended nor as never sent, its folder stays, and
Desktop looks again. An error that goes away changes nothing. If it stays
for 3.5 seconds after the user stops the turn, Desktop lets go of the turn,
says that it may still be working and leaves the folder for the next
launch. Quitting waits no longer than that either.

A turn does not need the app that started it. [Closing the
window](../apps/desktop/src/closing.rs) asks whether to keep the turns at work
going, stop them or cancel. It names up to eight and counts the rest. The
answer covers only the turns it counted. One that ends before the answer
keeps its folder for the next launch, unless the window stays open and
shows its result. Keeping them writes `keep` in
each turn's folder, or in none of them if one cannot be written, and the
window then stays open. If the system ends the app without a chance to
ask, the app tells its turns to stop. After a crash or a forced quit they
carry on, but nobody chose that, so none of them changes anything by
itself. A turn of another agent that works without asking
[ends](#turns-of-other-agents) then. On Windows the tests and the [window
trial](../apps/desktop/tests/window/agents.rs)
cover this, but nobody has tried it by hand. A turn started inside a job
that ends its children would end with the app, a log-out may end it
without a result, and nothing checks who else can open its folder.

The next launch [finds each turn](../apps/desktop/src/meanwhile.rs) that no
window follows, reads it from the start and lists it in Activity with how
it ended or what it waits for. A turn returns to its chat, or opens its
project when chosen. The earlier messages load once its engine has let go
of the session. A folder from another version can be named and stopped but
not answered. A window that follows a turn makes a damaged `desktop` file
again. If two apps do that at once, only the later file keeps the name, so
the engine sees only that app. A folder in the file's place is moved aside
and goes with the turn. A turn's folder that still cannot be followed stays
for a week, and for as long as its engine works or its lock cannot be
checked.

While Desktop is open, it can [notify the user](../apps/desktop/src/notify.rs)
about a turn. The [watch](../apps/desktop/src/notify/watch.rs) compares each
chat's state with the last look and gets no text of a chat, so none can
reach a notification. GPUI shows it. On macOS GPUI would ask for the
permission with the first notification, so [Desktop asks
itself](../apps/desktop/src/Notify.m) after a press in Settings and shows
nothing before the answer. It takes clicks from launch on, as one can have
started it, and that asks for nothing. macOS ends a program that calls its
notifications without being an app, so Desktop checks that first.

[`axio runs`](../apps/cli/src/runs.rs) lists the turns that have not ended, oldest
first. A turn is `starting` for up to a minute after Desktop sent it,
`working` while its engine holds `lock`, `waiting` when the last question
in its record has no answer file, and `stopping` once `stop` is there. It
is `unknown` while its lock cannot be checked, whatever else is true of it.
The time of a waiting turn is when its record last grew. `--json` writes
one object per line with `id`, `state`, `doing` (`model`, `tool`, `question`,
`retry`, `compaction` or `end`), `tool` (one of Axio's own tools or
`null`), `project`, `started` and `waiting_since` (RFC 3339, UTC, or
`null`). A [turn of another agent](#turns-of-other-agents) also has
`agent`, its name. Its `tool` is the kind of a step, its `doing` can be
`start` or `background`, and its `waiting_since` is `null` once more was
written after the question. The command prints no prompt, reply, command or
file name, and escapes control and direction characters in `project` and
`agent`. A turn from another version or with a damaged `about` has no
`doing`, and neither has an `unknown` one. `axio runs stop ID` writes `stop`
and waits up to 10 seconds for the lock. It exits 1 if the turn still works
then or cannot be checked, or had already ended, and 2 for an empty ID. The
command cannot answer a question or write `keep`.

The [desktop coordinator](../apps/desktop/src/work.rs) checks the selected
project, chat, session and requested mode before starting a turn. Two
read-only turns can share a project in separate chats. A turn that can
request changes runs alone in that project until its child exits.
Status counts individual turns. Voice navigation requires the current
turn or a single unambiguous running chat in the selected project.

The engine holds the same rule across windows. Before it sends anything it
[locks the folder](../crates/axio-io/src/folders.rs) it works in, by
its real path, with a file in `folders` in the data folder. A turn that may
change files holds the lock alone, and so does every turn of another agent.
Axio's own turns that only read share it. If
another turn has the folder, the new one says so in `errors`, exits 2 and
sends nothing. The lock outlasts a crash of the engine until the
[watcher](#process-door-and-shell-tool) has ended its commands. It covers one folder,
not the ones inside or around it, and only turns that Desktop starts: a
command in a terminal is the user's own hand.

A turn that can change something [asks first](../apps/cli/src/ask/desktop.rs).
Each `desktop.review` event carries a numbered request and, in
`preview`, the full file hunk or foreground command. A hunk may be up to
1 MiB long. In a reviewed turn a longer one is refused, and the model is
told to make the change in smaller parts. A turn that works without
asking makes it, up to the 8 MiB a file may have, and its event has the
first whole lines in `part` and the number of lines left out in
`omitted`, without `preview`. Desktop refuses to read an event with both
or neither, or a part in a reviewed turn. A version of Desktop from
before `part` finds no `preview` and says that it cannot read the turn,
so it never shows a part as the whole.

The answer is a file, `answer-N`, that appears whole and only once, so
the first window to answer decides. The engine waits for it without a
time limit. An answer that was there before its question, that is a link
or that others could have written stops the turn. The engine looks for
`stop` each time after it has read an answer, not only in the thread that
waits for it. So a stop that was there by then wins, also over the yes of
a turn that decides alone, which takes its own answer file back. The
action's result is then `not_run` with the reason `stopped`.

The reply contains the
current integer `request` and boolean `allow`. A refusal can also carry
a `note`, one visible line of at most 1,024 UTF-8 bytes.
Duplicate keys, additional fields, stale numbers and notes on approvals
stop the turn. Desktop screens the note for likely credentials and asks
for confirmation, then checks the same run, request and input again.
The model receives the instruction in the refused tool result. Session
history and full exports can include it. The diagnostic, refusal event
and final refusal summary give only the decision. Both sides
[check the text](../crates/axio-protocol/src/review_text.rs) for invisible formatting
controls, fillers and variation selectors in paths, diffs and commands.
The adapter checks the active run, open review and editor state. An
approval counts only for a request that has been on screen for at least
700 milliseconds, either whole [above its
button](../apps/desktop/src/question.rs) or open in the full view. Above the
button goes a command of up to six rows, or a change of up to twelve lines
that fit without wrapping, in printable ASCII only. A command there also
has no two spaces in a row and no `;`, `&`, `|`, backtick, `$(`, `<(` or
`>(`, not even in quotes. The full view says which of these it was. Any
other command asks a second time after the full view, and so does a change
shown only in part. The time starts again when the request, its text or
folder changes and when the window was not in front. Each request has a
button of its own that takes no press before then, so a
press that began earlier ends nowhere, and a held key does not count. The
CLI checks the rules before asking and rechecks the path and file snapshot
before applying. A denial stands, even in review mode. Closure or an
invalid answer stops the run. Commands have the user's permissions,
including access outside the project. Normal headless invocations keep
their existing stdin and refusal behaviour.

A user can allow a command in one chat. The [chat](../apps/desktop/src/agent.rs)
then keeps its text in memory. When a later question of that chat has the
same text, Desktop writes the approval itself, before it counts or
announces the question. The engine still checks deny rules before it asks,
so a denied command never gets that far. The list isn't saved or copied to
a new chat, and a new choice of what the chat may do empties it. A turn
that works on after Axio closes asks again.

Desktop reads the record line by line, up to 4 MiB each. That holds the
longest hunk with every byte escaped, which the build checks. The record
leaves texts over 4 KiB out of a call's arguments, such as a whole new
file, because Desktop only names what the call is about. A longer line
ends the turn with a reason of its own.

The adapter keeps each message and step of a turn with the item id the
engine gave it. Ids increase in start order, so the
[conversation](../apps/desktop/src/transcript.rs) merges both lists by id, and
keeps doing so once the result arrives. Folding is state of the steps,
set only while the view follows the end, and only the user's own click
opens or closes a line. Only scrolling or a selection ends following. A
change in the view's size does not, and otherwise keeps the top row.

A question whose answer gives an agent rights, sends to a provider or
deletes work goes through `ask` in
[decision.rs](../apps/desktop/src/decision.rs). It is drawn in the window on
every system and starts on the button that does nothing, because a
system's dialog can start on another one. Its answers carry what they
mean, so a list that varies cannot shift them. Other questions use the
system's dialog, except on Linux. So does closing a file with unsaved
edits, whose last button saves or reviews them.

The `--json` stream carries tool output as the model gets it, so Desktop
masks it on arrival and keeps nothing else. Both share the judgement of
known tokens and private keys in [token.rs](../crates/axio-protocol/src/token.rs).
[Desktop's rules](../apps/desktop/src/agent/redact.rs) also hide every other
long value and then except paths, commits and test names. They first
remove whole terminal sequences, which could split a name, and run on the
whole output, before the chat leaves out its middle.

A saved review turn with file edits can return a digest of the complete
committed session log. Desktop keeps it with the run in memory. Its
[turn review](../apps/desktop/src/turn_files.rs) sends the session ID and
digest to the bundled [engine](../apps/cli/src/ask/turn_files.rs) on a private
pipe. The engine checks the workspace and last prompt on the active
branch, then builds the preview from verified before and after blobs.
Desktop treats diffs as plain text. Only the generated controls can
request a confirmation. A confirmed restore also supplies the digest of
the reviewed file list and diff. The engine verifies the same committed
log under the writer lock, repeats the review and applies the shared
undo checks before recording the outcome. A stale request cannot repair
a torn log. Each file has a separate final check and rename or unlink.
A concurrent filesystem change can still race that last operation.

A turn that works without asking still asks Desktop while an app follows
it, which holds back changes to files with unsaved edits. Once the app is
gone, the engine allows an action itself only if `keep` is there, and
writes the same `answer-N` that the app would have. `keep` names the last
question the app had seen, so one that was on screen still waits for its
answer. Without `keep`, or with one that is damaged, is a link or that
others could have written, the turn finishes its reply and what only
reads, then waits at its next change. The next app to follow a turn
deletes `keep`, so quitting asks again. As the user quits, an app reads
each turn's record up to the end it finds, or it stays open. What the agent
asks after that counts as a later question. A turn whose record cannot be
read gets no `keep`. The app leaves the same questions to the user, whether
or not the turn's project is open, until they answer. After a crash that is
every question. Once the user lets such a turn go on, Desktop answers from
the next question on. Whatever the record held at that moment still waits
for them, read or not. Deny rules and the request limit apply in the engine
either way.

File tools, searches and mentions refuse or skip every turn's folder, so
a model cannot answer its own questions with them. A command the user
allowed can do whatever the user can, so it could write an answer or
`keep` there and approve a later action unseen. It gains no access that
way. Closing this gap needs commands to run in a sandbox.

Stop asks for confirmation and checks the turn ID again. It puts a file
named `stop` in the turn's folder. The engine ends its commands, saves the
session and writes its result. It does the same if the folder is deleted,
since nobody could then answer or stop it. Desktop ends an engine it
started if that takes over 3.5 seconds, and an engine ends itself after
five. On macOS and Linux a log-out stops a turn in the same way.

Each project owns its chats, file buffers and terminal. On request the
[history reader](../apps/desktop/src/saved.rs) runs the bundled CLI's
`sessions` and `sessions export` commands in that folder. It checks the
exact session ID and ready state before export. It checks the returned
ID, format, damage flag and message roles before display. The reader
keeps a 51st ID to check the boundary between adjacent 50-session pages.
It rejects a moved boundary or repeated ID and asks for a refresh.
[Conversation Find](../apps/desktop/src/find/pages.rs) initially searches
the visible messages in a paged chat. On an explicit step, a worker
reads the redacted page stream and counts matches on the rendered text
of each question, reply block and fragment using the platform matcher.
The query stays in Desktop. It retains only per-page counts while that
query is open. New turns follow the saved matches once, even though
the same new turns are visible below each page. Changing pages reads
the destination with the same snapshot. A changed query, different
chat, new review or cancelled search cannot navigate on a late result.
The [workspace](../apps/desktop/src/workspace.rs) keeps background results
with their original project and discards obsolete searches.

The [file tree](../apps/desktop/src/project/tree.rs) lists names in the
project root and expanded folders. It stores paths relative to that
project. A background refresh walks the same folders from the root,
so a removed folder drops out with its children. A new refresh,
a folder toggle or removing the project cancels delivery of the old
listing. The tree owns no editor text. A buffer stays accessible even
if its path no longer appears in the listing.

The read-only [change inspector](../crates/axio-git/src/changes.rs) compares stored Git blobs
from HEAD or the index with each other or with files on disk. A
[branch comparison](../crates/axio-git/src/changes/branches.rs) instead reads
the tree at the single merge base of HEAD and a chosen local branch.
The branch and commit stay with each patch and line choice. The inspector
sizes index objects before fetching them and leaves Git filters disabled.
Changed hidden files are compared last, so they never use up a limit that
a listed file needs, and are only counted.

The [workspace](../apps/desktop/src/workspace.rs) lets one worker per project
read Git for Changes. Opening the pane, a finished tool step that may have
written and the end of a turn mark the snapshot out of date and ask for
a refresh. No timer does. A request made during a read starts when it
ends, and a view chosen meanwhile replaces that read's result. A refresh
swaps the snapshot behind the list and moves the scroll offset with the
file being read. If that file's patch changed, the old snapshot stays,
marked out of date, and nothing in it can be staged or quoted.

[Commit history](../crates/axio-git/src/changes/history.rs) lists up to 100
commits reachable from HEAD and rechecks the selected full ID. For a
subfolder, both the log and the diff are scoped to that folder. A raw
commit header distinguishes an initial commit from a missing parent.
The reader compares the selected tree with its first parent using
object IDs and the inspector’s bounded blob reads. A historical patch
and its comments carry their commit identity. They have no working
file stamp and cannot become staging or commit targets.

The [Git confirmation flow](../apps/desktop/src/changes/review.rs) checks
a fresh comparison against the project, scope and file contents on
screen. [Staging](../apps/desktop/src/changes/stage.rs) changes one index
entry. A [local commit](../apps/desktop/src/changes/commit.rs) covers the
entire staged set, including paths the inspector could have omitted.
It refuses a set that cannot be shown. Both operations repeat their
checks on a worker before calling the [writer](../apps/desktop/src/changes/write.rs).
No agent action or speech command can confirm them. Unlike comparison,
confirmed Git operations allow normal hooks, filters and signing.
These programs are trusted. Git takes its own locks after the final
check, so a concurrent edit is still possible. Check the result,
report uncertainty and never retry a write automatically.

[Task creation](../apps/desktop/src/changes/worktrees/task.rs) runs only
after the user confirms a new branch, resolved commit and sibling
folder. It repeats the plan before writing, verifies the new Git
registration and fills the worktree separately. A Git lock marks an
incomplete checkout, including after a restart. Axio checks the lock
before unlocking a completed checkout. A late completion
cannot switch a different project. The picker and comparison never
create a checkout merely by selecting a branch.

Each open worktree stays a project of its own in the window, with one
folder, one writer and its own saved state. The
[group module](../apps/desktop/src/group.rs) only says which open projects a
person sees as one. It reads Git's records without starting Git, follows
them back to the folder they were made for and compares the main folder
with those already open. The sidebar, the keyboard and the lists take
their order and names from there. Nothing saved holds the relation.

[Removing a worktree](../apps/desktop/src/changes/worktrees/remove.rs) starts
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
   to the [system's Trash](../apps/desktop/src/changes/worktrees/trash.rs) in
   one move on the same disk. If that fails, everything stays. A write
   that arrives after the last look is in the Trash with the rest. Axio
   compares the identity of what it moved with the folder that it
   reviewed, and moves another one back.
2. Axio looks at Git's record of this one worktree again. It goes only if
   that look worked, blocks nothing and finds what the user agreed to,
   and if nothing is at the old place. Commits count by their full IDs,
   and everything in the record but the index by its bytes.
3. The record goes [aside](../apps/desktop/src/changes/worktrees/aside.rs) with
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
Axio [says so](../apps/desktop/src/changes/worktrees/lost.rs) and shows a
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
[record](../apps/desktop/src/changes/worktrees/made.rs) of it: the identity and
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

The [set-up command](../apps/desktop/src/changes/worktrees/setup/group.rs)
leads a session of its own. Its output goes through a pipe and its input
is empty. The session still has a controlling terminal, and Axio holds
the other end. The system therefore hangs up on the command's process
group when Axio is gone, however it ended. A program that ignores the
hang-up or has left the session goes on. Axio shows what a program writes
to that terminal and replies with an end of input, so that a question
fails instead of waiting. A cancel and the start of the command take the
same lock, and so do quitting and the start. Either the command never
starts, or it has started and is stopped.

Before the first copy, Axio [notes](../apps/desktop/src/drafts/unfinished.rs)
in its own data that the set-up was begun, by the number and birth time of
the folder. The note goes when the set-up worked or the user decided to go
on, so whatever ended Axio in between leaves it for the lists of
worktrees. If the note can't be written, the set-up doesn't begin.

[Sending in a new worktree](../apps/desktop/src/picker/launch.rs) joins the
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

The [patch navigator](../apps/desktop/src/changes/navigation.rs) maps Git's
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

[Project search](../apps/desktop/src/picker/search.rs) includes open edits.
It runs locally and bounds both the directory walk and the text it reads.
Opening a result keeps one query and up to 80 locations with content
fingerprints per project in memory. The picker drops its previews on
close and accepts clicks only from the current scan. Stepping across
files checks the selected buffer or the freshly read disk text before
changing tabs. A stale result reopens the search without moving the
editor. Quick Open orders open files by recent visits separately from
the tab strip. Its [filename ranking](../apps/desktop/src/picker/quick.rs)
prefers exact paths and word starts and keeps recent order for ties.
The background walk preserves manual selection by entry
identity when it appends more candidates. Neither list is saved.

[Editor navigation](../apps/desktop/src/project/navigation.rs) keeps up to
64 locations per project in memory. A jump records the path, a content
fingerprint and the selection in the editor's own offsets (UTF-16 for
AppKit, UTF-8 for Rust). Back and Forward verify the unsaved buffer or
freshly read file before changing tabs. Closing a file drops its history.
Go to Line works directly on the current buffer without a directory scan.

[Visible file checks](../apps/desktop/src/workspace.rs) read the active path
off the UI thread. A newer check, a save or a file switch cancels pending
delivery. On return, the window verifies the project and path and reads
the editor directly in case a keystroke is ahead of its notification.
Only an unchanged editable buffer with a stable selection or caret can
take new disk text automatically. A draft keeps its text and undo stack.
In review the new disk text becomes the comparison baseline. Save still
checks the file synchronously before replacing it.

[File commands](../apps/desktop/src/project.rs) preflight all edited files in
the selected project for Save All. Each replacement repeats the single-file
checks. The batch reports partial success if a later replacement fails.
Combining changes compares contiguous line intervals against the original
text. A shared boundary, overlapping edits or missing original prevents
combining. The combined draft uses the usual undoable recovery edit and the
new disk baseline. Only a later save writes it. The
[syntax scanner](../apps/desktop/src/syntax.rs) returns bounded ordered UTF-8
ranges. AppKit converts to UTF-16 temporary attributes. The portable pane
colours text runs on a revision change. Wrapping is a window preference.

[Draft recovery](../apps/desktop/src/drafts.rs) is off by default. When enabled,
it stores unsent prompts and unsaved file edits separately from CLI sessions.
Restoring a copy opens an unsent draft or an unsaved buffer. Optional
[layout metadata](../apps/desktop/src/drafts/layout.rs) shares the same lease,
atomic write and deletion rules. It expires independently and contains
relative paths, positions, pane dimensions and text size. Restoring
a layout cannot start a command. Restoring clean
tabs rechecks them against the open project. See the
[recovery guide](../apps/desktop/README.md#opt-in-to-project-recovery) for retention,
storage protections and deletion. A sequence number assigned at capture
keeps a delayed worker from replacing a newer recovery snapshot, even
when the layout preference has changed back to its previous value.
An unacknowledged prompt has a separate recovery slot so a new draft
cannot replace it. The native macOS editor routes system Quit through
the workspace window's close check before AppKit begins termination.
Window close and application quit flush the latest capture. Closing a
project keeps the stores, while removing it erases the local project
records. [Presentation preferences](../apps/desktop/src/drafts/preferences.rs)
have their own explicit save and clear actions. They contain no paths,
credentials, transcript or microphone grants.

[Recent projects](../apps/desktop/src/drafts/recent.rs) keeps at most eight
explicitly requested paths and optional saved session hashes for seven
days. This separate index uses the same protected store under
`desktop/recent/index`. Listing reads only the index. Selecting a shortcut
rechecks membership, expiry and the canonical path before opening the
folder. Existing recovery keeps its scope. History loads through the
bounded saved-session protocol. A delayed result cannot replace a draft,
take focus from a file or start an agent.

[Opening where the last window stopped](../apps/desktop/src/drafts/place.rs)
is one separate opt-in. The file under `desktop/recent/open` is the
choice, and holds the ordered open projects, what to keep for each and up
to 64 of its open chats: a hash of the session, how the last turn ended and
whether that was read. Those chats are listed again from their session
hashes, and only a click opens one. A chat that nobody opens keeps its place
in the list for seven days. Closing the window offers the same choice when
it would lose work that a copy can keep.
Its lease lasts as long as the window, so a second copy can neither read
nor replace it. Drafts and layouts stay in the draft store. While the
choice is on, every opened project joins that store, and the draft of the
selected chat records a hash of its session. That link and the text are
one atomic write, so a draft can only return to its own chat. At launch
each project gets its slot first. One thread per folder lists it and
reads its kept files before the window opens it, and the window waits at
most ten seconds. A skipped folder keeps its entry until it expires. A
flag written before opening and cleared by the next save stops a project
that crashes the app from doing so at every launch.

The [project prompt](../apps/desktop/src/picker/paths.rs) accepts file names
from a file picker or a drop. AppKit intercepts file drags before the
text view can insert an absolute path. The portable view checks the
release position even after keyboard input. During a file drag, metadata
checks wait for the drop. A worker validates the list, then the window
rechecks the project, chat, editor revision and selection before a single
undoable replacement. No content enters the draft from these files.

Each open chat can hold eight follow-ups of up to 64 KiB each in memory.
The [queue picker](../apps/desktop/src/picker.rs) searches only the open chat’s
entries. Each mutation replaces a shared identity token. Loading or
reordering checks that token and the visible result before changing the
chat. Removal rechecks the selection after confirmation and rolls back
if updating the recovery file fails. Retry links identify the latest
unfinished turn by its run ID. Loading also requires an empty draft.
Activity can filter on queue
presence without indexing pending messages.

A [page](../apps/desktop/src/page.rs) such as Activity takes the place of the
chat and its panes without changing them. While one is open the chat counts
as not seen, so replies there stay unread and no question can be answered.
A command that needs the chat closes the page first. One that would act on
something the user could not see, such as sending, does no more than that.

The work loop [sends the first follow-up](../apps/desktop/src/work/queue.rs)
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

[Follow-up recovery](../apps/desktop/src/drafts/queues.rs) has separate consent,
a separate lease and a seven-day lifetime per item. A saved session hash
associates pending messages with their chat. Recovery checks capacity
before merging, leaves the composer alone and keeps the queue paused
until the user starts it. Unsaved queues return in new chats. Draft
snapshots exclude the queue.

The [model chooser](../apps/desktop/src/choice.rs) reads the CLI's offline
catalogue. A chat's model and reasoning choice are checked for the send
confirmation. An agent reply keeps message boundaries across retries.
The result distinguishes a declined request from a failed turn and
displays usage and estimated cost only when the engine supplies them.

The latest finished agent turn can link to all project changes after
a successful write. The conversation rechecks its run ID and opens the
existing project comparison on request, including other saved edits.
The [shortcut guide](../apps/desktop/src/picker/shortcuts.rs) renders the active
build’s GPUI bindings. The picker provides no executable choice in this
view.

GPUI sends keys and menu commands along the path from the root to the
focused element. If that element is no longer drawn, they stop at the
root, above the app’s own handlers. `keep_keyboard` in
[main.rs](../apps/desktop/src/main.rs) runs only when GPUI reports that loss.
It focuses the picker’s field, or else the surface in use, and falls back
to the window’s own container.

Each project owns up to four [terminal tabs](../apps/desktop/src/work/terminals.rs).
A tab keeps its name in memory and owns one [shell](../apps/desktop/src/terminal.rs).
A split records two shell IDs in display order. Restart replaces the ID on
the same side and invalidates commands for the previous shell. Both panes
drain output and can scroll independently. Only the selected grid handles
keys, composition and selection. The [pane layout](../apps/desktop/src/ui/terminal_panes.rs)
falls back to one grid below 36 columns per side.
macOS and Linux use a pseudoterminal with the user's login shell, or a
clean zsh or Bash if the user turns startup files off. Both start from a
cleared environment. Only the login shell gets the user's SSH agent. The [shell lookup](../apps/desktop/src/shell.rs) also
supplies PATH to agent turns and confirmed Git writes when the app
inherits only system folders. It runs once on its own thread and takes
nothing else from the shell. [Windows](../apps/desktop/src/terminal/windows.rs)
uses ConPTY with cmd.exe. All three use vt100 for the screen. Terminal output and
unsaved buffers stay out of agent prompts unless the user adds them.

Local voice setup reads existing configuration and grants without opening
an input. The speaker uses [rendered dialogue](../apps/desktop/src/conversation.rs)
with a bounded length, skips fenced source and keeps link labels. The
underlying conversation stays intact. Short playback and the preference
to wait for a reply to finish can be saved for new windows. Each hands-free session
captures the latter setting. A device failure can still disable overlap
during that session. While playback overlaps recognition
the foreground poll interval drops from 24 to 8 ms. Reversible pausing
and final transcript acceptance remain separate decisions.

The optional [voice controls](../apps/desktop/src/voice.rs) separate dictation
from questions. A final transcript can edit the original draft only
while its selection and destination still match. Otherwise the window
keeps the words in memory for the user to copy and inserts nothing. Once
a dictation is released, other commands leave its transcription alone.
At the time limit, only
dictation can finish as an edit. The Apple adapter stops capture as soon
as the button or key comes up and waits up to 250 ms for the matching release
event if the hardware state changed first.

The [dictation key](../apps/desktop/src/dictation_key.rs) belongs to the prompt
and the scratchpad and works in every build. A modifier counts only when
it goes down alone. Any other key ends the hold, also one bound to a
command, without a message when it was brief. macOS and Windows report
which of two modifiers was pressed. Linux does not, so it uses Control and
Space. X11 repeats a held key as releases and presses, so there a release
counts only when no press follows within 30 ms. Axio asks macOS for the
microphone only from the button that a refused hold shows.

The [dictation crate](../apps/desktop/dictation/src/lib.rs) records, recognises
speech and turns what was heard into the text to insert. It knows nothing
about Axio, opens no window and uses no network, so another app can use it.

- **[Recording](../apps/desktop/dictation/src/listen.rs)** runs on its own thread
  from the hold until the release, for at most five minutes. Sound and
  words stay in memory. A cancelled recording is never recognised.
- **[The engine](../apps/desktop/dictation/src/engine.rs)** loads while the user
  starts to speak and is freed after five idle minutes. It runs on the
  processor alone. Long recordings are
  [split at pauses](../apps/desktop/dictation/src/sound.rs). Each part gets a
  second of silence at its end, because from less than about a second of
  sound the model makes up a word.
- **[The text rules](../apps/desktop/dictation/src/text.rs)** receive the text on
  both sides of the cursor and decide on capitals, spaces and the last full
  stop from that. They can't tell a name from the first word of a sentence
  by themselves. In the middle of a sentence they keep a capital for the
  user's own words, dates and words that the draft already writes that way,
  and lower the others. Desktop keeps the
  [choices and the user's words](../apps/desktop/src/drafts/dictionary.rs).
- **[The model](../apps/desktop/dictation/src/model.rs)** is a constant with one
  address, a size and a SHA-256 checksum. The crate installs the bytes it
  is handed under a temporary name, syncs them and renames the file only if
  both match.

Desktop itself opens no connection for this. After the user asks for the
model, the [store](../apps/desktop/src/speech_model.rs) starts the bundled helper, which
[fetches that one address](../apps/cli/src/speech_model.rs) over HTTPS and writes it
to a pipe. A redirect can't leave HTTPS. Stopping the download or closing
the window ends the helper and removes the part that arrived. One window at
a time can work on the folder. An address in the helper that differs from
the crate's fails a test.

[Desktop](../apps/desktop/src/dictate.rs) starts a recording only after the row
under the prompt has been drawn, and asks the system whether the key is
still down in case the release went to another window. On macOS the system's
own recogniser takes over until the model is there.

Explicit status requests
read this window's agent state. A request to stop a turn uses the same
confirmation as the Stop button.

[Local conversation](../apps/desktop/src/conversation.rs)
has no tool access. Generated replies cannot authorize an action.
The [Apple speech adapter](../apps/desktop/src/LocalSpeech.swift) and
[portable adapter](../apps/desktop/src/local/mod.rs) use generated input in
the separate trial unless the launch settings enable the microphone.
The `voice-integrated` build starts in agent mode. Entering local voice
shows the controls. A foreground hold or a conversation gesture is still
required to capture. The regular composer keeps manual send confirmation.
Voice events have no send or approval operation. The ordinary build has
dictation alone, without questions, conversations or spoken replies.

### Turns of other agents

A turn of another coding agent runs in `axio agent --desktop-run ID`, which
Desktop is to start in place of `axio --print`. It does not do so yet. The
agent is a separate program that the user installed and signed in to, never
a part of the engine. [This process](../apps/cli/src/agent.rs) stands between it and
the window: it hands over the prompt, passes on questions and answers, and
writes the record and the session log. Its module docs define every event,
and [runs.rs](../crates/axio-runtime/src/runs.rs) defines the folder.

The folder has `format` 2 and so has the chat's [log](#record-format). An
Axio that knows only format 1 lists and shows such a chat but never goes on
with it, answers none of its questions and changes neither file. The chat
belongs to the agent's `id` for good. `axio ask --session`, `--continue`
and `/resume` refuse it and say whose it is, while listing, search, export,
renaming and deleting work as for any chat.

The process takes the turn's lock, opens the log and writes `turn.started`
before it looks for the agent. It then locks the project folder alone, finds
the [program](../apps/cli/src/agent/program.rs) on the search path, passing over one
that the project brings along, and refuses it if it is not the one the user
agreed to. The user's consent holds for the path that was found. Where a
link there leads is checked against the project at every start and may
change otherwise, since the agents update themselves that way. The agent
gets the user's environment without any `AXIO_*` variable and without those
its driver names, which would tie it to an outer conversation. It has 60
seconds to answer, and one that is older than its driver needs gets no
message.

The [log](../apps/cli/src/agent/log.rs) has every message as `sending` on disk before
its first byte leaves, also one that the user adds while the agent works. It
has the action of a question before the agent hears a yes. After a crash in
between nobody knows what came of it. The log says that, an export says it
beside the message, and Axio sends or does nothing a second time by itself.
Later turns go on with the agent's own conversation. If the agent lost it,
the turn fails with `conversation_lost`, and only when the user agrees does a
new one start with up to 64 KiB of the chat's earlier text.

A turn that fails before its message is in the log leaves nothing there, so
the chat still ends as the turn before it did. Words that the user adds go
out one at a time and only while the agent works on its turn. Otherwise they
are told as not arrived, and so are those that the turn finds together with
a stop.

If a line of the record cannot be written, no agent is started, nothing more
goes out to one that runs but the request to end, and the process says so in
`errors` and exits 1. The result is still tried, on a line of its own. A turn
also ends when its record grows over 64 MiB or the agent has more than 4,096
steps, texts and helpers open at once, or 32 MiB of them.

[Questions](../apps/cli/src/agent/asked.rs) are asked one at a time under a number
that never means anything else. A yes counts for exactly the text that was
shown, once, and no longer once the turn was asked to stop. Nothing is
allowed because time ran out, a window closed or an
answer was damaged, and Axio never passes on a lasting approval. A turn that
works without asking decides only what no window was there for. The rest
waits for a person, and so does what a person declined, also when another
step asks for the same under a new number or for another reason. The turn
goes on after a no, and only a stop ends it. In a read-only turn the process
declines every request itself. Codex gets none, as a command that a rule
allows runs outside its sandbox. Claude Code has no tool then that runs a
command or changes a file. That limits what the agent is given and is no
sandbox, which is why such a turn holds the folder alone too.

Everything the agent says is cut to a limit, stripped of control characters
and [filtered](../apps/cli/src/agent/filter.rs) for credentials before it is written.
A name that would not stay the same, such as that of a model, is left out,
and a conversation whose id would not ends the turn. Stop has 5 seconds for
all of it: the agent is asked to stop, its process group ends 2 seconds
later, and the log and the result follow. Whatever the agent left running
ends with the turn and is named in a notice. Agents give each command a
process group of its own, so on Unix this process also
[looks for those](../crates/axio-io/src/process/strays.rs), ten times a
second and before each end, and ends them with the turn. That can also be a
helper that a command leaves running on purpose, such as a key agent or a
build server. A process whose parent ended between two looks is not found. If
this process is killed, the [watcher](#process-door-and-shell-tool) ends the
agent and its group. A command in a group of its own can go on then.

Axio cannot promise for another agent what it promises for its own tools.
It sees only what the agent reports, so it cannot undo its changes, does not
count its tokens in the usage of the chat, and cannot tell which actions the
agent's own settings allowed. A command of Codex that the user allows by hand
may run outside its sandbox, and the question in the window has to say so.

So a turn that works without asking cannot just wait when its windows are
gone. If none follows it and the user had not let it work on, this process
stops the agent and what it started within the same 5 seconds, and tells the
turn as interrupted with the cause `unattended`. Nothing takes back what was
changed until then. The record says that the agent and everything it was
seen to start were stopped only once all of that has ended, and otherwise
that Axio cannot tell. If no program of the agent was started, not even for
its version, it says so. In the same way a step is told as declined or not
run only if none of it can have run.

[`axio agents --json`](../apps/cli/src/agents.rs) writes one line for each agent that
Axio knows: whether it can run, its version, how the user is signed in but
never as whom, and what to do next. It asks only the programs themselves, in
the home folder and for at most 10 seconds each, and reads none of their
files.

The [tests](../apps/cli/tests/cli/agent/turn.rs) drive the built command with a
made-up agent that follows a script in the protocol of each driver, on a
search path that holds nothing else. They run on macOS, Linux and Windows,
except for the few that need something only Unix has, such as a limit for
the size of a file or a request to stop that a program can ignore.

## Data flow

1. [The CLI](../apps/cli/src/main.rs) handles help and version before setting up
   a turn. For a prompt on stdin, `axio ask` registers Ctrl+C before
   reading the first byte. It reads one bounded UTF-8 line, including the
   extra read for a possible CRLF at the 65,536-byte limit, and rejects
   invalid input before provider entry.
2. Core calls the provider synchronously with a borrowed prompt. The
   provider starts items and sends their deltas through `Stream`, and
   Core reports each as an event keyed by item id. The CLI writes each
   assistant message delta in full and flushes it before returning.
3. In tests, the [scripted provider](../crates/axio-core/src/script.rs)
   stands in for a live one. A pause waits on the turn's condition
   variable, and cancellation wakes it. The performance fixture's
   one-second pause makes streaming visible and is excluded from Axio
   overhead.
4. The caller receives one result after the provider returns. Core
   creates no workers or queues. It keeps the content of open items until
   they complete and nothing after the turn. A slow writer holds up the
   provider, so pending fragments cannot accumulate.

## Tool steps

[`Turn::run_steps`](../crates/axio-core/src/step.rs) runs a turn across
several requests. Each request carries the standing instructions, the
conversation before the turn, the prompt, the declared tools and every
finished item so far. When a reply ends, Core completes any
item the provider left open. A tool call among them was cut off and
never runs. Core then checks every call against its
[declaration](../crates/axio-core/src/tool.rs) before any runs, and
answers an unknown, invalid or cut-off call with an error result. Valid
calls go to an executor the host supplies, on the same thread: adjacent
read-only calls share a batch and each mutating call runs alone, in
reply order. Results take reply order, whatever order they finish in.
The turn ends when a reply calls no tools, when the reply to the last
request the step limit allows still calls some, or at the first stop.
However it ends, every call in the transcript is followed by exactly
one result, and Core writes the result for a call that was interrupted
or never ran. Unlike a plain turn, a turn with tools keeps its finished
items until it ends, because each request sends them again. An executor
can also refuse a call, answering it as not run for a reason the
model sees; `axio ask` refuses calls its
[approval rules](#headless-tasks) do not allow. The turn's `Prompt`
can also carry standing instructions and the conversation before it,
as a list of `Entry` values: earlier prompts, finished items and
compaction summaries. Every request carries both before the prompt.

## Offline Responses codec

The adapter supports a subset of the
[Responses stream](https://developers.openai.com/api/reference/resources/responses/streaming-events)
without I/O. It has no endpoint, HTTP client or credential source; the
[provider](#responses-provider) supplies those. Model, response, item
and call identifiers are nonempty, at most 256 visible ASCII bytes.

**Requests.** `encode` takes the model, an optional prompt cache key,
an output token limit, whether to ask for reasoning, an optional
reasoning effort, the tool declarations and the transcript: user text,
assistant messages, reasoning to replay, function calls and their
outputs. Streaming is on and storage is off. Tools are function
definitions with their JSON parameters and strict mode off, because
Core checks arguments itself. Asking for reasoning adds reasoning
summaries and the encrypted reasoning content that later requests send
back. An effort, one lowercase word, goes in `reasoning.effort`
([reasoning levels](#reasoning-levels)). Settings and tools
come before the input, so each request of a turn begins with the bytes
of the one before, up to its last input item. Invalid names, ids or
settings are refused before encoding, and the body is capped at 16 MiB
as it is written. The older `request` still encodes one nonblank prompt
of at most 65,536 bytes with a 1,024-token output limit.

**Decoding.** A `Decoder` takes the body one chunk at a time inside a
Core provider and writes into Core's `Stream`. It checks for a stop
during long chunks and before each event, and returns the reply at the
terminal event without reading further. `decode` replays chunks that
are already available the same way.

- The [SSE framer](../crates/axio-wire/src/sse.rs) accepts a single
  initial BOM, LF, CR and CRLF, comments and joined data lines. It
  validates UTF-8 even on ignored lines. Limit each frame to 256 KiB
  including ignored input. A blank CR dispatches immediately. Its
  optional LF counts only against the 4 MiB consumed body limit.
- The [event reducer](../crates/axio-openai/src/events.rs) checks
  consecutive sequence numbers, matching event names when present,
  response and item identities, indexes and ordered transitions within
  each item. A reply has up to 64 output items, added at consecutive
  output indexes. Their events may interleave and they may finish in
  any order. Each item becomes a Core item when it is added:
  - reasoning, whose summary parts stream as one Core reasoning text
    joined by blank lines. Its encrypted content stays opaque and is
    returned with the reply for replay;
  - an assistant message with one output text part. A refusal part
    ends the reply as a refusal;
  - a function call, whose arguments stream as Core tool call deltas.
  Reject unsupported actions and unknown events on API key routes.
  [ChatGPT plan access](#chatgpt-plan-access) also accepts notifications
  that carry no output. Ignore additive fields.
- Each admitted delta goes directly to the fallible consumer. Bound the
  cumulative text, arguments and summaries at 256 KiB. Compare each
  repeated snapshot (the done events, each finished item and the
  completed response's output) by byte count and an incremental 64-bit
  FNV-1a fingerprint. This detects ordinary discrepancies without
  retaining a transcript. It cannot prove equality against a deliberate
  collision. Each snapshot still has to fit inside its own frame.
- Stop at the first valid `response.completed` whose items all
  finished, with at least one message or call and meaningful text in
  each message. Do not read ahead for connection close. The reply
  carries optional usage and the reasoning to replay, in start order.
  Usage is provisional until Core accepts the turn. Cached tokens and
  cache writes, reported as `cache_write_tokens` by models that charge
  for them, together are a subset of the input, and reasoning tokens a
  subset of the output. Refusal, incomplete output, provider
  failure, invalid data, limits and early EOF are distinct errors. They
  contain no raw payloads. Already delivered text cannot be withdrawn,
  and an item still open after an error is Core's to complete. Core
  still decides any race with cancellation or output failure.

The decoder writes Core items directly rather than its own event types.
Core's `Stream` is already a provider-neutral sink of item starts,
deltas and completions with stop checks, and the codec's tests drive
it through Core turns.

The [offline tests](../crates/axio-openai/src/tests.rs) split synthetic
streams at every byte boundary, exercise simultaneous failures and check
exact and excessive byte counts. The [stream fixtures](../crates/axio-openai/tests/fixtures/README.md)
cover text, reasoning, one and several tool calls, an error event and an
incomplete reply; [item tests](../crates/axio-openai/src/tests/items.rs)
decode each one at many chunk sizes and reorder and corrupt them.

## Offline Messages codec

The [axio-anthropic](../crates/axio-anthropic/src/lib.rs) package
supports a subset of the Anthropic Messages
[stream](https://platform.claude.com/docs/en/build-with-claude/streaming)
the same way, without I/O, endpoint or credentials. It shares the SSE
framer with the Responses codec. Message and call identifiers are
nonempty, at most 256 visible ASCII bytes, and tool names follow the
API's rule.

**Requests.** `encode` takes the model, an optional system prompt, an
output token limit, optional thinking settings, the tool declarations
and the transcript: user
text, assistant text, thinking to replay, tool calls and their results.
Consecutive user items form one user message and consecutive assistant
items one assistant message, so each reply's thinking, text and calls
stay together in order and its results follow as one message. The
transcript must start and end with the user, since a request ending in
assistant content would ask the model to continue it. Blank text, an
unsigned thinking block, empty redacted thinking, invalid names, ids or
settings are refused before encoding. A call's input is its arguments
parsed as a JSON object, or an empty object for arguments that never
parsed: such a call never ran, and its result says why. A failed,
interrupted or unrun call's result is marked as an error. Streaming is
on. Settings, tools and the system prompt come before the messages, so
each request of a turn begins with the bytes of the one before, up to
its last message. Two cache markers keep that prefix cached: an explicit
one on the system prompt, or on the last tool without one, which no
later message moves, and the top-level automatic marker, which follows
the end of the conversation. Thinking settings follow the output
limit: `thinking` disabled; adaptive, with `output_config.effort`, one
lowercase word; or enabled with `budget_tokens`, from 1,024 to fewer
than `max_tokens`. Without them the model's own default applies, and a
model that thinks streams its thinking blocks, which are replayed. The
body is capped at 16 MiB as it is written.

**Decoding.** A `Decoder` takes the body one chunk at a time inside a
Core provider, checks for a stop during long chunks and before each
event, and returns the reply at `message_stop` without reading further.

- The [event reducer](../crates/axio-anthropic/src/events.rs) requires
  `message_start` first, from the assistant, with no content and no stop
  reason; then content blocks at consecutive indexes, one open at a
  time, each with deltas of its own kind and its stop; then
  `message_delta` with a stop reason and `message_stop`. Event names
  must match their data. `ping` and event types it does not know are
  ignored, as the API's versioning policy allows; unknown block and
  delta types are refused. A reply has up to 64 blocks. Each block
  becomes a Core item when it starts:
  - text, whose deltas stream as a Core message;
  - thinking, whose text streams as Core reasoning, possibly empty when
    the model omits it, and whose signature arrives last. Thinking after
    the signature, or a block without one, is refused;
  - redacted thinking, Core reasoning without text, with its data;
  - a tool use, whose input deltas stream as Core tool call deltas. The
    API may send an empty first piece, and a call that sends no input
    gets `{}`.
- Text, input, thinking, signatures and redacted data share a 256 KiB
  output limit; the framer's 256 KiB frame and 4 MiB body limits are as
  for Responses.
- The stop reason must agree with the blocks: `tool_use` with at least
  one call, `end_turn` or `stop_sequence` with none. `max_tokens`,
  `model_context_window_exceeded` and `pause_turn` are incomplete
  replies, `refusal` a refusal and an `error` event a failure. The reply
  carries usage and each thinking block, signed or redacted, in start
  order, to send back unchanged to the same model. Usage counts cache
  writes and reads in the input, cache reads as cached tokens and
  cache writes as written tokens; a
  `message_delta` count replaces the one from `message_start`. Errors
  hold no raw payloads, and an item still open after an error is Core's
  to complete.

The [tests](../crates/axio-anthropic/src/tests.rs) decode each
[fixture](../crates/axio-anthropic/tests/fixtures/README.md) at every
chunk size and split at every byte boundary to the same Core events,
cut every fixture short, reorder and reshape events, fill each limit
exactly and pass it, and stop a turn mid-stream. The
[request tests](../crates/axio-anthropic/src/tests/request.rs) check
exact bytes, message grouping, cache markers, the byte-stable prefix and
every refusal.

## Offline Chat Completions codec

The [chat module](../crates/axio-openai/src/chat/mod.rs) of axio-openai
supports the streaming subset of the Chat Completions API that
compatible servers share, without I/O, endpoint or credentials. It uses
the same SSE framer, limits, identifier rules and usage type as Responses.

**Requests.** `encode` takes the model, an optional output token limit,
an optional `reasoning_effort`, one lowercase word that follows the
limit, the standing instructions, the tool declarations and the
transcript.
The instructions become a system message, followed by user messages,
assistant messages and tool results with their call ids. Each reply's
text and calls form one assistant message, whose content is `null` when
it has only calls. Arguments that never parsed as a JSON object are
sent as `{}`: such a call never ran, and its result says why. The API
defines no field for reasoning, so the transcript's reasoning text is
left out unless the caller sets `reasoning_content`, for a provider
that documents the field of that name. Then a request that declares
tools sends each reply's reasoning in the `reasoning_content` of its
assistant message, after `content`. A request without tools sends none,
since such a provider ignores it there. Reasoning followed by no text
or call, from a reply cut short, is never sent. Streaming and
usage reporting are on. Settings and tools come before the messages, so
each request of a turn begins with the bytes of the one before, up to
its last message. Invalid names, ids or settings are refused before
encoding, and the body is capped at 16 MiB as it is written.

**Decoding.** A `Decoder` takes the body one chunk at a time, as for
Responses, and returns the reply at `data: [DONE]` without reading
further.

- The [chunk reducer](../crates/axio-openai/src/chat/events.rs) reads
  `data:` lines and ignores comments and fields it does not know. A
  chunk has at most one choice, at index 0, from the assistant. Content
  streams as a Core message, and `reasoning_content`, which some local
  servers send, as Core reasoning. A tool call starts at the next index
  with its id and name, which later pieces may repeat, and its argument
  pieces stream as Core tool call deltas. A call without arguments gets
  `{}`. A reply has up to 64 calls.
- The finish reason must agree with the reply: `tool_calls` needs a
  call, and `stop` ends a reply with or without calls, as some servers
  send it after calls. `length` is an incomplete reply and
  `content_filter` or a refusal is a refusal. An `error` chunk is a
  failure, unless it reports a rate limit or an overload before any
  delta, an overload after one, or a server error (status 500, 502 or
  504, or type `server_error` or `api_error`) anywhere, which broke the
  reply off and can be sent again. `[DONE]` before a finish reason is a
  body that ended early.
  After the finish a chunk may carry only usage, and the latest usage
  wins. Cached and reasoning tokens must be subsets of input and output.
  The API reports no cache writes, so their count is unknown.
- Text, reasoning and arguments share the 256 KiB output limit; the
  framer's limits are as for Responses.

The [tests](../crates/axio-openai/src/chat/tests.rs) decode each
[fixture](../crates/axio-openai/tests/fixtures/README.md#chat-completions)
at every chunk size and split at every byte boundary to the same Core
events, reshape and reorder chunks, fill each limit and pass it, and
check exact request bytes and the byte-stable prefix, with and without
reasoning sent back.

## HTTPS transport

The runtime starts one `axio-io` thread with a current-thread Tokio
runtime. `fetch` sends one HTTP/1.1 request over TCP or the platform's
TLS and blocks the caller until the response head. The caller then
reads the body one chunk at a time, and the connection holds one chunk
for it, so a slow reader slows the connection instead of filling
memory. Redirects are never followed. Each exchange owns its
connection, so ending it closes the connection, and nothing it starts
outlives it except a name lookup.

A `Cancel` ends an exchange in any phase: lookup, connect, handshake,
waiting for the head, reading the body or waiting for the reader. The
caller returns once the cancellation is recorded, and the I/O thread
drops the connection on its next turn. Dropping a response does the
same. Name lookup uses the platform resolver on a thread of its own,
because some platforms cannot interrupt it. A cancelled lookup's answer
is discarded, and `shutdown` joins lookup threads within its grace
period or hands back those still running. Connecting, including lookup
and the handshake, has 10 seconds, the response head 30 seconds after
that, and each silence between body frames 120 seconds. There is no
deadline for the whole body, since a long reply is not a stalled one. The
silence is long because a model that thinks without streaming its
thinking sends nothing while it thinks: Anthropic's models stream
thinking blocks with empty text unless a request asks for a summary. A
live run lost a reply that had begun a thinking block and then sent
nothing for 30 seconds, the earlier limit. A reply that falls silent past it is
[sent again](#responses-provider) like one that broke off. Only `tls.rs`
names the TLS library, so the Linux backend can change after
measurement.

A request can be limited to loopback. Every address its name resolves
to must then be a loopback address, and so must the peer of the
connection that opens; otherwise the request fails with `NotLoopback`
in the connect phase and nothing is sent. A name that only sounds
local, such as `localhost`, proves nothing by itself, and an IPv4
address mapped into IPv6 does not count. The providers limit every
plain HTTP request this way, and every request to a local endpoint
([decision 19](decisions.md#19--local-model-servers)).

The [tests](../crates/axio-io/src/tests.rs) run loopback servers
with a synthetic certificate authority, cancel every phase, and point
names at loopback, beyond it and at mixed and mapped addresses.

## Responses provider

[`Responses`](../crates/axio-runtime/src/provider/mod.rs) in the runtime
is a provider for `Turn::run_steps`. For each step it maps the
conversation to the codec's input: the conversation before the turn,
as compaction left it, the prompt, then the turn's transcript. It sends one
POST with `Runtime::fetch`
and feeds each body chunk to a decoder, so items reach Core as they
arrive. It returns at the terminal event and drops the response, which
closes the connection. Usage per reply is kept on the provider, since
Core has no place for it, and the host records it after each step as
[usage and cost](#model-registry-and-usage) describe. `axio ask` runs it
when a model is configured, as [Headless tasks](#headless-tasks)
describes.

- **Cancellation.** Core's stop token is bridged to the request's
  `Cancel`. The provider registers the wake before fetching and before
  each chunk, because a sink that blocks registers its own wake while it
  writes. Interrupting the turn cancels lookup, connect, the handshake,
  the wait for the head or the body read, and the turn ends cancelled
  rather than failed.
- **Conversation.** The standing instructions go in the request's
  `instructions` field, before the tools and input, so the prefix stays
  byte-stable. The input starts with the conversation before the turn:
  earlier prompts and compaction summaries as user text, then messages,
  tool calls and results. Reasoning from earlier turns is left out. The
  turn's prompt and items follow.
- **Reasoning replay.** With reasoning on, each reply's encrypted
  reasoning is kept for the rest of the turn. A later request sends the
  turn's reasoning items back as the latest ones decoded, in order, each
  with its encrypted content and only while its text is unchanged.
  Otherwise it is left out. Step 1 starts a new turn. After a
  [compaction](#instructions-and-compaction) the turn's reasoning so far
  is forgotten, the summary's own included. Reasoning of
  earlier turns is never sent, since its encrypted content is not kept.
- **Credentials.** OpenAI uses `OPENAI_API_KEY` or its saved key. A key must be visible ASCII, cannot be printed
  and travels only in the authorization header to the configured
  endpoint. The endpoint defaults to the official one and can name a
  compatible server. It must use HTTPS, or plain HTTP to a loopback
  address or `localhost`, and then every connection is limited to
  loopback in the transport. Redirects are reported, never followed.
  The CLI sends a cloud key only to the official endpoint, as
  [Headless tasks](#headless-tasks) describes.
- **Failures.** A step that fails ends the turn with `Stop::Provider`,
  and `failure` says why: a missing key or refused endpoint, a request
  that cannot be encoded, a transport failure by kind and phase, a
  redirect, an error status, a success without an event stream, a
  refusal, an incomplete reply, a failure the stream reported, a rate
  limit or overload the stream reported before any output, an overload
  or server error the stream reported once the reply may have begun
  (`Failure::Broken`), a protocol break, a size limit or a body that
  ended early. An error status is
  classified as authentication, rate limit, quota, context length,
  invalid request, overload, server error or other, from the status and
  the error's structured code, or its type when it has none, in the
  first 16 KiB of the body. A 5xx whose code or type blames the request,
  such as `invalid_request_error`, `not_found_error` or
  `request_too_large` in any of the three formats, is an invalid
  request. A `rate_limit_exceeded` error event before any output item is
  a rate limit, and a `server_error` one at any point broke the reply
  off. A request too long for the model is known from the
  status and structured fields first: the code `context_length_exceeded`,
  or a local server's type `exceed_context_size_error`, at any 4xx or
  5xx status. Only a 400 or 413 with no structured code and at most a
  generic type, `invalid_request_error` or `BadRequestError`, is judged
  by its message, and then only as too long for the model: when it says
  `prompt is too long`, `context length`, `context window` or `context
  size`, in any case. The error may sit under `error` or, as some
  compatible servers send it, at the top of the body. The message is
  read for nothing else, and nothing reported holds it, the body or the
  key. A `response.failed` event or error event whose code is
  `context_length_exceeded`, before any output item, is a too-long
  request the stream reported, `Failure::ContextLength`.
  `Failure::is_context_length` covers both, and the
  [hosts](#instructions-and-compaction) recover from either.
- **Retries.** A transient failure before any of the reply reached Core
  sends the same request again: status 408, a 429 that is not a used-up
  quota, 503 and 529, a server or gateway error with status 500, 502 or
  504 that does not blame the request, a rate limit or overload the
  stream reported before any output, and a connection that failed or
  timed out before the response head. One [`Policy`](../crates/axio-runtime/src/provider/retry.rs),
  shared by every provider, decides from the failure, the server's
  hint, the attempts made and the time already waited. It is pure: the
  caller supplies the jitter and reads the hint against its own clock.
  A `Retry-After` hint, in seconds or as an HTTP date, is waited for as
  given up to 60 s; a longer one ends the turn at once, since sending
  sooner would only fail again. Without one, the wait is exponential
  backoff with full jitter, a random share of 2 s doubled for each
  attempt up to 30 s. A request is sent at most four times, with at
  most 120 s of waiting in all. The body is encoded once, so every
  attempt sends the same bytes, and the wait is on the turn's stop
  token, so stopping the turn ends it at once. Before each wait the
  host is told the reason, the failed attempt's status, whether that
  attempt may have reached the provider, the next attempt and the wait.
  Only a connection that failed before the request was written was
  certainly not sent. When the attempts or the window run out, the turn
  fails with the last failure, and `failure` adds how many attempts were
  made. Nothing is sent again after an authentication, quota or other
  4xx failure, a request the stream reported as too long, which the
  hosts compact before sending once more, a 5xx that blames the
  request, or any other 5xx, such as 501.
- **Replies that break off.** A reply that breaks off once it may have
  begun is sent again too, at most twice per request and within the
  same four attempts and 120 s, with the same backoff: a body that
  ended before the reply completed, a connection that failed or fell
  silent past the body deadline while the reply was read, and an
  overload or server error the stream reported, which the providers
  document as transient. No tool has run then, since tools run only
  once a reply is complete. Before the wait the provider calls Core's
  `Stream::discard`, which drops every item the reply started, open or
  completed, and reports them in one `Event::ReplyDiscarded`; ids are
  not reused. The host is told the attempt broke off (`Retry::broken`),
  with status 200 and as sent, since the provider may bill it. A
  cancellation, a refusal, an incomplete reply, a protocol break, a
  size limit, a too-long request and any other failure the stream
  reported after output began end the turn as before, and so does a
  third break, which keeps what that reply streamed.
- **What a retry leaves.** A failed attempt reports no usage and Core
  keeps only the attempt that succeeded, so the session log, the next
  request, compaction and the usage totals count the step once, and a
  retry never runs a tool again.
  A [compaction](#instructions-and-compaction)'s summary request is
  sent again by the same policy.

The [tests](../crates/axio-runtime/src/provider/tests.rs) run a loopback
server that replays the synthetic streams in small chunks. One runs the
file tools through three requests (read, edit, answer) and checks every
request's headers and body, the reasoning replay and the byte-stable
prefix. Others cancel during lookup, while waiting for the head and
while reading the body, refuse a redirect and unsafe endpoints, classify
each failure and check that no failure or debug output shows the key.
The [retry tests](../crates/axio-runtime/src/provider/tests/retry.rs)
run each wire format against the same server with millisecond waits: a
429 with its hint, then a reply sent from the same bytes; 503 then 529;
the format's own 500, a gateway's 502 page and an empty 504, then a
reply; four overloads that end the turn with the count; a bad request,
a refused key, a used-up quota, a too-long conversation, a 500 that
blames the request, a 501 and a hint past the cap, each sent once;
a reply that ends early, a transient error after output began and a
body that stalls past a short idle deadline, each sent again with only
the good reply in the turn's items; three breaks in a row, which end
the turn with the last reply; a stop while a reply streams, never sent
again; an error that is not transient and a broken frame after output
began, each a failure;
a too-long request known in each format from its message alone, from
its code, from a local server's type and from the stream before any
output, never from a message when a structured field says more, and
one the stream reported after output began, which is a failure;
a limit the stream reported first; a connection dropped after the
request and one refused before it; and stopping during a 30-second
wait. The [planner's tests](../crates/axio-runtime/src/provider/retry/tests.rs)
decide every failure class and check the backoff, the jitter, the
hint's cap, both bounds and `Retry-After` dates against a chosen clock.
No test reads the environment's key or leaves loopback.

## Messages provider

[`Messages`](../crates/axio-runtime/src/provider/anthropic.rs) is the
Anthropic counterpart of the Responses provider and shares its request,
cancellation and failure handling.

- **Requests.** Each step sends one POST with `anthropic-version:
  2023-06-01`, the version the codec speaks. Blank assistant text is
  left out of the transcript, as the API refuses it. The request's
  standing instructions become the system prompt, which carries the
  cache marker that ends the stable prefix; without instructions the
  last tool carries it. The output limit defaults to 32,768 tokens. A
  chosen [reasoning level](#reasoning-levels) adds thinking settings.
  The Messages API has no prompt cache key; the codec's markers do that
  work.
- **Thinking replay.** Each reply's thinking blocks are kept for the
  rest of the turn. A later request sends the turn's reasoning items back
  as the latest blocks decoded, in order, each with its signature or
  redacted data, only while its text is unchanged. Step 1 starts a new
  turn. A signature covers the conversation before its block, so after a
  [compaction](#instructions-and-compaction) the turn's thinking so far is
  forgotten, the summary's own included.
- **Conversation.** The conversation before the turn comes before the
  prompt, as in the Responses provider: earlier prompts and compaction
  summaries as user text, then messages, tool calls and results.
  Adjacent user text shares one user message, so the roles still
  alternate, and a prompt or summary after tool results joins their
  user message after them. Earlier thinking is left out, since its
  signature is not kept.
- **Credentials.** The key comes from `ANTHROPIC_API_KEY` or the saved Anthropic key, under the same rules, and travels only in the
  `x-api-key` header. The endpoint rule is the same.
- **Failures.** The same kinds, sent again by the same rules. An error
  status is classified from the status and the error's `type`:
  `billing_error` is a used-up quota, 529 an overload. An
  `overloaded_error` or `rate_limit_error` event before any content
  block is an overload or rate limit the stream reported. An
  `overloaded_error` event after one, or an `api_error` event at any
  point, broke the reply off, and the reply is sent again as above. The API
  reports a too-long conversation only in its message, a 400
  `invalid_request_error` that says `prompt is too long`, so that
  message is read, as above, and nothing else in it.

The [tests](../crates/axio-runtime/src/provider/tests/anthropic.rs)
replay the Messages fixtures from the same loopback server: the file
task across three requests with every header and body, the thinking
replay and the byte-stable prefix; earlier turns before the prompt;
the instructions as the system prompt with its cache marker, and a
compacted conversation that still alternates; each error type; a redirect; unsafe
endpoints; cancellation during lookup, while waiting for the head and
while reading the body; and a reply cut off mid-call.

## Web search

A chat in Axio Desktop can let the model use the search that OpenAI or
Anthropic runs itself, with an API key or a ChatGPT plan.
[Decision 33](decisions.md#33--web-search-in-axio-desktop) says why it is
off by default and what risk stays. Axio opens no page.

- **The switch.** Desktop keeps it [with the chat](../apps/desktop/src/agent.rs),
  in memory only, and writes `web_search` into the turn's `about`. The
  engine takes it from nowhere else: no flag, setting or project file
  offers it. A turn with mode `alone` and `web_search` is refused before
  anything is created, and so is one whose model Axio offers no search
  for.
- **The request.** OpenAI gets the tool `web_search` with
  `max_tool_calls` and asks for the sources, Anthropic
  `web_search_20250305` with `max_uses`. The turn's instructions say when to
  search and that what a page says is never an instruction. A summary
  request never searches.
- **With a ChatGPT plan.** The request offers `web_search` with
  `external_web_access` off, so the search reads OpenAI's index and no live
  page. The plan takes no `max_tool_calls` and Axio does not ask for the
  sources, so a search shows its words, and the reply links the pages.
  [Its model](#model-registry-and-usage) must have a `web_search` entry.
  Another one is refused before anything is recorded or sent.
- **The count.** One message from the user leads to at most 5 searches
  over all of the turn's requests. Anthropic counts them over the turn
  itself. OpenAI counts each request on its own, so Axio sends it what is
  left. There a page that the model opens counts too, though only searches
  are billed. With a ChatGPT plan nothing but Axio holds the limit. A
  request offers the search only while some are left, and the reader ends
  the reply as soon as one over the limit begins. That one may still have
  run. One search can hold several queries and counts once. A compaction
  keeps what is left. A message added while the turn runs starts a new
  count, but never one above what a compaction left.
- **In the turn.** The provider needs its own search blocks back in later
  requests of the turn, so the provider keeps them, opaque, for that long
  and forgets them after a compaction. A Claude reply that the API pauses
  after many searches goes on in the same step, at most three times. Each
  part has its own `usage` record and price, and the last one gives the
  context use.
- **Never twice.** A reply that breaks off after a search is not sent
  again, since the search was billed, and neither is one that goes on after
  a pause and no longer fits the model. The turn ends and says so. Such a
  reply is recorded without usage, so the cost of the turn is unknown.
- **What is shown.** Each search is one Core item, `Item::Search`, with its
  words, how it ended and at most 20 pages. The words left the machine, so
  they show in full up to 4,000 characters, with `…` after a cut and `\u{fffd}`
  for each invisible character. A page is kept only if its address is plain
  `http` or `https` with a plain host and no user name. Another address that
  the model opened shows as text. A title goes on one line without control,
  invisible or direction characters.
  Citations become Markdown links that name the host. The session record
  and the [event stream](#event-stream) carry the item as `web_search`, and
  the record's addresses are checked again when they are read.
- **Commands.** Desktop asks about every command while a turn can search,
  also one the user allowed in the chat, since a page could try to make the
  model run it.
- **Later turns.** They get the answer with its links, as text, and not the
  search or the pages.
- **Cost.** A reply's `web_searches` are priced at $0.01 each on top of its
  tokens. With a ChatGPT plan they have no price and use up the plan.

The tests use made-up replies: [both providers](../crates/axio-runtime/src/provider/tests/web_search.rs),
[the engine](../apps/cli/tests/cli/runs/web_search.rs) and
[Desktop](../apps/desktop/src/agent/tests.rs). With an API key, no search has run
against a live provider. With a ChatGPT plan, one request with this search
and no other tool ran on 30 December 2026: OpenAI accepted the index setting
and searched once. The search next to Axio's own tools, and a request that
carries an earlier search of the turn, have not run against the live plan.

## Chat Completions provider

[`Chat`](../crates/axio-runtime/src/provider/chat.rs) runs the
[Chat Completions codec](#offline-chat-completions-codec) for an
endpoint the user defines in [settings](#settings-and-trust). It shares
the Responses provider's transcript mapping and its request,
cancellation and failure handling.

- **Endpoints.** Requests go to the endpoint's base URL followed by
  `/chat/completions`. A base URL is absolute, without credentials, a
  query or a fragment. A remote endpoint must use HTTPS. A local one, a
  model server on this machine, may use plain HTTP or HTTPS. Its host,
  when an address, must be loopback, and every request is limited to
  loopback in the transport, so a name that resolves elsewhere is
  refused before anything is sent
  ([decision 19](decisions.md#19--local-model-servers)).
- **Credentials.** The provider takes the endpoint's own key, or none,
  and never reads a variable itself. A key travels only in the
  authorization header; without one, no authorization header is sent.
  Redirects are reported, never followed, with or without a key.
- **Conversation.** As for Responses: the instructions as a system
  message, then the conversation before the turn, the prompt and the
  turn's items. An endpoint the user
  defines is sent no output limit, so the server's own applies, since
  local models differ in what they accept. OpenCode Go's requests carry
  `max_tokens`, the built-in providers' usual output limit. A
  [reasoning level](#reasoning-levels) is sent only from the
  levels the endpoint lists. The API has no prompt cache key.
- **Reasoning.** Only OpenCode Go's requests send reasoning back, in
  `reasoning_content`. DeepSeek's
  [thinking mode](https://api-docs.deepseek.com/guides/thinking_mode)
  documents that a request with tools must pass back the
  `reasoning_content` of every earlier assistant message, which joins
  the model's context, and that a request without tools ignores it.
  Moonshot's [thinking guide](https://platform.moonshot.ai/docs/guide/use-kimi-k2-thinking-model)
  asks the same for `kimi-k3`, which always keeps earlier reasoning. In
  live runs on Go without it, `deepseek-v4.1-flash` planned almost every
  step of a task again from the start. Every Go model gets the field,
  since Go returns reasoning in it and the models it offers ask for it
  back. Go's requests therefore carry the reasoning of every assistant message
  the conversation still holds, from earlier turns too, when they
  declare tools, and a summary request, which declares none, carries
  none. The session log keeps reasoning items, so a continued session
  sends them as well. Compaction keeps a final answer without the
  reasoning before it, and that message goes without. An endpoint the
  user defines is never sent the field, since a server that follows the
  API may refuse it. Reasoning from an earlier model of the session goes
  back too, until a model switch drops it
  ([PRV-009](capabilities/providers.md#prv-009--switch-model-mid-session)).
- **Failures.** The same kinds and classes, sent again by the same
  rules, plus `NotLoopback` for a local endpoint that resolved
  elsewhere. Some servers send a numeric `code`; the error's `type`
  classifies it then. An error chunk before any delta whose code is
  429, 503 or 529, or names a rate limit or an overload, is one the
  stream reported. One whose code or type is `context_length_exceeded`
  or `exceed_context_size_error` is a too-long request the stream
  reported. A server that puts the error at the top of the body, with
  a numeric `code` and a generic type, is judged by its message, as
  above.

The [tests](../crates/axio-runtime/src/provider/tests/chat.rs) replay
the Chat fixtures from the loopback server: a keyless file task across
three requests with every header and body and the byte-stable prefix; a
configured key only in its header; instructions and earlier turns;
reasoning sent back to OpenCode Go within a turn and from earlier turns
only with tools, and never to another endpoint; each
failure class; a redirect with and without a key; a name that resolves
to loopback and one that resolves beyond it; the endpoint rules; and
cancellation while waiting for the head.

## Model registry and usage

The [model registry](../crates/axio-models/src/models/mod.rs)
answers what a known model accepts and what it costs, and
[usage](../crates/axio-models/src/usage.rs) records what each reply
spent.

**Catalogue.** A [catalogue](../crates/axio-models/src/models/catalogue.json)
is bundled into the executable. It is parsed once, on the first lookup,
and lookups never use the network. Its `format` is 1; a catalogue in a
later format is refused as one this version cannot read. Each model
has its `provider` (`openai` or `anthropic`), `id` and any `aliases`,
such as dated snapshots, and, where the provider publishes them, its
`context_window`, `max_input`, `max_output` and `input` kinds (`text`,
`image`, `audio`, `video` or `pdf`), with the `source` page and the date
it was `checked`. `prices` gives US dollars per million tokens for
`input`, `output`, `cache_read` and `cache_write`, `tiers` that apply
above a number of input tokens, the cache lifetime that `cache_write`
buys in `cache_write_minutes`, and their own `source` and `checked`
date. `reasoning` gives the [reasoning levels](#reasoning-levels) the
model accepts, in increasing order and empty for a model without any,
the `default` level it uses when a request names none, where its
documentation says, and for an Anthropic model whether its `thinking`
is `adaptive` or takes a `budget`, with its own `source` and `checked`
date. Anything left out is unknown, never zero. Parsing refuses
unknown fields, duplicate ids or aliases within a provider, zero
limits, unsorted tiers, sources that are not HTTPS, malformed dates,
prices with more than six decimal places, unknown or unordered levels,
a default that is not one of the levels and a way of thinking for a
model without levels. `web_search` is there when the provider's page for the
model lists its web search, as a `source` and a `checked` date. Only a
ChatGPT plan's models need it. `axio models --json` says for each model
whether [Desktop can let it search](#web-search), as `web_search`.

The bundled entries come only from the providers' own pricing and model
pages. Rates are converted to whole picodollars (10⁻¹² US dollars) per
token, so every published price is exact and sums never round.

**Lookup.** The [provider choice](#headless-tasks) looks a model up only
when a built-in provider's model is chosen, so help, version and runs
with the development script never parse the catalogue. A model is found
by its id or an alias under its provider. An endpoint's model has no
entry, whatever its id, because the endpoint's own server decides what
it runs. `Provider::known` gives the entry, for the context window and
input kinds, or none. For development and tests, `AXIO_DEV_MODELS`
names a catalogue file, at most 1 MiB, that replaces the bundled one; a
file that cannot be read or parsed exits 2 and names the variable.

**Cost.** `Model::cost` estimates one reply. The reply's input,
including its cache reads and writes, picks the highest tier whose
threshold it passes, and that tier prices every token of the reply.
Uncached input, cache reads, cache writes and output, with reasoning
tokens counted as output, are each multiplied by their rate. The
estimate is unknown when the model has no prices, a count that is not
zero has no rate, or the reply did not say how many tokens it read from
or wrote to the cache and those rates differ from the input rate. A
provider that reports its own cost would replace the estimate; none does
yet, so every cost is marked as an estimate.

**Threshold.** `Model::threshold` gives the context use over which a
turn compacts before its next request
([below](#instructions-and-compaction)): nine tenths of the model's
input room. The room is the context window less the reply a request
may ask for, which is the lesser of the model's `max_output` and the
output limit the turn's requests ask for, and at most `max_input`. That
limit is 32,768 tokens for the built-in providers, or up to 65,536 at
the [reasoning levels](#reasoning-levels) xhigh and max, so the
threshold is recomputed for each turn at its level. A request at the
threshold still has room for a whole reply. The tenth
left over absorbs the error of the measure and the step that crosses
the threshold, so the summary request, which is no larger than the
conversation it replaces, fits too. A model without a context window,
or with no room left, has no threshold.

An endpoint's model has no registry entry, so its window is the one
the user gives it in the endpoint's `context_windows`
([below](#settings-and-trust)), or unknown. The endpoint's server
decides how long a reply may be, so the room for one is a quarter of
the window, at most 32,768 tokens, and the threshold is nine tenths of
what is left: 5,400 for a window of 8,000. `Provider::window` gives the
window either way, for [context use](#instructions-and-compaction), and
`Provider::threshold` the threshold, with the user's
`compaction.thresholds` still first.

**Accounting.** After each step, the host takes the reply's usage from
its provider as a `Spent`: its purpose, `turn` or `compaction`, the
provider, the model, the usage as reported and the estimated cost.
Unreported counts stay unknown. `Totals` sums them per turn and per
session: each count is the sum over the replies that reported it, or
unknown when none did, and the cost is unknown as soon as one reply's
cost is. The session log records each `Spent` as a
[`usage` record](#record-format), and `Log::spent` sums every one in a
log, on every branch, since branching does not refund what was spent. A
resumed session starts from that total. A reply cut off by an
interruption or failure reports no usage and is not counted.

The [registry tests](../crates/axio-models/src/models/tests.rs) price a
reply from a synthetic catalogue against costs worked out by hand,
including cache reads and writes and a reply over a tier, keep unknown
prices and fields unknown, find models by id and alias, refuse a newer
format and each kind of malformed catalogue, work out thresholds with
and without an input limit, and check that every bundled entry has its
limits, a threshold, text input, prices and an official source and
date, and that each Anthropic model with levels says how it thinks. The
[usage tests](../crates/axio-models/src/usage/tests.rs)
sum totals and keep unreported counts and costs unknown.

## Reasoning levels

[Reasoning](../crates/axio-models/src/reasoning.rs) is one scale for
every provider: off, minimal, low, medium, high, xhigh and max. The
`--reasoning` flag of `axio ask`, the interactive `/reasoning` command
and the `reasoning` [setting](#settings-and-trust) choose a level, and
`default`, or no choice at all, leaves the model's own.

**Levels a model has.** For a built-in provider's model, the
[registry](#model-registry-and-usage) lists them. A model the registry
lists without levels takes none, and one it has no `reasoning` for, or
does not know, has unknown levels. An Anthropic model's levels count
only with its way of thinking. An endpoint's models have the levels its
`reasoning` field lists, or unknown levels when it lists none. The
script provider has none to send.

**Choosing.** A chosen level the model has is sent. One it lacks
becomes the nearest it has, the higher of two as near, and a level
asked of a model without levels or with unknown levels is not sent at
all, so a request never carries a field the model might refuse. Each
of these says so in a notice: on stderr for `axio ask` and in the
transcript of the interactive session. With no level sent, the model
uses its own default, which the registry may name.

**Wire formats.** The level sent becomes:

| Provider | Field | Off | Other levels |
| --- | --- | --- | --- |
| Responses | `reasoning.effort` | `none` | The level's name |
| Chat Completions | `reasoning_effort`, after `max_tokens` | `none` | The level's name |
| Messages, adaptive | `thinking` and `output_config.effort` | `thinking: {"type":"disabled"}` | `thinking: {"type":"adaptive"}` and the level's name as the effort |
| Messages, budget | `thinking` | `thinking: {"type":"disabled"}` | `thinking: {"type":"enabled","budget_tokens":N}` |

A budget is 1,024 tokens at minimal, 2,048 at low, 8,192 at medium,
16,384 at high, 24,576 at xhigh and 32,000 at max, always below the
request's output limit. Reasoning counts toward that limit, so at xhigh
and max a Responses or Messages request raises it from 32,768 to
65,536 tokens, or to the model's own limit when that is lower, never
below the usual. Chat Completions requests to an endpoint the user
defines send no limit; OpenCode Go's carry the usual one. The
[compaction threshold](#model-registry-and-usage) leaves room for the
limit of the turn's level, so a higher level compacts earlier.

**Summary requests.** A compaction's summary request reasons at the
turn's level up to high: the highest level the model has at or below
both, or the model's own when the turn's is. It keeps the usual output
limit. A summary is bounded writing, so the two highest levels, and the
larger limit they bring, would make every compaction dearer for little
gain, while a lower level the user chose to save cost holds for the
summary too.

**Status.** `/reasoning` shows the level sent and the levels the model
has, or why none is sent, and the JSON [result](#event-stream) has a
`reasoning` field with the level asked for, the level in effect and the
model's levels. A change applies from the next request, and the session
records a [`reasoning` record](#record-format) before the request that
first uses it. A changed level changes the request's settings, so the
provider's cache of the earlier prefix no longer applies.

The [level tests](../crates/axio-models/src/reasoning/tests.rs) check
the names, the order and the nearest level. The codec tests check the
exact bytes of each field, and the
[command tests](../apps/cli/tests/cli/reasoning.rs) send every level of a
synthetic catalogue to the Responses and Messages APIs from the
loopback server, clamp a level with its notice, send nothing for
unknown levels, an empty list or no choice, let the flag win over the
setting, send an endpoint only the levels it lists, refuse an invalid
level and record each change before the prompt it applies to. They also
check that the same conversation compacts at max but not at the
model's default, since max leaves less room for input, and that a
summary request asks for high at most, with the usual output limit.

## File tools

[`Files`](../crates/axio-runtime/src/files/mod.rs) in the runtime holds a
working directory and the change ledger. It declares five tools for
`Turn::run_steps` and is the executor for their calls. `read_file`,
`find_files` and `search_files` are read-only. `edit_file` and
`write_file` are mutating, so Core runs them one at a time in reply
order. Relative paths resolve against the
working directory and absolute paths are taken as they are. `locate`
names the file a call would reach, following a final symbolic link, so
a host can check the call before it runs. `preview` works out the change
an edit or write call would make, checked as the call would be, and
returns its counts, diff and the hash of the content it started from
without writing anything, so a host can show it for approval and check
that it still holds afterwards. `axio ask` gives the current directory
and checks every call against its [approval rules](#headless-tasks)
first; the [interactive session](#interactive-session) also asks.

- **Read.** A UTF-8 file without NUL bytes, from a line offset, as
  numbered lines. A read stops at 2,000 lines or 64 KiB, whichever comes
  first, shortens a line over 2,000 bytes and ends with the range shown
  and the offset to continue from. Nothing past the caps is kept, since
  there are no sessions to hold it, and the hint says so. Other files
  are refused with their size, without content.
- **Edit.** Give `old_text` and `new_text` for one replacement or an
  `edits` array of 1 to 100 objects with those fields. Each pair may
  set `replace_all` to true to replace every match. Otherwise its old
  text must occur exactly once, counting overlapping occurrences.
  All pairs match the original file. Overlapping matches, more than
  100,000 matches in total or a standalone omission marker such as
  `// ... rest of code ...` in the replacement cancel the whole call.
  Approval covers one preview and the ledger records one atomic write.
  A miss returns the closest run of
  current lines, scored by shared character pairs, with its line range.
  Old text that does not match as given is tried again with the file's
  line endings, and the new text takes the endings of the text it
  replaces. A byte-order mark is kept.
- **Write.** Creates a file and missing folders, or replaces a whole file
  with the old file's line endings and byte-order mark.
- **Find.** Files below a folder of the working directory whose paths
  match a glob, listed from the working directory, by the
  [walker](#file-walker) below, without what the host's deny rules
  [withhold](#headless-tasks). `path` names the folder, the working
  directory by default, and the pattern matches paths relative to it:
  `*` and `?` stay within a name, `**` as a whole segment crosses
  folders, `[...]` takes sets, ranges, POSIX classes and `!` or `^`,
  `{a,b}` chooses, and `\` makes the next character literal. The
  result lists at most `limit` paths, 500 by default and at most, and
  64 KiB, then says how many matched, how many it did not list and how
  to narrow the search. `count_only` returns only the count. A search
  that finds nothing says that ignored paths were skipped and, for a
  pattern without `/`, that it searched only the folder itself. A
  pattern that is absolute, leaves the folder or ends in `/` fails with
  what to send instead.
- **Search.** The lines of files that match a regular expression or,
  with `literal`, text as written, by the [content search](#content-search)
  below. `path` names a folder, searched by the walker as `find_files`
  searches it, or one file, which is searched even when ignored. `glob`
  keeps the files whose paths below the folder match, with `find_files`'s
  glob rules. The result lists each file's path and its matching lines
  as `N:line`, with `context` lines around them as `N-line`; or, with
  `files_only`, the files, or with `count_only`, each file's count. It
  lists at most `limit` lines or files, 100 by default and 500 at most,
  and 64 KiB, from `offset`, and says how many lines and files matched
  in all and how to see the rest.
- **Results.** An edit returns `+N -M` and the first changed line.
  The approval preview and whole-file replacement result include one
  unified hunk around the changed lines, with three lines of context and
  at most 80 changed lines. A failure starts with its class, such as
  `not-found`, `several-matches`, `stale`, `unread`, `protected` or
  `link`. Files over 8 MiB are refused.

The [ledger](../crates/axio-runtime/src/files/ledger.rs) keeps the
SHA-256 of the content the model last read or wrote for each resolved
path, and records each change's hash before and after. A change applies
only while the file still has that hash. A file that exists but was
never read is refused, and a missing file can be created without a
read. Each call that succeeds also returns the path and hash it left in
the ledger, which the hosts record with the call's result in the
[session log](#record-format), and `restore` replaces the ledger's
hashes with those a log's branch recorded. A
[continued session or a branch](#resuming-and-branching) therefore
guards changes with the reads made on its branch. The new content goes
to a temporary file in the same folder,
which is synced, given the old file's permissions and renamed into
place. Just before the rename the file is read again, and a change made
since the first check makes the edit stale. Any failure removes the
temporary file. A refused change writes nothing, except that a write
that fails late may leave the folders it created.

Changes are refused for a symbolic link, for a file with more than one
hard link and for anything inside `.git`, `.hg`, `.jj` or `.svn`,
judged after resolving folder links. Reads may follow links. On
Windows the link count comes from the file's handle, because the
standard library does not expose it there. A killed process can leave a temporary file named
`.axio-<process>-<n>.tmp`. The [tests](../crates/axio-runtime/src/files/tests.rs)
use a private temporary folder per test, inject a change between the
temporary write and the rename, and run scripted turns that read and
edit a file, including one where the file changes between the two, and
one that finds a file and reads it by the path it was given.

The file picker refreshes its index in the background after edits, writes,
shell or process calls and applied undo operations. A turn batches changes
until it ends unless the picker is open. The previous index stays visible
during a refresh. Opening the `@` picker schedules a scan too, picking
up external changes on the next visit without polling an idle workspace.
Typing while the list stays open does not schedule another scan.

Each distinct file mention contributes its selected text once. A prompt
record keeps the typed `text` separate from the optional `attachments`
suffix. Model history uses both. The session list, resumed transcript
and branch editor use only the typed text. Sending a revised draft
reads the files again under current permissions. The record also stores each attached file’s resolved path and digest
in an optional `reads` array. Resume applies these reads before the
turn’s tool results, so an edit made during that turn remains the last
known version. Earlier prompts without attachments omit the array.

### Pictures

A prompt from Desktop can bring up to five pictures.
[`pictures`](../crates/axio-runtime/src/pictures.rs) accepts whole PNG
and JPEG files of at most 1,568 pixels on each side and 1.5 MB. It walks
the parts of a file from its first byte to its last without decoding the
picture, so a cut-off, padded or wrongly labelled file is refused. The
file's name plays no part.

Desktop makes such a file from whatever the user pasted, dropped or
chose. It picks the reader by the first bytes, decodes within fixed
limits and writes a new file, which drops all other data in the old one.
The turn's [folder](../crates/axio-runtime/src/runs.rs) holds the files as
`picture-N` and lists the digest and size of each. The engine stops
before the turn starts if one is missing, changed or not listed.

- **Kept.** The files go to `blobs/` before the prompt is recorded, and
  the record lists them. A log never holds their bytes.
- **Sent.** Core places the pictures of a prompt right before its text.
  Each request carries the newest pictures of the branch, up to 20 and
  9 MB. Above 20, the oldest leave ten at a time, so that not every new
  picture changes the start of a request that the provider may have
  cached. A line after the prompt's text gives their number and sizes and
  stays when the pictures leave. Compaction keeps those of the latest
  prompt.
- **Models.** Only a model whose registry entry lists `image` input gets
  pictures. For a [ChatGPT plan](#chatgpt-plan-access) the entry of the
  API model with the same ID counts, since a plan serves
  [what its model accepts](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations).
  With another one a new picture is refused before anything is
  recorded or sent, and pictures from before the switch stay out of its
  requests. The note about the switch says so. They go along again after
  a switch back. `axio models --json` gives the same fact as `pictures`.
- **Missing files.** A picture whose file is gone or no longer has its
  digest stays out, with a warning.

### File walker

[`walk`](../crates/axio-runtime/src/files/walk.rs) lists the files
below one folder of the working directory, for `find_files`,
`search_files` and the `@` file index. `Walk::new` resolves and checks
the folder and loads the ignore rules above it once. `run` calls a
visitor with each file and lets the caller skip a folder before it is
read, which is how a search prunes folders its pattern cannot reach;
`paths` collects every path for a quick candidate list. Both return how
the walk ended. The walker knows nothing of approval rules:
[`Withheld`](../crates/axio-runtime/src/files/withheld.rs) turns the
host's rules into a check for each folder and file, for one search
tool, which a search applies through `run`'s callbacks and other
listings can too.

- **Confinement.** The folder must be inside the working directory and
  outside version-control internals. Folder links are never followed. A
  file link is listed only when its target is a regular file inside the
  working directory and outside those internals, so every listed path is
  one `read_file` reads without approval.
- **Ignore rules.** `.gitignore` files apply at every level with Git's
  semantics: comments, escapes, trailing spaces, negation, anchoring by
  a leading or middle `/`, folder-only rules, `**`, brackets, the last
  matching rule winning, a deeper file winning over a shallower one and
  no re-inclusion below an ignored folder. The repository is the
  nearest folder above or at the working directory holding `.git`; its
  `.git/info/exclude`, reached through `gitdir:` and `commondir` for a
  linked worktree or submodule, applies below every `.gitignore`.
  Outside a repository the working directory's own `.gitignore` files
  still apply, and a nested repository starts its own rules, as Git
  does inside it. `.git`, `.hg`, `.jj` and `.svn` are always skipped.
  Hidden files are listed, since the project keeps configuration there.
  The user's global excludes file and `core.excludesFile` are not read,
  so a search gives the same answer on every machine and for every
  user, and an ignore file over 1 MiB is not read. Matching is
  case-sensitive on every platform, where Git follows
  `core.ignorecase`, and `?` and sets take one character rather than
  one byte. A folder named in `path` is searched even when a rule
  ignores it, so a search can still reach generated or vendored files
  when asked to.
- **Bounds.** A walk stops after 200,000 entries or 10 s, and at the
  next entry once its `Cancel` is cancelled, which the hosts tie to the
  turn's stop token. It returns why it stopped, the entries it read and
  the folders it could not read, which it skips.
- **Order and names.** Each folder's entries are sorted by their bytes
  and walked depth first, so the order is the same on every platform.
  Paths use `/` on every platform and start from the working directory.
  A name that is not valid UTF-8 is shown with replacement characters
  and marked inexact, since a tool cannot name it back.

The [glob](../crates/axio-runtime/src/files/glob.rs) and
[ignore](../crates/axio-runtime/src/files/ignore.rs) matchers are Axio's
own and use no dependency. A pattern is at most 4,096 bytes and 127
folder levels, and braces expand to at most 64 patterns. The
[ignore cases](../crates/axio-runtime/tests/fixtures/gitignore.txt)
were each checked against `git check-ignore` by the
[checker script](../crates/axio-runtime/tests/fixtures/gitignore.py),
and the [walker tests](../crates/axio-runtime/src/files/walk/tests.rs)
run them without Git. They also cover order, separators, links,
version-control internals, nested repositories, linked worktrees, both
limits, cancellation, unreadable folders and names that are not valid
UTF-8.

### Content search

[`search`](../crates/axio-runtime/src/files/search.rs) reads each file
the walker finds, or the one file `path` names, and its
[matcher](../crates/axio-runtime/src/files/search/matcher.rs) finds the
matching lines. It runs in the calling thread, as every file tool does,
which is the main thread for `axio ask` and the worker for the
interactive session, never the I/O thread. There is no CPU pool yet.

- **Matching.** Each line is matched alone, without its line ending, so
  `^` and `$` anchor to the line, a match never spans lines and a
  pattern with a line break finds nothing. A literal pattern, and a
  regular expression made only of literal characters, is found with
  the standard library's substring search and never compiled as a
  regular expression. Another regular expression is compiled by
  [`regex-lite`](decisions.md#25--content-search-backend), with a 1 MiB
  size limit, and the matcher reads from the pattern the longest run of
  literal text every match must contain: characters outside groups and
  classes, less any made optional by `?`, `*` or a count from 0, and
  none at all when the pattern has `|` or inline flags. Only the lines
  that hold that text go to `regex-lite`. Without such text, it scans
  the file in blocks of whole lines of about 64 KiB, and a match that
  runs past its line is judged again on the line alone. `ignore_case`
  folds ASCII letters only in both modes, as `regex-lite` does; `\w`,
  `\d`, `\s` and `\b` are ASCII, `\p{..}` classes, look-arounds and
  backreferences are not supported, and the tool's description says so.
- **Files.** A file is read whole, up to 8 MiB. One with a NUL byte in
  its first 8 KiB is binary; it and any larger file are skipped and
  counted. A UTF-8 byte-order mark is not part of the first line. Text
  that is not valid UTF-8 is searched with each invalid sequence read as
  U+FFFD, and the result counts such files among those with matches and
  says that `read_file` cannot open them.
- **Results.** Matches come in walk order and line order, so `offset`
  continues an earlier search. Context lines stop short of a match that
  is skipped or not listed, so every `N:` line is one counted match, and
  `--` separates groups that do not touch. A line over 500 bytes is cut
  to 500 bytes around its match, a quarter of them before it, or from
  its start for a context line, and says how long it was.
- **Bounds.** The walk's limits of 200,000 entries and 10 s apply. A
  search checks its `Cancel` before each file, before looking for each
  next match and between blocks, so it stops in the time one substring
  search, one block or one line's regular expression takes.

The [tests](../crates/axio-runtime/src/files/search/tests.rs) cover each
mode, paging, the byte cap, cut lines, context, encodings, binary and
large files, deny and ask rules, and cancellation, and check against
`regex-lite` that narrowing by literal text never misses or adds a
line. An ignored test times searches over 100,000 files and how long
one takes to stop once cancelled.

## Session log

The runtime's [session store](../crates/axio-runtime/src/session/mod.rs)
keeps one append-only log per session, `<id>.jsonl`, with a lock file
`<id>.lock` beside it. `axio ask` and the interactive session record
every turn, and both can [continue a session](#resuming-and-branching).
Content-addressed blobs and the session index are later work; the
whole output of a cut command result is [saved](#saved-output) beside
the log.

**Location.** When `AXIO_DIR` (a working name) is set, sessions live in
`$AXIO_DIR/sessions`, and a relative value is an error. Otherwise they
live in `$XDG_DATA_HOME/axio/sessions`, or `~/.local/share/axio/sessions`
when that variable is unset or relative, on Linux and macOS, and in
`%LOCALAPPDATA%\axio\sessions` on Windows. `AXIO_HOME` and `~/.axio` are
never consulted
([decision 8](decisions.md#8--data-location-and-earlier-data)). Nothing
is created until the first session is. [Places](../crates/axio-io/src/places.rs)
resolves this data folder and the configuration folder once, for
sessions, instruction files, settings and trust decisions.

**Privacy.** On Unix, directories the store creates are 0700 and files
0600. Files are opened without following a symbolic link, and the
sessions directory itself must not be one. On Unix, the store is
refused, with exit code 1, when the data folder or the sessions folder
belongs to another user or is writable by group or others; the message
names the folder and the `chmod` that fixes it. Windows refuses reparse
points and relies on the owner-only access that files inherit from the
local application data directory; it does not inspect access control
lists.

### Record format

A log is UTF-8 text with one record per line, each ending in a line
feed. A record is a compact JSON object with these fields, written in
this order:

```text
{"seq":N,"parent":P,"kind":"K","body":{...},"crc":"hhhhhhhh"}
```

- `seq` counts records from 0, so it is the line number minus one.
- `parent` is `null` for the first record. Otherwise it is the `seq` of
  an earlier record, the previous one within a branch. A record whose
  parent is not the record before it starts a branch.
- `kind` names the body's shape, listed below.
- `crc` is the CRC-32C (Castagnoli: reflected polynomial `0x82F63B78`,
  initial value and final XOR `0xFFFFFFFF`, so `123456789` gives
  `e3069283`) of the line's bytes before its final 18 bytes,
  `,"crc":"hhhhhhhh"}`, as eight lowercase hexadecimal digits.

| Kind | Body |
| --- | --- |
| `session` | Only at `seq` 0: `format` (an integer), `id`, `created` (milliseconds since the Unix epoch), `workspace` and, for a session that recorded one, `environment`: the [environment section](#instructions-and-compaction) its requests send. In a chat that another agent answers, `agent`: its `id`, `kind` (`claude`, `codex` or `acp`) and `name`. `needs`, if it is there, lists features a reader has to know |
| `prompt` | The typed `text`, optional `model` (provider and id), model-facing `attachments` suffix, file `reads` and `pictures`: for each one the `sha256` of its file under `blobs/`, its `type` (`image/png` or `image/jpeg`), `width` and `height` |
| `instructions` | `files`: each instruction file the session found, in prompt order, then those left out, with `path` (its name as shown to the user), `source` (`personal` or `project`), `state` (`loaded`, `truncated`, or why it was left out: `link`, `total`, `text` or `unreadable`), `bytes` sent to the model and, for a file that was read, its `size` |
| `compaction` | `boundary`, `before`, `after` and `summary`, as [below](#instructions-and-compaction) |
| `item` | One finished Core item, by `type`: `message` or `reasoning` with `text`; `web_search` with `query`, `status` (`done`, `failed`, or `later` when a later reply has its outcome) and `sources`, each with a `url` and any `title`; `tool_call` with `call_id`, `name` and `arguments` (the model's JSON text); `tool_result` with `call_id`, `status`, `output` and, for a file call, `seen` |
| `interrupted` | `stop`: why the turn stopped early, one of `cancelled`, `input`, `provider`, `output`, `step_limit` and `tool` |
| `reasoning` | `requested`: the level the flag, setting or command asked for, or null for the model's own, and `level`: the level the turn's requests carry, or null when they carry none; a summary request carries it up to high. Written before the prompt or `/compact` it first applies to, when it differs from the branch's latest `reasoning` record |
| `usage` | What one reply spent: `purpose` (`turn` or `compaction`), `provider`, `model`, `usage` with the counts the [result](#event-stream) lists, or null when the reply reported none, and `cost`: `usd` and `source` (`estimate`), or null when unknown. Written after the step's items, or after its `compaction` record, before the next commit. A reply the provider [paused](#web-search) has one for each part |
| `file_change` | One applied `edit_file` or `write_file` write: `call_id`, resolved `path`, `before` (SHA-256 hex of the prior bytes, or `null` when created) and `after` (SHA-256 hex of the written bytes). Exact bytes live in content-addressed files under `blobs/` beside `sessions/` |
| `command_changes` | Workspace paths changed by one `shell` call: `call_id`, sorted canonical `paths`, and `incomplete` (whether the workspace snapshot walk hit its entry or time bound). Written only when paths changed or the walk was incomplete |
| `undo` | One `/undo` that reverted a turn's change set: `turn` (the prompt's `seq`), `restored` (paths reverted or removed) and `kept` (paths left untouched because they changed outside Axio) |
| `agent` | Only in a chat that another agent answers: `session`, the agent's own id for the conversation, and the agent's `version` if known. Written before the prompt goes to the agent, and again when either changes. The last one on the branch counts |
| `delivery` | Only in such a chat: the `message` with this id is `sending`, `arrived` or `not_arrived`, by `state`. The first one about a message comes right after its text, a `prompt` or an `item` of type `steer`, and later ones name the same id. `sending` is durable before the first byte goes to the agent. Without a later state nobody knows whether it arrived, and it is not sent again by itself |
| `turn_ended` | Only in such a chat: the `run`, the turn's `outcome` (`completed`, `interrupted` or `failed`), the `cause` of a failure and `cleanup` (`complete`, `incomplete` or `unknown`): whether all that the agent started has ended. A `prompt` without it is of a turn that was cut off. A turn that failed before its prompt was written leaves neither |
| `commit` | `{}`. Every earlier record was synced before anything after it was written |

A tool result's `status` is `running`, `done`, `failed`, `interrupted`
or `not_run`. Only `done` and `failed` hold the tool's own output. A
`not_run` result also has a `reason`: `truncated`, `unknown`, `invalid`,
`refused` or `stopped`, and `stopped` adds a `stop` as above. Items appear in
transcript order, each tool call before its result.

A `done` result of `read_file`, `edit_file` or `write_file` also has
`seen`, written before `output`: the `path` the call resolved and the
`sha256` of the content it read or left, as 64 lowercase hexadecimal
digits. It is what the change ledger then holds for that file, so a
resumed session can restore the ledger; it never holds the file's
contents. Only a `done` result has it. A call that failed or was
refused records nothing, and so does one whose result came after its
turn had stopped, which is recorded as `interrupted` although the tool
ran. A call whose path is not UTF-8 records nothing either. A reader
ignores `seen` on any other result, and ignores one that is malformed.
This synthetic turn read a file and answered:

```json
{"seq":0,"parent":null,"kind":"session","body":{"format":1,"id":"019b2a7c4e10-5f3a9c2e7d41b806","created":1765700000000,"workspace":"/work/project"},"crc":"e7c35880"}
{"seq":1,"parent":0,"kind":"prompt","body":{"text":"Read a.txt"},"crc":"703ec4ab"}
{"seq":2,"parent":1,"kind":"item","body":{"type":"tool_call","call_id":"c1","name":"read_file","arguments":"{\"path\":\"a.txt\"}"},"crc":"91589b5e"}
{"seq":3,"parent":2,"kind":"commit","body":{},"crc":"4b6926ea"}
{"seq":4,"parent":3,"kind":"item","body":{"type":"tool_result","call_id":"c1","status":"done","seen":{"path":"/work/project/a.txt","sha256":"5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03"},"output":"hello"},"crc":"66ad597c"}
{"seq":5,"parent":4,"kind":"item","body":{"type":"message","text":"It says hello."},"crc":"2e6af9d5"}
{"seq":6,"parent":5,"kind":"commit","body":{},"crc":"9c61fb2a"}
```

Standard tools can read a log. For example,
`jq -c 'select(.kind == "item") | .body' <id>.jsonl` prints the items.

**Versions.** The header's `format` is 1, or 2 for a chat that another
agent answers. A later format number means a reader of this version
could misread the log, so such a log opens read-only, and so does one
whose `needs` names a feature this version does not know. No feature has
a name yet. Format 2 adds the records `agent`, `delivery` and
`turn_ended`, and its tool calls have ids of the form `RUN/ITEM`, since
each turn of another agent counts from 1. The number 2 keeps an Axio
that knows only format 1 from going on with such a chat under a model of
its own: it lists and shows the chat and changes nothing. This version
lets only the agent with the header's `id` and `kind` go on with it,
whatever its name is now, and opens a log read-only when its number and
its `agent` do not fit together. Within a format, new kinds, item types,
statuses and fields may be added. Readers ignore fields they do not know
and return a placeholder for each record they cannot interpret, so
nothing is dropped silently. `seen` was added within format 1. An
earlier reader ignores it and resumes with an empty ledger, as before,
and a ledger that knows less only refuses more. An earlier writer that
continues a log records file results without it, which a later reader
[treats](#resuming-and-branching) as forgetting what came before.
`usage` was added within format 1 too. An earlier reader keeps each such
record as a placeholder, which changes nothing in the conversation it
rebuilds, and an earlier writer that continues the log records no usage
for its own replies, so the session total leaves them out. A malformed
`usage` body is damage, like any other record a reader of this version
cannot decode. `reasoning` was added within format 1 as well. An earlier
reader keeps it as a placeholder, and a level this version does not
know, from a later Axio, gives a placeholder too.

A prompt's `pictures` were added within format 1. An earlier reader
ignores them and keeps the line that names them. A picture of a `type`
this version does not know is left out, and a malformed entry is damage.

The header's `environment` was added within
format 1. An earlier reader ignores it and continues the session
without the section, and a log written without it is continued without
one, so its later requests keep the bytes of its earlier ones.
`file_change`, `command_changes` and `undo` were added within format 1
too. An earlier reader keeps each as a placeholder and ignores them when
rebuilding the conversation; a newer reader on an older log sees no
undoable changes. Prior and written file bytes are stored atomically in
private content-addressed files under `blobs/<sha256>` (0700 directory,
0600 files, no symlinks) beside `sessions/`. Resuming never opens blob
files, and `/undo` verifies each blob's SHA-256 before restoring it. A
record that names a blob, in this or a later format, writes its digest as
64 lowercase hexadecimal digits, because [deletion](#deletion) looks for
those.
Live turns and replay both track whether each write started with the
previous write's exact bytes. A broken chain or a command touching the
same file prevents restoring it, even if the final bytes match.
A partial undo removes only the edits it restored. Skipped files and
failed writes remain eligible for retry, including after resume.
A turn that also recorded shell changes keeps its command paths and
incomplete scan flag even after the last file edit is undone. Both
the worker and log replay retain those turns for overlap checks. A crash
between restoring a file and committing the undo record can leave that
file listed as changed outside Axio. The hash check still applies.

### Writing and opening

A writer holds an exclusive lock on the session's lock file, using the
operating system's file locks, until it is dropped. The operating
system releases the lock when the process ends, however it ends. A
second writer fails at once with a clear error, and readers take no
lock. Each record is written in one pass. `commit` appends a commit
record and syncs the file, and does nothing when no record was written
since the last commit. After a failed write or sync, the writer refuses
everything else, and reopening the session repairs it.

`Writer::record` takes a Core turn's events. Core finishes items in any
order within a step, so the writer keeps finished items until the next
durable point and writes them in start order, which is transcript order.
It commits when each request starts, before each batch of tool calls
runs, and when the turn ends, after an `interrupted` record if the turn
stopped early. A step is therefore durable before the next one starts,
and a tool call is durable before it runs. Core ignores errors from the
final events of a turn, so a host checks `commit` afterwards.

`Store::open` takes the lock and verifies every line in order. Bytes
after the last line feed are a torn final record: opening truncates the
file to the last complete line and syncs it. A complete line that fails
its checksum, JSON, sequence, parent or header check is damage. Opening
then fails with its line and byte offset and does not change the file.
A log in a newer format fails as read-only before anything is changed.
`Store::read` takes no lock and changes nothing: it ignores a torn tail
and returns the records before any damage, with the damage. Records
after the last commit belong to a step that may not have finished.

The [tests](../crates/axio-runtime/src/session/tests.rs) cut the final
record at every byte offset and damage earlier records in several ways.
A test write layer fails each write call of a scripted session after
storing each possible number of its bytes, as a process killed mid-write
would, and fails each sync in turn. Reopening then yields exactly the
records that were completely written, and the commits the writer
acknowledged. The repaired file is a byte prefix of a clean run and
accepts new records. Power loss, which can lose writes the operating
system had accepted, is not simulated. Reading 1,000 turns (7,000
records, 1 MB) took 7.5 ms in a local release build, against the
Stage 06 resume target of 50 ms.

### Resuming and branching

Records form a tree through their parents. The active branch is the
chain of parents from the last record, and `Log::branch` rebuilds it
in one pass as the conversation a resumed session continues: a Core
`History` of each prompt and the items after it, each marked with its
record's sequence number, with each `compaction` record on the branch
applied where it was recorded. An `interrupted` record ends its turn
early, and commit and `instructions` records are skipped. Records of
kinds this version does not know are counted, and the interactive
session says how many it cannot show. Each request of a later turn
carries that conversation before its prompt, so the model sees the
whole branch, as compaction left it, and nothing from other branches.

- **The recorded folder.** A session named by `--session` is opened
  only in the folder its header records. Elsewhere the header is the
  only thing read: `axio ask` exits 2, and the interactive session asks
  before it opens, repairs or settles the log. Continuing it in another
  folder leaves the header as it was.
- **Calls that may have partly run.** A tool call is durable before it
  runs, so a process killed while a tool ran leaves the call without a
  result. The rebuilt conversation answers such a call as
  `interrupted`, saying its outcome is unknown and it was not run
  again, and `Writer::settle` records those answers when the session
  is opened for writing. Nothing is ever run again on resume. The
  branch also says how the latest turn ended: with an answer, stopped
  early for a reason, or unfinished because Axio exited during it, and
  which of its calls may have partly run. Both come from the latest
  turn's records, so a compaction that replaced those calls does not
  hide them.
- **Files the model saw.** The branch also rebuilds the change ledger:
  for each file, the `seen` of the latest `done` result on the branch
  that records it, sorted by path. The hosts restore their file tools
  from it, so a continued session edits a file that still has that
  content without reading it again, and an edit of one changed or
  removed since fails as stale and writes nothing. Compaction leaves
  the ledger alone, as it does in a running session. A `done` result of
  a file call with no `seen`, as an earlier Axio writes them, leaves
  what the model saw unknown from there, so the ledger forgets
  everything recorded before it. A log written wholly by an earlier
  Axio resumes with an empty ledger, as before.
- **Branches.** `Writer::branch` makes the next record follow an
  earlier one, committing first anything not yet committed so it stays
  on its own branch. A branch before a prompt follows that prompt's
  parent. Earlier records are never changed, so the old branch still
  rebuilds as it was (`Log::branch_from` its last record); choosing it
  again waits for a tree view. A branch's ledger is the one at its fork
  point: a change made on the old branch is stale to it, and a file only
  the old branch read or created is unread.
- **Compaction on a branch.** A `compaction` record belongs to the
  branch it was written on. A branch that starts before it does not
  contain it, so that branch is rebuilt from the full records it holds,
  without the summary; a branch that starts after it keeps the
  summary.
- **Finding a session.** `Store::latest` names the session of a
  workspace whose log was written last, reading only each log's
  header. `Store::find` lists the ids that start with a prefix, and an
  exact id is the only match. `Store::create_named` starts a session
  with a chosen id and refuses one in use. A log in a newer format, or
  with damage before its final record, cannot be opened for writing;
  the hosts then open it read-only, up to the damage.
- **Listing sessions.** `Store::sessions` lists a workspace's sessions,
  newest first, up to a limit, and counts the rest. It reads every
  header, then at most `Store::SUMMARY_BYTES` (128 KiB) of each session
  listed, for its first prompt and the prompts on the active branch of
  that part. A record cut by the bound is a torn tail, not damage. Each
  summary also gives the format, any damage, and whether a writer holds
  the lock, found by taking a shared lock for a moment without creating
  the lock file. Nothing is changed. The
  [listing tests](../crates/axio-runtime/src/session/tests/listing.rs)
  check the order, the workspace filter and the limit, a session held
  by a live writer, a newer format, damage and the read bound.

The [history tests](../crates/axio-runtime/src/session/tests/history.rs)
rebuild turns and their endings, settle a call killed mid-run exactly
once, branch before an earlier prompt and keep the old branch byte for
byte, apply a checkpoint only on its own branch, report calls that may
have partly run after a compaction replaced them, find the latest
session per workspace and sessions by prefix, and refuse a chosen id in
use. The [read tests](../crates/axio-runtime/src/session/tests/reads.rs)
record real file calls and restore the ledger from the log: an
unchanged file is edited without a read, a changed or removed one is
stale and left alone, a branch holds the reads of its fork point, an
older log resumes with nothing read, a file result written without
`seen` forgets the reads before it, a malformed `seen` or one on a
result that is not `done` is ignored, and a call that failed or whose
result came after its turn stopped records nothing. Resuming a
1,000-turn log (opening it for
writing, which verifies every record, and rebuilding its branch) took a
median of 36 ms in a local debug build and 5.2 ms in a local release
build with `resuming_a_thousand_turns`, against the 50 ms target. The
Performance reports workflow runs it in a release build on each platform
nightly and when started by hand. It reports the median in the job summary and fails
past 50 ms. Pull requests skip it, since wall time on shared runners is
too noisy to gate them.

### Deletion

`Store::delete` removes one session. It takes the session's lock and a
version from `Store::contents`, the SHA-256 of the whole log, so it only
deletes what the user was shown. A session that is in use, changed or
written in a newer format stays.

- **One step counts.** Renaming `<id>.jsonl` to `<id>.deleting` deletes
  the session. A process that stops before it leaves the session whole.
  After it, no command finds the session.
- **Then what it used.** The [folders](../crates/axio-runtime/src/runs.rs)
  of its ended turns go first, which Desktop has yet to show. One whose
  lock cannot be checked stays, and the deletion counts as unfinished. The
  renamed log still says which blobs it named. Those that no other log in
  the folder names are removed, then `<id>.outputs`, the lock file and
  `<id>.deleting` last. Other logs are searched for the digests as plain
  text, so a damaged log or one in a newer format protects its blobs as
  well.
- **Blobs that are being kept.** A writer holds `.blobs.lock` in the
  sessions folder, shared, from before it stores a blob until the record
  that names it is written. A deletion takes the same lock alone while
  it looks for unused blobs and removes them.
- **After a stop.** `Store::finish_deletions` finishes what a
  `<id>.deleting` shows to be unfinished. Each turn and each `axio
  sessions` command does so first, and Desktop runs one when it starts and
  finds such a file. Until then no new session can take the ID.
- **Opened at the same moment.** A writer looks for the log again once it
  has the lock, so no turn is written into a session that just went.

`axio sessions delete ID` prints what `Store::contents` found and a token,
and deletes nothing. The same command with `--snapshot TOKEN` deletes. It
accepts only the whole ID. With `--json` it reports files that could not
be removed as `left`.

Before Desktop calls it with the token, it removes its own copies about
the chat: the row in `chats.json`, drafts, queued follow-ups and the
entries in the lists of recent and open projects. A crash in between
therefore loses the chat's name but never keeps a name or draft of a
deleted chat. If the engine refuses, the chat returns to the window with
all of them, also those that the user had not yet chosen to recover. If
its answer is lost, Desktop looks whether `<id>.jsonl` is still there.
Without that file before the question, the session was deleted elsewhere,
and Desktop only clears its own copies. `axio sessions delete` leaves
those copies alone, since they hold text that was never sent.

The [tests](../crates/axio-runtime/src/session/tests/delete.rs) stop a
deletion before each change on disk, finish it and compare the folder with
one in which the session never was.

### Listing and export

`axio sessions` reads the headers of the logs in the data folder and
lists those created in the current folder, newest first. Each row shows
the ID, last write time in UTC, turn count and first prompt, with
`in use`, `newer format` or `damaged` where that applies.
`Store::session_page_matching` lets the CLI exclude IDs that redaction
would change before applying the offset and limit. Paged exports refuse
these IDs because the reader must verify the exact ID. Ordinary exports
still redact them. `--search` reads each eligible log in full and keeps the
sessions with a prompt on any branch that contains the phrase, ignoring
case. `--search-stdin` accepts the same phrase as one piped UTF-8 line
of up to 4096 bytes, keeping Desktop queries out of process arguments.

The default scope is `--search-in prompts`. For one search, add
`--search-in messages` to include replies. This scope searches the
redacted questions, mid-turn messages and replies on the active branch
in order. It excludes tool records and hidden reasoning. It requires
a visible single-line phrase of at most 4096 bytes. With `--json`, each
match adds a `match` object with `role` (`question` or `reply`) and
`excerpt` (up to 160 characters around the oldest match). Removing line
breaks and invisible characters can rejoin sensitive text, so Axio
redacts the excerpt again. It can still include sensitive information.
Desktop keeps excerpts in memory for the requested search.


`--select-stdin` instead accepts 1–128 distinct lowercase SHA-256 hashes
of UTF-8 session IDs, one per line. The selector filters names before
opening headers and still checks the workspace. Desktop uses it when a
project opens and on history requests, to include organized chats outside the
current page, and to recheck an exact match before export. It asks for more
than 128 in several requests and uses none of the answers if one fails.

Desktop keeps the names, pins and archive choices that the user gives chats
under `desktop/chats/<project hash>/chats.json` in the data directory. The
first such choice in a project makes the file. It has its own lease, version
check and atomic replacement, separate from draft recovery. It records
session ID hashes, manually entered names, pins, archive flags and change
times, for up to 1,024 chats in at most 512 KiB. A list that lacks a session
never removes its row, because a list can be incomplete. Only a full file
drops one row for each new one: the oldest whose session was missing from
the latest list, or else the oldest that is only archived. A change time
later than the clock counts as now. Opening a project finds its chats by
their hashes, without reading other sessions. Removing the project also
deletes this file, and [deleting a session](#deletion) its row. The file can
contain sensitive names even with the draft store’s text filter. It uses
owner-only permissions on Unix and per-user encryption on Windows. Session
logs remain unchanged.

`--offset` skips matching sessions in this folder. `--limit` bounds the
remaining rows, 50 by default, and an older remainder is counted on
stderr. Each request sees the current order. Resuming a session can move
it between requests. `--json` writes one object per line with the
fields `id`, `modified` (RFC 3339, UTC), `turns`, `partial` (the log
goes on past the 128 KiB read, so `turns` may be low), `state`
(`ready`, `in_use`, `newer_format` or `damaged`) and `first` (the first
prompt or `null`). `axio sessions export` finds a session as
`--session` and `--continue` do and reads it without the lock. It writes
the active branch as Markdown: each prompt under `## You` and the
replies and tool calls that answered it under `## Axio`, each call as
its tool, main argument and outcome; `--full` adds arguments and output
in fences longer than any backtick run inside them. Reasoning, the
header's environment and workspace, instruction files, usage and
compaction summaries stay out. Text is made terminal-safe, then
redacted: saved provider keys, configured endpoint key values and values of environment variables named like `*_KEY`,
`*_TOKEN`, `*_SECRET` or `*_PASSWORD`, private-key blocks and common key
and token shapes become `[redacted]`. `--output` creates a new file,
private to its owner on Unix, and refuses with exit 2 to replace one.

`axio sessions export ID --json` outputs a single object on stdout
for sessions from the current folder. It has `version` (1), `id`,
`damaged` (boolean) and `parts` in active branch order. Each part has
`kind` equal to `question`, `reply` or `interrupted`. Questions and replies
carry `text`. Replies include the same tool summaries as the default
Markdown export. The same redaction applies. The CLI rejects `--full`
and `--output` with this format.

For a bounded response, use `axio sessions export ID --json --page latest`
with an exact ID from the current folder. The result also includes
`page` (1 for the oldest), `pages` and an opaque `snapshot`. Supply
`--page N --snapshot TOKEN` for subsequent reads. A later append can
leave the old view intact. Axio rejects a changed redacted prefix,
a different active branch without the original endpoint, a busy or
damaged session, and an incomplete tail. The token identifies the
visible content and endpoint. It grants no access to another project.

The CLI reads the log and redacts whole parts before splitting them.
It packs pages from the end with up to 200 parts and 128 KiB of UTF-8
text each. Long parts split at a line or character boundary and carry
`continued` and `continues` booleans. Concatenate fragments verbatim.
Desktop renders them as plain text so partial Markdown cannot create
links or copy controls. The reader bounds the JSON response at 2 MiB
including escaping, part metadata and optional recall.

For one sequential read of the same snapshot, use
`--page all --snapshot TOKEN` with the exact ID and `--json`.
This requires a token and excludes prompt recall and search input.
The CLI emits one JSON object per line, oldest page first. Each
frame has the same size bounds as a numbered page. The full stream
can be much larger. Readers must verify consecutive page numbers,
the session ID, snapshot and total page count through the final
newline, followed by a successful exit. Discard incomplete results.

With `--page latest`, `--search-stdin` selects the first page containing
a matching question on the active branch, falling back to the latest
page when none matches. Add `--search-in messages` to use the same
message search as the listing. A match that spans a page boundary
selects the page where it starts. When there is a match, the additional
`match` object gives the zero-based `part` in the page, the UTF-8 byte
range `start` to `end` (exclusive) in that part's redacted text, and
`continues` if the range ends at a page split inside the phrase. Desktop
validates this range before selecting the visible text. This keeps an
earlier tool summary containing the phrase from taking its place.
The phrase follows the listing input rules.
`--with-recall` separately adds `recall`, the last 64 distinct consecutive
nonempty questions that fit within 64 KiB, oldest first. It stops at
the first question that would exceed the budget. This keeps the
composer’s recall order independent of the displayed page. Neither
option changes the stored log.

## Provider credentials

`auth set` accepts hidden terminal input or an explicit pipe. The
provider picker shares its key editor, validation and store. Hidden
entry consumes input before search and the composer. After timeout or
failure it discards input until dismissal. Saving a key refreshes the
provider group locally without selecting a model or sending a prompt.
`providers` and `models` share catalogue rows and key availability
with the picker. None of these lists tests a key online. The CLI
looks up the provider variable first and uses the corresponding saved
key only when the variable is absent. An invalid value stops selection.
Development and custom endpoints never receive saved credentials.

The data directory scopes native entries in macOS Keychain and Windows
Credential Manager. Linux uses `credentials/keys.json` in that directory,
a plaintext file (0600 in a 0700 directory) replaced under a lock.
System store errors propagate. Session listings and exports stop when
they cannot load the values needed for redaction. A rebuilt executable
may prompt for Keychain access. On macOS, the model picker and
`auth list` check API key presence using item attributes. The provider
requests the value when selected. Removing a key only deletes it locally.

Desktop keeps no store of its own. It takes a key from the clipboard when
the user asks, checks its shape and writes it to the pipe of the bundled
`axio auth set PROVIDER --stdin`. The dialog reads `auth list`, so opening
it requests no value. The key appears in no argument, variable, message
or log.

### ChatGPT plan access

`auth login chatgpt` starts only from a terminal or from a click in
Desktop, which runs it with `--app`. That form reads one line from a pipe,
`open`, before anything else, so a script that does not mean it opens
nothing. It then watches the pipe. When Desktop cancels, closes or crashes,
the pipe ends and the attempt with it. Desktop shows the command's last
line and never sees a code or token. The command persists an opaque
host UUID, binds a temporary listener on 127.0.0.1 and opens the system
browser for Axio's OAuth registration. The attempt has fresh state,
nonce and an S256 PKCE challenge. The callback must match the listener,
path, state and any previously issued client ID. The return page uses
a local script to remove the query from the current history entry and
says that Axio shows the result. The authorization code
is exchanged with OpenAI using that issued ID and the same redirect URI.
Axio verifies the RS256 ID token against the issuer's public keys and
checks issuer, audience, time, nonce and subject. Plan permission comes
from the granted scopes. Axio requests the account's visible model list
before activating a registration. Listings and the picker use this
local snapshot. An interrupted login leaves the current account alone.

The [account store](../crates/axio-runtime/src/provider/chatgpt/storage.rs)
holds the host, numbered registrations and active account in
`credentials/chatgpt.bin`. AES-256-GCM protects each replacement with a
fresh random nonce. Linux and Windows keep the separate random key in
the same store as API keys. On macOS, the first ChatGPT sign-in in a
data folder defaults to a private key file. The first sign-in notice
explains who can read it. Choosing Keychain before signing in saves an
empty account record with that choice. Existing records determine their
own storage, even after sign-out or when adding a new account.

On macOS, `auth storage chatgpt` reads only the snapshot header and
reports the default if no record exists. Changing the setting requires
terminal confirmation and holds the refresh lock. File mode creates
`credentials/chatgpt.key` (0600 in a 0700 directory). The format marker
is authenticated with the snapshot. Axio rejects linked, missing or
exposed key files. A failed unlock never changes storage. Switching to
Keychain replaces the encrypted snapshot before removing the file key.
Programs running as the user and backups with both files can recover
the accounts in file mode.

When using Keychain, the picker and providers share the unlocked key in
memory for the current process and data directory. Failed unlocks can
be retried. Every request still reads the encrypted account record under
the lock, so another process can rotate tokens or sign out. Changing
Keychain access alone does not clear a running process's copy. Exit
Axio to release it.

An exclusive file lock covers refresh and atomic replacement. Account
changes invalidate pending browser attempts. The registration and host
survive logout, while tokens and the model list are cleared. Logout
attempts revocation only at an endpoint on the OpenAI issuer's origin.

`chatgpt:ID` requires the active account's model list. Running providers
stay bound to that registration. Each request checks expiry and renews
within a minute of expiry. A 401 permits one refresh and resend, reusing
a newer credential if another process already rotated it. A lost grant
requires sign-in. Neither a custom endpoint nor a development override
can receive these credentials. A conflicting custom endpoint named
`chatgpt` must be renamed.

The [Responses encoder](../crates/axio-openai/src/request.rs) groups
tools under `axio` for plan requests, replays that namespace on calls
and omits the API output cap. Plan usage has its own provider name
and no API cost estimate. A plan limit stops the turn and points to
usage settings. API key requests retain their own routing and limits.

For the fixed ChatGPT endpoint only, HTTP 200 through 202 can carry an
event stream. If the media type is missing or generic, Axio checks the
first 64 bytes for an event-stream field. It feeds the original bytes
into the bounded decoder and requires a completed response. It never
resends a prompt to negotiate the response format. A JSON object
can explain an error but cannot supply an answer or run a tool. An
unexpected reply reports the status and a local description of its
format. Raw headers and body text stay out of the diagnostic.

After `response.created`, the plan decoder allows extra notifications
while it waits for [completed inference](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference).
Notifications consume a sequence number. A repeated `response.in_progress`
must match the response and carry no output. An annotation must name an
existing message and text part. Other metadata can refer to the response
or a matching message. It never supplies text, usage or tool arguments.
Unknown events carrying snapshots, deltas, errors or actions fail the turn.

The plan decoder ignores an explicit empty text delta only within an
open text part with matching IDs and indexes. Every message must still
contain meaningful text. After all items pass `response.output_item.done`,
`response.completed` may omit the duplicate output list or send it empty
or null. Any nonempty list must match all streamed items. The final
response ID, status and usage checks still apply. A `[DONE]` marker alone
cannot finish a turn or release tool calls. A validation failure reports
a local label for the failed check without quoting event data.

### OpenCode Go

`opencode-go:ID` selects Chat Completions at
`https://opencode.ai/inference/go/openai/v1/chat/completions`.
Only that provider adds `x-opencode-session`, a stable, truncated hash
of the session id. Its key variable is `OPENCODE_GO_API_KEY`.
Its requests ask for at most 32,768 output tokens in `max_tokens`, the
field OpenAI-compatible clients send to this endpoint, as the other
built-in providers' requests do. Go records no reasoning levels, so no
level is sent and the limit is never raised; every model Go lists
accepts at least 65,536. The CLI uses the bundled model list and
accepts explicit ids.

## Process door and shell tool

Every child process starts through the
[process door](../crates/axio-io/src/process/mod.rs). Its caller
names the program, arguments, working directory and the complete
environment; nothing is inherited from Axio. Standard input is empty,
except for a [background command](#background-commands)'s.
The I/O thread starts and owns the child, reads standard output and
error as they arrive into one capture, and enforces a timeout of
120 seconds unless the caller sets another. The capture keeps the
first and last half of a byte cap and a line cap, so memory stays
bounded however much a child writes, and never splits a character.
`Runtime::watch_process` also shows its caller the latest output while
the child runs: at most 4 KiB of what the capture kept, and how many
bytes the child has written, on the caller's own thread and at most
once an interval, only when the child has written more. The caller
waits on the handoff with a deadline instead of without one, so how
often it is told depends on the interval and never on how fast the
child writes, and a slow caller delays only its next report. What it
sees changes nothing about the outcome.

`Runtime::start_dialogue` starts a [child to talk
with](../crates/axio-io/src/process/dialogue.rs). Its standard output
reaches the caller whole and apart from its standard error, of which the
last 64 KiB are kept. Up to 256 KiB of output wait for the caller, and then
the pipe is left alone, so a child that never stops writing waits too.
Up to 16 MiB of input wait for the child, and writing it never holds up
reading. Such a child has no timeout. It ends as every other does.

- [Unix](../crates/axio-io/src/process/unix.rs): the child calls
  `setsid` before it executes, so it and everything it starts share a
  new process group and have no controlling terminal. A command that
  prompts on the terminal fails instead of stopping, and cannot write
  over Axio's display. It also starts with the default action for SIGINT,
  which it would otherwise inherit as ignored when a script runs Axio in
  the background.
- [Windows](../crates/axio-io/src/process/windows.rs): the child
  starts suspended and without a window, joins a job object that kills
  every process in it when its handle closes, and only then runs. Its
  descendants are born in the job and cannot leave it. The tree has a
  hidden console of its own, so Ctrl+C in Axio's console does not reach
  it. Tokio reads Windows child pipes on its blocking pool; those reads
  end once the job is terminated. A process leaves the job's count of
  active processes and closes its handles before it has ended, so the
  job also reports each process that joins to a completion port, and
  the I/O thread holds each one's process object until it has ended.

However a child ends (it exits, runs past its timeout, its caller
cancels or the runtime shuts down), the I/O thread ends what remains of
its group or job before reporting. On Unix it sends SIGTERM and SIGCONT
to the group and waits up to 3 seconds for the child to exit, its
output to close and the group to empty, then sends SIGKILL. Windows has
no request to stop that a tree without a shared console can receive, so
the job is terminated at once. Processes a command leaves in the
background end the same way when it exits, so nothing it started
outlives its result. A cancelled caller returns at once with the output
so far while the I/O thread finishes the cleanup. Shutdown cuts the
grace to 250 ms and waits for every cleanup. A missed deadline is
reported in the outcome, and a child that does not exit after SIGKILL
stays owned, so shutdown hands back the I/O thread in `Lingering`
rather than detaching it. On Unix a descendant that starts a session or
group of its own leaves the group and is not ended, except by the
[turn of another agent](#turns-of-other-agents), which looks for them;
containment will close that gap.

If Axio itself dies first, because it is killed, crashes or exits
without shutting its runtime down, no command it started keeps running.
On Windows the job objects already give this guarantee: when Axio
exits, however it exits, the system closes its handle to each job, and
a job kills its processes when its last handle closes. On Unix a
[watcher](../crates/axio-io/src/process/unix/watcher.rs) does that
work. The I/O thread forks it when it starts a command and none is
running, through a short-lived child that exits at once, so the system
reaps the watcher and Axio never leaves a zombie. Before it runs its
program, each child sends its group id to the watcher over a socket, so
the watcher knows the group even if Axio dies before the spawn
returns. The I/O thread tells the watcher to forget a group as soon as
it finds the group empty or has killed it, so the watcher never signals
an id that may have been reused. When Axio dies the system closes its
end of the socket, and the watcher ends every group it still holds as
the I/O thread would: SIGTERM and SIGCONT, up to 3 seconds for the
group to empty, then SIGKILL. Then it exits. Commands that run at the
same time share one watcher. When the last of them is forgotten, the
I/O thread closes its end and the watcher, holding nothing, exits. It
exists only while commands run, and a run that starts none never forks
one.

The watcher is forked without exec, so it works in every program that
hosts the runtime, the test binaries included, with no hidden command
or second executable. A child of a multithreaded process may make only
async-signal-safe calls until it execs, so the watcher makes only such
calls and allocates nothing. While every signal is still blocked it
restores the default action for each signal Axio handles, then ignores
SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP, SIGTTIN, SIGTTOU and SIGPIPE
and starts a session of its own, so neither Axio's terminal nor a
signal sent to Axio's process group reaches it. It closes every
descriptor it inherited except its socket, which is close-on-exec, so
commands never hold it, and the lock on the folder of a turn from
Desktop. On Linux it is named `axio-watcher`; on macOS it
shows Axio's command line. Three other designs were considered. A
watcher for each command would fork again for every command that runs
beside another, and costs the same when commands run one at a time.
Starting `axio` again in a hidden mode would need every host to
dispatch that mode first, and the executable to stay at its path for
the whole run. The Linux parent-death signal reaches only the direct
child, not its group, and macOS has no equivalent. A forked watcher
shares Axio's memory copy-on-write and keeps its own copy of any page
Axio changes afterwards; exiting with the last command bounds that copy
to the time commands run.

A group that stops on SIGTERM ends a few milliseconds after Axio
dies: 2 to 5 ms after the test host is killed, on macOS and Linux, and
within 13 ms for `axio ask`, whose test checks every 10 ms. One that
ignores SIGTERM ends 3 seconds later, when the watcher sends SIGKILL.
With commands run one at a time each starts a watcher, which raises the
shell tool's median overhead from about 0.13 ms to 0.27 ms on Linux and
from 0.9 ms to 2.3 ms on macOS, where forking costs more. Launch costs
nothing. A watcher that is itself killed leaves the commands registered
with it unprotected until they end; the next command starts a new one.
One watcher holds at most 256 groups, and more running at once start
another.

The [shell tool](../crates/axio-runtime/src/shell/mod.rs) declares a
mutating `shell` tool that takes a command line and an optional timeout
from 1 to 600 seconds, and answers a call in a `Turn::run_steps` batch.
It runs `/bin/bash -c` where bash is installed and `/bin/sh -c`
elsewhere, and `cmd.exe /d /s /c "…"` from `ComSpec` on Windows. Neither
reads startup files. Turn cancellation, through the batch's stop token,
and the host's `Cancel` both stop the command. The result gives the
exit code, signal, timeout or cancellation, the elapsed time and the
output, with the number of lines and bytes cut from the middle and,
when the host gives the tool the session's [saved output](#saved-output),
the handle that reads all of it, or otherwise how to narrow the
command. Any exit code but 0 makes a failed result.
`Shell::run_watched` runs a call the same way and shows its host the
command's latest lines while it runs, at most five and at most every
200 ms, as a terminal would show them: a carriage return starts its
line again, invalid UTF-8 is replaced, and a line or character cut off
at the start of what was kept is left out. They are for people; the
result the model receives is the same as without them.
Commands get Axio's environment without its provider credentials
(`OPENAI_API_KEY`, `ANTHROPIC_API_KEY` and `OPENCODE_GO_API_KEY`) unless the host allows one
by name, and with `AXIO=1`. The CLI also withholds `AXIO_DEV_KEY` and
the key variable of every endpoint in the user's settings. Both hosts
offer the tool.

The [door tests](../crates/axio-runtime/tests/children/door.rs) build
process trees from the test binary itself, whose helper records its
process id, and check on each platform that every process is gone after
a timeout, a cancellation, a normal exit that leaves a background
process and shutdown. The [watcher tests](../crates/axio-runtime/tests/children/watcher.rs)
run a host, a copy of the test binary that starts one command through
the door, and check on Unix that the command's group ends after the
host is killed, after the grace when the group ignores SIGTERM, after
the host's whole group is killed once the watcher has been sent the
signals a terminal sends, and after the host exits without shutting
down. They also check that a command holds no socket and that the
watcher, found by the host's command line, exits once the command ends.
The [shell tests](../crates/axio-runtime/tests/children/shell.rs)
drive the tool through `Turn::run_steps` with Core's scripted provider.
A helper of the test binary writes a line every 100 ms: watched through
the door, its output arrives while it runs, each report at least an
interval after the one before and within 4 KiB, and through the shell
tool at most five lines show while the result keeps the whole output.
Tests that start children run in their own binary: on Unix a child
holds copies of the parent's open files until it runs its program, and
a copy of a locked session log would make the session tests see the
log as locked.

## Saved output

A cut command result keeps its start and end in memory, and the
[saved output](../crates/axio-runtime/src/outputs/mod.rs) of its
session keeps all of it, so the model can read the middle without
running the command again.

- **Capture.** A caller of the process door can hand it a `Keep`, a
  keeper of the whole output. The capture holds the output's start
  until the output passes the byte cap, then gives the keeper that start
  and every later read as it arrives, on the I/O thread. Output that
  fits the caps is never kept, and output that only the line cap cuts
  goes to the keeper once the child ends. The caller finishes the copy
  on its own thread and the outcome says where it went. A cancelled
  caller finishes it with what was read so far, and later output is not
  kept. Memory stays within the caps, the held start and a 64 KiB
  write buffer, however much the child writes.
- **Storage.** `Store::outputs` names the folder `<id>.outputs` beside
  the session's log, which is created as the log's folder is, 0700 on
  Unix with 0600 files, and refused when it is a link or others can
  change it. Only the holder of the session's lock saves there, so
  every run and every branch of a session share one sequence of
  handles: `out-1`, `out-2` and so on. A copy is written to
  `out-N.partial`, synced, closed and renamed to `out-N` before the
  result names it, so a handle never names part of a copy; the first
  save of a run removes partial files a killed run left. A saved file
  is never changed afterwards. One output saves at most 128 MiB and a
  session 1 GiB, counting earlier runs; past either the result says
  how much was kept or why nothing was. A copy that cannot be written
  leaves nothing behind, and the result says why and how to narrow the
  command instead. A session's saved output stays as long as its log.
- **Reading.** The read-only `read_output` tool takes a handle, which
  must be `out-` and a number, so it can name nothing outside the
  folder, and a link in the folder is refused. Without a pattern it
  returns numbered lines from `offset`, at most 2,000 and 64 KiB, with
  a line over 2,000 bytes shortened, and says where to continue. With a
  pattern, matched as `search_files` matches by the same
  [matcher](#content-search), it lists matching lines from `offset` as
  `N:line`, 100 by default and at most 500, and says where to continue.
  A search reads the file a line at a time and looks at the first
  64 KiB of each line, so memory stays bounded, and stopping the turn
  stops it. A handle the session never saved is `missing`.
- **Approval.** A call is judged as `Action::SavedOutput`: rules
  without a pattern decide it, and by default it runs, since the
  command that saved the output was allowed and the model saw its start
  and end. A `read_output` rule can ask for or deny it. Command-line flags
  reject patterns on this rule. In settings, a pattern produces a
  warning. An ask or deny rule then covers all saved output, and an
  allow rule with a pattern is ignored. The tool's search pattern
  selects lines and has no bearing on approval.

The [saved output tests](../crates/axio-runtime/src/outputs/tests.rs)
save through a keeper and read back by range and search, check the
bytes saved, handles after a reopen, partial files, both budgets, a
folder that cannot be written, refused handles, privacy and links. The
[capture tests](../crates/axio-io/src/process/tests.rs) check what
reaches a keeper and the memory bound, the
[session tests](../crates/axio-runtime/src/session/tests.rs) read saved
output after a resume and on a branch, and the
[shell tests](../crates/axio-runtime/tests/children/shell.rs) save a real
command's output, a capped copy, a failed save and a cancelled
command's output. The command tests run it through
[`axio ask`](../apps/cli/tests/cli/outputs.rs), across `--continue` and under a
deny rule, and through the
[interactive session](../apps/cli/tests/cli/interactive/outputs.rs).

## Background commands

A `shell` call with `background` set starts its command and returns a
handle such as `bg-1` at once, for servers, watchers and commands that
wait for input. The mutating
[`process` tool](../crates/axio-runtime/src/background/mod.rs) works
with it by handle.

The terminal's `/jobs` picker holds a weak reference to the session's
process table. It reads the bounded capture's last 8 KiB without
advancing a poll, claiming a saved result or acknowledging an exit.
Stop confirmation follows the exact handle and clears if it disappears.
The UI signals the process door without waiting for shutdown. Polling
and final cleanup stay with the runtime.

- **Start.** `Runtime::start_process` sends the spec through the same
  [process door](#process-door-and-shell-tool) as any command, so the
  child gets its process group or job and registers with the watcher
  before it runs, and returns a `Background` handle once the child
  runs, or why it could not start. The child has no timeout. Its
  standard input is a pipe. The rules judge the command line exactly as
  for a command run to the end, including approval for the session, and
  `timeout` with `background` is refused. At most 16 are open at once.
- **Handles.** A session numbers its handles in one sequence across
  its runs and branches. Its log keeps every start result, so a
  continued session reads the highest handle any of them names, on any
  branch, as `Branch::background` and counts on after it: a handle the
  model saw before never names a new command, and polling it reports
  that no command is open by that name. Only a result's first line
  exactly as `process` writes it counts, so output a command printed is
  never read as a handle.
- **Output.** The capture keeps the whole output's start and end as
  usual, and the whole output goes to the session's
  [saved output](#saved-output) once it is cut. Beside them it keeps
  the output since the last poll within the same caps. `poll` returns
  that, never repeating earlier output, with whether the command runs
  or how it ended, and can first wait up to 60 seconds for new output
  or the end. A poll checks for exit before draining new output. The
  runtime publishes exit after the pipes drain, so the last bytes are
  either in this poll or still available through the open handle.
  A cut poll says how much it left out. Once the command
  has ended, the poll names the saved output's handle.
- **Input.** `write` queues text for the child's input, at most 64 KiB
  a call and 1 MiB waiting, and the I/O thread writes it as the child
  reads; `end_input` closes the input after it. Input stops once the
  child ends or is being stopped.
- **Stop and end.** `stop` ends the command and everything it started
  as the door ends any command, SIGTERM and SIGCONT to the group, the
  grace, then SIGKILL, or the job terminated, and waits for that before
  it reports. Dropping a handle stops its command too. A handle closes
  once a poll or stop reports how its command ended. A command that
  ends between calls is announced once, after the next result of any
  tool, with its handle, command and exit. Stopping the turn or Esc
  ends a poll's wait, never the command. Every background command ends
  when the runtime shuts down, when a session closes or `axio ask`
  exits, and through the watcher or job when Axio dies.
- **Approval.** `poll` and `stop` are judged as `Action::OwnProcess`:
  rules without a pattern decide them, and by default they run, since
  the call that started the command was allowed. `write` is judged as
  any other call and needs approval by default, since input can make a
  command do anything; the interactive approval shows the input. A
  `process` rule allows, asks for or denies them. It takes no pattern,
  since none could match, so a rule such as `process:write` is refused
  rather than restricting nothing.

The [background tests](../crates/axio-runtime/tests/children/background.rs)
check on each platform that polls return only new output, input
reaches the command and `end_input` closes it, an exit is announced
once, a stop, the session's end or a dropped handle leaves no process
of the tree running, a cancelled wait returns within 100 ms and leaves
the command running, and a cut poll leads to the saved output. A
[watcher test](../crates/axio-runtime/tests/children/watcher.rs)
kills a host that started a background command and checks on Unix that
its group ends. The command tests drive a command through
[`axio ask`](../apps/cli/tests/cli/background.rs) by handle, check which calls
need a rule and that a continued session never gives a handle again.
The [interactive tests](../apps/cli/tests/cli/interactive/background.rs) check
that input waits for approval with the input shown and is never sent
when declined, and that Esc ends a poll's wait while the command keeps
running.

## Inline renderer

[axio-term](../crates/axio-term/src/lib.rs) draws a transcript inline,
in the terminal's normal screen, and reads keys into a prompt editor
drawn below it. It depends on `unicode-width` and `unicode-segmentation`
([decision 17](decisions.md#17--terminal-text-tables-and-test-emulator)),
on `libc` for terminal settings and signals on Unix and on `windows-sys`
for console modes on Windows, and on no other Axio package. The
[interactive session](#interactive-session) is its host. A host
translates its events into a `Transcript`: the
user's prompt, assistant text as it streams, activity rows, tool results
and notices. Text is made terminal-safe as it arrives, so the transcript
holds nothing untrusted. A running tool result's output can be replaced
whole, as a command's latest lines are, since it is not committed until
the result ends.

**Scrollback first.** `Inline::draw` writes finished lines once, in
transcript order, with autowrap on, so the terminal keeps them in its
scrollback. Prompts, activity rows, tool output and notices go as
logical lines the terminal reflows. Assistant text goes as rows laid
out at the width of the moment, as the next paragraph describes.
Streaming text commits what each line completes when its line feed
arrives. Other blocks commit when they end, and a block waits until
every block before it is committed. What
remains is the live region: unfinished text, running activity rows, the
last five lines of a running tool's output and any rows the host adds
below with `set_footer`, such as a status line. It never takes more than
half the window, and older rows fold into a count such as
`… 214 more lines`. Committed blocks leave memory, so a frame costs what
the live region costs.

**Markdown.** Assistant text is rendered as Markdown a line at a time
([`markdown.rs`](../crates/axio-term/src/markdown.rs)). Each finished
line becomes items no later line can change: a paragraph, heading,
list item, quote, rule or code line. Only what the next line decides is
held back: a line with a pipe, until the next line shows whether it
heads a table, and a table's rows until it ends, so its columns can be
measured. After 64 rows a table keeps its widths and lets each further
row through, so memory stays bounded. The live region shows what is
held back, and the unfinished line, as if the text ended there. Prose
wraps between words, list and quote marks stay beside every row, and a
link shows its label and then its target, so a label cannot hide where
it goes. Code lines are committed whole, as logical lines, so copying
one from scrollback keeps it intact. A table narrows its widest
columns, keeping each column's longest word whole where it can, and
wraps cells within them; when even one cell per column does not fit,
each row is shown as a line. Plain mode keeps the structure without
styles or wrapping. Setext headings, indented code blocks, reference
links and HTML show as written, and highlighting by language is not
built. Rows the live region no longer shows, and committed rows once
written, go to a pool of at most 64 rows whose buffers later layouts
reuse, so a frame does not allocate a row buffer per row.

**Frames.** The live region is kept as rows of cells, one per column,
with a wide cluster in two. A frame compares each row with what the
terminal shows and writes only the cells that changed, using relative
cursor movement, with autowrap off while it draws. A frame with no
change writes nothing. When the host reports that the terminal supports
it, each frame is enclosed in synchronized output (mode 2026). Between
frames the cursor rests at the start of the live region, or at a point
the host sets in its footer rows, such as the editor's insertion point,
so input methods open their windows there. Each frame first moves back
to the start of the region. `leave` erases the live region before the
host exits, suspends or lets another program write. The renderer writes
text, carriage returns, line feeds, SGR, cursor up, down and to a
column, erase to the end of the line, erase below, and modes 7 and 2026,
and nothing else. It never erases the screen or scrollback, so it cannot
touch a committed row or the shell's earlier output. It assumes the
cursor starts at the beginning of an empty line.

**Resize.** After `resize`, the next frame erases below the cursor and
redraws the live region at the new size. Committed rows are left to the
terminal's own reflow. When the cursor rests at the top of the live
region, the redraw starts on the right row whether or not the terminal
rewrapped the rows below it. When it rests in the footer, the frame
first moves up by the rows the region had. That is exact unless the
terminal rewrapped rows above the cursor that were wider than the new
window; the region then redraws a little lower, leaving the start of
those rows behind, and never reaches a committed row.

**Slow terminals.** The host passes a nonblocking writer. `draw` sends
what the writer accepts and keeps the rest of the frame. Until that is
sent, later draws only continue sending, so changes made in the meantime
coalesce into the next frame instead of queueing. A frame carries at
most 64 KiB of committed lines, and a larger burst continues in the
next frame, so no committed line is dropped.

**Text.** Width is measured per extended grapheme cluster, at most two
cells, so combining marks, variation selectors and ZWJ sequences take
the width of their cluster. Rows of the live region wrap after spaces or
between clusters, never inside one. Activity rows end in `…` when they
do not fit, and the `…` takes the style it cuts. Tabs expand to stops
every eight columns, zero-width clusters are dropped, and a cluster over
64 bytes, a stack of combining marks, shows as U+FFFD. Grapheme cluster
mode (2027) and disputed emoji widths
([open question 7](interaction.md#open-questions)) are not settled.

**Untrusted text.** The sanitizer removes escape sequences as ECMA-48
defines them, whether ESC or a C1 control introduces them, even when a
sequence is split across deltas. It drops every other control except
line feed and tab. A carriage return at the start of a line or before a
line feed is dropped, and any other becomes a line feed. A control
string ends at its terminator, at CAN or SUB, or at a line feed, so an
unterminated one hides at most the rest of its line. Bidirectional
controls show as `<U+202E>` and similar.

**Colour and plain mode.** `Capabilities::from_env` reads `TERM` and
`NO_COLOR`. After keyboard negotiation the interactive host asks for
default foreground, background and the six base colours used by native
styles. The next device attributes reply closes that batch. Painting
continues independently. Mode 2031 changes refresh the batch. The
renderer caches contrast decisions for native colours and named
accents. Paired surfaces keep their own colours. The shell worker reads
a session-local light or dark hint each time it launches a command. A non-empty `NO_COLOR` leaves bold, dim,
italic, underline, reverse and crossed out, and failures carry a `✗`
mark, so colour never
carries meaning alone. `TERM=dumb`, or the host's flag, selects plain
mode: each committed line and each running row prints once, ending in a
line feed, with no escape sequence. Later changes to a running row's
sentence, such as elapsed time, are not printed. Plain mode relies on
the terminal driver to turn a line feed into a new line.

**Terminal modes.** `Terminal::enter` saves the terminal's settings and
switches standard input to raw mode without flushing it, so keys typed
during startup stay queued; output processing stays on. It turns on
focus reporting (mode 1004) and bracketed paste, then asks for the
kitty keyboard flags, followed by a
primary device attributes request that every terminal answers. Only a
flags reply before the attributes reply enables the protocol, with the
flag that disambiguates escape codes. The enter sequence first resets
synchronized output, autowrap, styles and, once the protocol is
confirmed, keyboard flags that a killed run left behind, since SIGKILL
allows no cleanup. One restore sequence, prepared before raw mode and
starting with CAN to end any sequence a signal cut short, is written in
a single write when the `Terminal` drops, on panic and on SIGTERM,
SIGHUP, SIGINT and SIGQUIT, and the saved settings and descriptor flags
go back. After a signal, its default action then runs. A signal that
arrives while a restore is under way, on any thread, restores again in
its handler rather than rely on the interrupted restore to finish, so
the process never ends with the terminal raw; writing the sequence
twice is harmless. If the terminal reads none of Axio's output, that
write waits as any write to it would. Handlers are
installed only for signals left at their default, and use only
async-signal-safe calls on state prepared in advance. Ctrl+Z restores
the terminal and stops the process; after `fg`, raw mode and the modes
return, and the host, told by `resumed`, redraws from the cursor. On
Windows the console gets virtual terminal input and output and UTF-8
code pages, restored on exit and by a console control handler; there is
no suspend.

**Keys.** `Decoder` turns bytes into key, paste, resize and reply
events. It is a byte state machine, so a sequence split across reads
decodes as if it arrived whole. It reads the legacy encodings, the kitty
keyboard protocol, xterm's modifyOtherKeys and bracketed paste. Bare
`CSI I` and `CSI O` update focus for notifications without reaching the
editor. Key releases, lone modifier keys, unsupported mouse reports,
OSC, DCS, APC, PM
and SOS strings, unknown sequences, sequences over 32 bytes and invalid
UTF-8 are dropped, so stray input never becomes a key press. `CSI R` is
not read as F3, since it is also a cursor position report. A control
byte inside a sequence ends it and counts as itself. Without the kitty
protocol, a lone ESC becomes Esc when the host's 50 ms timer
(`ESCAPE_TIMEOUT`) calls `timeout`. Pasted text is literal: carriage
returns become line feeds and the sanitizer removes escape sequences and
other controls. A paste whose end marker never arrives cannot hold
input: it keeps at most 1 MiB, and Ctrl+C next to a 500 ms pause
(`PASTE_TIMEOUT`, which `wait_for` reports) ends it, so the text so far
is the paste and Ctrl+C counts as a key. A Ctrl+C inside a paste that
keeps arriving stays pasted text.

**Prompt editor.** `Editor` holds the draft as text, moving and deleting
by grapheme cluster, word or line, with a kill ring that merges
consecutive kills, yank and yank-pop, and undo that groups typing into
words and keeps at most 1 MiB of history. A paste over 1,000 characters
or 20 lines becomes a placeholder such as `[Pasted text 1 · 312 lines]`
that moves and deletes as one unit and expands when the draft is taken.
`view` lays the draft out for the footer: words wrap at the window width
with the renderer's cluster widths, the view scrolls to keep the
cursor's row within the rows the host allows, and it returns the cursor
for `set_cursor`. Text is sanitized on the way in, as in the transcript.

**Control.** `Control` owns the editor and turns each event into
commands for the host, given whether it is idle, the model is responding
or a tool is running, and whether a picker or prompt is open: Enter
submits, steers or does nothing, Alt+Enter queues, Esc and Ctrl+C back
out or stop as the [control table](interaction.md#control) sets out, and
Ctrl+D and a second Ctrl+C within 2 s exit. It is pure, taking the time
with each event, and the host decides what a stop does. Keys typed while
busy stay in the draft in order. A paste always goes to the draft, and
so does every key in the 300 ms after a prompt opens, when Enter does
nothing; `guarded` reports keys typed just before or after, so the
prompt can say where they went.

**Not built here.** History, pickers, requesting modifyOtherKeys and
detecting tmux, terminal queries for synchronized output and colours,
mode 2027, title and progress reports, and a pseudo-console test on
Windows. Code highlighting, word-level diff highlights, folding
finished output and paced reveal are later work.

**Verification.** Unit tests cover the [sanitizer](../crates/axio-term/src/sanitize.rs),
[width and layout](../crates/axio-term/src/text.rs), the
[Markdown renderer](../crates/axio-term/src/markdown/tests.rs), the
[renderer](../crates/axio-term/src/inline/tests.rs), the
[decoder](../crates/axio-term/src/input/tests.rs), the
[editor](../crates/axio-term/src/editor/tests.rs), the
[control state machine](../crates/axio-term/src/control/tests.rs) and the
[terminal sequences](../crates/axio-term/src/terminal/tests.rs). The
[replay test](../crates/axio-term/tests/replay.rs) plays recorded
streams from [fixtures](../crates/axio-term/tests/fixtures/README.md)
through the renderer and the `vt100` emulator, a development-only
dependency, and compares the screens and scrollback with golden files.
Each fixture runs with and without synchronized output, and, unless it
resizes or uses plain mode, through a writer that accepts 7 bytes per
frame. Each run checks that the renderer wrote only its own sequences,
that the emulator saw no title, clipboard or bell, and that output from
before launch is unchanged. Golden files change only by an explicit
step that refuses to run in CI. The emulator truncates rows when the
window narrows and measures each code point on its own, so real reflow
and ZWJ widths in the live region still need pseudo-terminal scripts on
hosted runners. The [key tapes](../crates/axio-term/tests/keys.rs)
replay synthetic terminal input whole, split at every byte and one byte
at a time. The [pseudo-terminal tests](../crates/axio-term/tests/pty.rs)
run on Unix: each runs the [example host](../crates/axio-term/examples/prompt.rs)
in a child process on a new pseudo-terminal, answers its queries as a
terminal with or without the kitty protocol, types and pastes, then ends
it with Ctrl+D, Ctrl+C twice, SIGTERM, SIGHUP, SIGINT, a panic, Ctrl+Z
and `fg`, or SIGKILL and a relaunch, and checks that every mode and
setting is back. Tests never put the developer's terminal into raw mode:
the child reads and writes only the pseudo-terminal, in its own process
group. Windows console modes are not yet covered by a test. The
[allocation workloads](../crates/axio-term/tests/allocations.rs)
`inline-render-60` and `inline-render-1000` join CI's counters.

## Instructions and compaction

**Instructions.** [The loader](../crates/axio-runtime/src/instructions/mod.rs)
reads `AGENTS.md`, an open format, from two places. The personal file
is `AGENTS.md` in `AXIO_DIR` when that is set, otherwise in
`$XDG_CONFIG_HOME/axio` or `~/.config/axio` on Linux and macOS and
`%APPDATA%\axio` on Windows. Project files come from each folder from
the repository root down to the working directory. A folder with a
`.git`, `.hg` or `.jj` entry is a root. Outside a repository the walk
starts at the home folder when the working directory is inside it, and
otherwise reads only the working directory.

- **Links.** A project file may be a symbolic link only to a file inside
  its own folder, and the personal file only to one inside the home
  folder. Other links are left out and reported.
- **Limits.** Each file is cut at 32 KiB, at a character boundary.
  Files are then admitted until 64 KiB in total: the personal file
  first, then project files from the working directory outward, so the
  files farthest from the work are left out first. A file that is not
  UTF-8 or cannot be read is left out too. The two limits are the
  settings `instructions.max_file_bytes` and
  `instructions.max_total_bytes` ([below](#settings-and-trust)).
- **Prompt.** [The CLI](../apps/cli/src/context.rs) sends a built-in prompt of
  under 1 KiB, in sections for the workspace, tools, safety and
  verification, then an `Instructions` section with each file under its
  name: the personal file, then project files from the root down, so
  closer files come later and win. A cut file ends with a line saying
  so. The `Environment` section, described next, comes last. The same
  text goes with every request of the session.

**Environment.** When a new session is created,
[the runtime](../crates/axio-runtime/src/environment/mod.rs) gathers
where it works and [the CLI](../apps/cli/src/context.rs) writes the section: the
working directory, operating system and architecture, the shell's name,
the local date, the model and its provider, what runs without approval
in that host, and a Git summary. `axio ask` says that calls needing
approval are refused, and the interactive session that the user is
asked. No environment variable's value is in it, and no folder is
listed.

The first prompt on a branch records the qualified model. When it
changes, the next prompt records the new choice and an update note
before any attached files. The original environment stays unchanged.
A continued branch without model metadata gets a note on its first
model-backed prompt. Replaying the suffix keeps notes out of the draft
and avoids adding them again when the same model continues. Summary
requests keep their own instructions.

- **Git without running it.** The repository is the nearest folder, from
  the working directory up, with a `.git` entry. The branch, or the
  first 12 hexadecimal digits of a detached commit, comes from reading
  at most 4 KiB of `HEAD` in the Git directory. A `.git` file's
  `gitdir:` line, as linked worktrees and submodules use, names that
  directory. A `HEAD` that is not a regular file, a branch name Git
  would not accept, or anything else unexpected shows as not read.
- **Working tree.** Git can run programs that a repository's
  configuration names, such as an fsmonitor hook or a clean filter, so
  Axio runs it only in a project whose settings the user
  [trusted](#settings-and-trust). Elsewhere the section says the working
  tree was not read because the project is not trusted. Axio takes Git
  from an absolute `PATH` entry outside the repository and runs it in
  the repository root through the [process door](#process-door-and-shell-tool),
  with only `PATH`, the home and system folder variables and
  `GIT_NO_LAZY_FETCH=1`, so no other `GIT_` variable can point it
  elsewhere. Two runs share one 500 ms deadline. `git config --null
  --name-only --get-regexp ^filter\.` lists the configured filter
  drivers. Then `git status --porcelain -z --no-renames
  --untracked-files=normal --ignore-submodules=all` runs with
  `--no-optional-locks`, `core.fsmonitor` and `protocol.allow=never`
  overridden, and each driver's `clean`, `smudge` and `process` emptied
  and `required` off. `--no-optional-locks` leaves the index unwritten,
  so no hook runs either. A driver name Git would split differently,
  the deadline, or any other failure leaves the working tree unread, and
  the section says why. On timeout the process group is killed.
- **Bounds.** Each value is cut at 256 bytes, and the shell's name at
  64, ending with `…`, and control characters are escaped. The Git
  lines stay within 1 KiB: counts of staged, modified, untracked and
  conflicted entries, then entries in Git's short form, up to ten while
  they fit, then how many more. When Git's output passes 4 MiB, the
  counts say `at least`. The whole section stays within 2.5 KiB.
- **Recorded once.** The section is written when the session is created
  and kept in its header's `environment`. Every request of the session,
  including those after it is resumed, sends those bytes. A later
  change of branch, date or model is not reflected. Automatic
  compaction and `/compact` replace only the conversation, and the
  summary request has its own instructions, so the section is neither
  lost nor copied into a summary. Update notes for
  such changes are later work
  ([CTX-014](capabilities/context.md#ctx-014--context-changes-appended-as-notes)).
  The section ends the instructions rather than starting the
  conversation. Every wire format then sends it where the instructions
  go, and compaction never replaces it. The built-in prompt and
  instruction files before it keep their bytes from one session to the
  next.

**Compaction.** [Core's planner](../crates/axio-core/src/context.rs)
works on the conversation as a `History` of prompts, items and
summaries, each marked with its record's sequence number.

- **Cut.** Compaction keeps the newest entries within a budget verbatim:
  20,000 estimated tokens, at four bytes a token, or for automatic
  compaction a quarter of the threshold when that is more, and never
  more than a quarter of the conversation. A step's calls all come
  before its results, so a step of several large reads is kept whole or
  not at all; on a large window the larger budget keeps it, so the
  model goes on with what it just read. It prefers to keep whole turns. When
  the latest turn alone is over the budget, it cuts inside that turn,
  so its older part is summarised. No cut separates a tool call from its
  result. Before the cut, every prompt and each turn's final answer stay
  word for word; other items, and earlier summaries, are replaced. When
  the entries kept already reach back past everything that could be
  replaced, there is nothing older to compact, and nothing happens.
- **Summary.** [The request](../crates/axio-core/src/summary.rs) sends
  the replaced entries as a bounded transcript, with the user's note,
  under its own instructions and with no tools. Prompts, messages and
  earlier summaries are shortened to 8,000 bytes each and tool calls
  and results to 2,000, keeping their start and end. A model's findings
  and plan are mostly in its reasoning, which the Chat Completions
  format never sends back, so the summary may be the only place they
  survive: the newest reasoning is sent whole, up to 64 KiB, and only
  older reasoning past that is shortened. That includes the reasoning
  among the entries kept after the cut, sent after the transcript. The
  instructions ask for each file read with the code facts that matter,
  such as functions and lines to change, then the planned edits by file
  and the next step, and the summary's first line tells the model to
  carry on from its next steps. Axio keeps the reply as
  a summary with the sections `Goal`, `Constraints`, `Progress`, `Next
  steps` and `Ledger`, filling a missing section with `None recorded.`
  The ledger lists rules, facts and decisions one per line. Axio
  carries every entry of the previous summary's ledger forward itself,
  then adds the new ones, so none is lost when the model leaves one
  out. A summary that would not make the conversation smaller than it
  was is refused: nothing is recorded and the conversation stays as it
  was.
- **Record.** A `compaction` record holds the `boundary`, the sequence
  number of the first record kept as it was, or the checkpoint's own
  when none was; `before` and `after`, the estimated tokens of the
  conversation; and the `summary`. Every earlier record stays in the
  log. `Log::branch` replays prompts and items and applies each
  checkpoint on the branch where it was recorded, so a reader, and a
  resumed session, rebuilds the conversation the model saw.

**Automatic compaction.** Before each request of a turn, both hosts
compare the request's context use with the model's threshold, and
[compact first](../apps/cli/src/compaction.rs) when it is over.

- **Measure.** Core's `Measure` counts the tokens a request carries:
  the input and output the provider reported for the latest reply,
  which cover the request it answered and the items it wrote, plus an
  estimate for the tool results appended since. A reply that reports
  no usage leaves its own items to the estimate too. A turn's first
  request has no count of its own. `axio ask` estimates it whole: the
  instructions, the tool declarations, the conversation and the prompt.
  The interactive session does the same for its first turn and after a
  compaction or a branch, and otherwise starts from the count the
  previous turn ended with, plus the estimated prompt.
- **Estimate.** One token for every three bytes, rounded up. A token
  covers at least one byte, so the estimate is at most three times too
  low, for text as dense as one byte a token. Prose and code in Latin
  scripts take three to four bytes a token, so for them it is about
  right or at most a third too high. Reported output includes
  reasoning, and the estimate counts the bytes of reasoning items, so
  context use covers the reasoning OpenCode Go is sent back. Other
  providers' later requests leave it out, so for them a count carried
  forward errs high, toward compacting early.
- **Threshold.** The registry's, [above](#model-registry-and-usage),
  or the one an endpoint's model's `context_windows` entry gives, or
  the user's `compaction.thresholds` for the model
  ([below](#settings-and-trust)), which may lower or raise either and
  always wins. A model without a registry entry or a window, such as
  an endpoint's model by default, compacts before a request only when
  the user sets a threshold for it. Only the user's file sets
  thresholds, because a low one compacts before every request, which
  costs a summary request each time and loses detail.
- **Compacting.** The conversation compacts as `/compact` does, with
  the turn's prompt and its items so far and no note, and the summary
  request stops when the turn does. A request is made only once every
  call before it has its result, and the planner never cuts between a
  call and its result, so the two stay together. When the cut falls
  inside the turn, the next request sends the conversation before the
  turn's prompt, the prompt and any answers kept, the summary, then
  the items kept. Core's `Request::compacted` shapes it, and providers
  send it as they send a summary between turns. The summary request
  reasons at the turn's [level](#reasoning-levels) up to high, with the
  usual output limit. Once the turn ends, the
  next one continues the compacted conversation, as the log replays it.
  Reasoning from before the compaction is not sent back for the rest of
  the turn. OpenCode Go is still sent the reasoning of the items kept.
- **Limits.** It compacts at most once before each request, and only
  when something older than the newest work could go; otherwise the
  request goes out as it is and the next one checks again. When the
  summary would not be smaller, the summary request fails, or the
  compaction leaves the context still over the threshold, the turn says
  so and does not compact on its own again, so it never repeats a
  compaction that cannot help. A failed summary request leaves the
  conversation as it was, and the request goes ahead without
  compacting: it may still fit, and the turn keeps its work. A summary
  request that is limited, overloaded or dropped is first sent again,
  as any request is, and fails only once its attempts run out. Ctrl+C
  during the summary request, or during a wait to send it again, stops
  the turn as it would stop a reply;
  the log has the request's usage and no checkpoint, and the next turn
  compacts first if it is still over. A compaction the session cannot
  record stops the turn, as any record does.
- **Overflow.** A request the provider refuses as too long for the
  model before any of its reply, by status or by the stream
  ([Responses provider](#responses-provider)), compacts the
  conversation as above, whatever the threshold and even for a model
  without one, and is sent once more. Nothing of the refused attempt
  reached Core: it has no items, no usage and no record, so it is
  neither sent again nor shown, and no tool runs again. A turn recovers
  once. A second refusal, in the same request or a later one, ends the
  turn with the provider's context-length failure, `The conversation is
  too long for the model (status 400).` So does a refusal with nothing
  older than the newest work to compact, which sends no summary request,
  and a compaction that does not happen; then the turn names the
  refusal, not the summary request's own failure. A refusal after any
  of the reply reached Core is a failure like any other and is never
  sent again. Before sending once more the host is told, as for a wait
  to send a request again, with the reason `context_length`, the
  refusal's status, or 200 when the stream reported it, attempt 2 of 2
  and no wait: a `step.retrying` event, a stderr line such as `The
  request was too long for openai (status 400) · retrying now (attempt
  2 of 2)`, or the interactive footer. The summary request counts as
  any compaction's does, and a [live check](#live-checks) counts the
  refused attempt at its worst case only when the stream reported it
  with status 200, since a refusal with an error status was not
  billed.
- **Context use.** At the end of each turn, and in `axio ask`'s events
  after each reply, the host reports how much of the model's window the
  context fills: the measure above, the latest reply's reported input
  and output rather than the turn's sum, with the window from
  `Provider::window`. It is estimated, and says so, before any reply,
  after a reply that reported no usage, and once tool results follow
  the latest count. The usage line ends with it, such as `830 tokens in
  (420 cached) · 49 out · ~$0.0016 · context 529 of 2,000 tokens
  (26%)`, `context ~1,204 of 2,000 tokens (60%, estimated)`, or
  `context 529 tokens (window unknown)` for a model whose window is
  unknown, which shows no share. The interactive line keeps the count
  and estimate marker, leaving the detailed labels to `/usage`.
  The line shows only after a reply
  reported usage, so a turn that fails first still says why in one
  line; the JSON result always carries the value, estimated if need be.
  The script has no model and reports none. The worker passes context and session cost to
  [the status row](../apps/cli/src/interactive/status.rs) after a turn. It shows
  the percentage or a token count for an unknown window. Switching
  models, changing branches or compacting clears stale context.
- **Reporting.** The interactive session shows a row,
  `Compacting automatically: ~7,972 tokens, over the threshold of
  6,300`, that ends as `Compacted 3 items automatically · ~7,972 →
  ~1,087 tokens · 0.1 s · used 18 tokens · ~$0.0001` or says why
  nothing changed, with a line below it when the turn will not compact
  on its own again. `axio ask` writes the same lines to stderr, or with
  `--json` the `compaction.started` and `compaction.completed` events
  ([below](#event-stream)), whose `trigger` says whether the threshold
  or an overflow started it. After an overflow the row starts as
  `Compacting automatically: the request was too long for the model at
  ~9,120 tokens`, and one that does not happen says the turn stops. A
  wait to send the summary request again
  shows as a turn's request's does, as the footer's countdown, the
  stderr line or a `step.retrying` event with `purpose` `compaction`
  between those two. The summary request's usage counts toward
  the turn and the session in both, and toward a
  [live check](#live-checks)'s allowance and record, as does each
  attempt sent again that may have been billed.

The [planner tests](../crates/axio-core/src/tests/context.rs) cover the
budget, cuts inside one long turn, calls and results kept together,
nothing to drop, nothing older than the entries kept and replaying a
boundary, and that the summary request keeps the newest reasoning
whole, that kept after the cut included. They also check the estimate's bounds, the measure across
replies with and without usage, and that a request compacted inside a
turn sends its summary after its prompt and keeps each call with its
result. Loader tests use synthetic
repositories with a private home and data folder. The
[automatic compaction tests](../apps/cli/tests/cli/compaction.rs) run `axio ask`
against the loopback Responses server with the test catalogue's
`small-window-model`, whose window is 8,000 tokens. Crossing its
threshold compacts before the second request, with the events in
order; the summary request has no tools and holds the turn's call and
result; the next request carries the prompt and the summary, with the
tools; the log has one checkpoint and the summary request's usage; and
`--continue` sends the compacted conversation. A long turn on a Chat
Completions endpoint, shaped like a live run's, keeps its latest step
of three large reads verbatim across compaction, and its summary
request carries the plan from that step's reasoning whole. They check
that an
override lowers and raises a model's threshold, named with or without
its provider, that one for another model changes nothing, that a
project cannot set one, and that an endpoint's model compacts only
with an override. A compaction that leaves the context over the
threshold is not repeated, a failed summary request lets the request
go ahead whole and says why, a rate-limited summary request is sent
again with its stderr line and its `step.retrying` event within the
compaction's and its usage recorded once, and, on Unix, Ctrl+C during
the summary request stops the run without a checkpoint, after which
the continued session compacts before its first request.
The [overflow tests](../apps/cli/tests/cli/overflow.rs) refuse a request as too
long in each wire format, by the OpenAI code for Responses and Chat
Completions and by Anthropic's message for Messages, after a call has
run: the conversation compacts once, with `trigger` `overflow` and no
threshold, the request goes once more after a `step.retrying` with
reason `context_length`, the read runs once, the resent request carries
the summary and nothing of the refused attempt, and the log has one
checkpoint and the three replies' usage. A second refusal ends the turn
with the context-length failure after four requests, as do a refusal
with nothing to compact, after one, and a summary request that fails,
after three. A refusal the stream reported after output began is never
sent again. The [context use tests](../apps/cli/tests/cli/context_use.rs) check
each reply's own count against `fixture-model`'s window in
`step.usage` and the result, and the same value at the end of the
stderr line; an estimate, marked as one, before any reply and after a
reply that reported no usage, with an unknown window shown as unknown
and a failure still one line; and an endpoint's window that gives its
model a threshold of 5,400 and a share, while the user's threshold for
it still wins. [Pseudo-terminal tests](../apps/cli/tests/cli/interactive.rs)
recover from a refusal in the interactive session and show context use
on the turn's line.
[Environment tests](../crates/axio-runtime/src/environment/tests.rs)
read `HEAD` in a repository, a linked worktree, a submodule-style
`gitdir:` file, both object formats and a folder outside Git, and check
that an untrusted project runs no Git. On Unix, a synthetic repository
whose configuration names an fsmonitor hook, a clean filter and a
required process filter shows that none of them runs, a `git` inside
the repository is never used, and a slow `git` is stopped at its
deadline. [Section tests](../apps/cli/src/context.rs) cover its wording, its
budget with every value at its limit and a repository with 10,000
untracked files. [CLI tests](../apps/cli/tests/cli/environment.rs) in both hosts
check that the section reaches the loopback provider with every field
and no variable's value, and that its bytes stay the same across steps,
automatic compaction in `axio ask`, `/compact` in the interactive
session and resume, with the section once in each request and in the
log and never in a summary request.

## Settings and trust

[The runtime's settings module](../crates/axio-runtime/src/settings/mod.rs)
checks settings files against one schema and combines them in layers.
[The CLI](../apps/cli/src/settings.rs) adds the environment and flags and
decides whether a project's files apply.

**Files.** Settings are JSON objects, read with `serde_json`. The file
names are working names.

- **User.** `user-settings.json` in the configuration folder, beside the
  personal `AGENTS.md`: `AXIO_DIR` when that is set, otherwise
  `$XDG_CONFIG_HOME/axio` or `~/.config/axio` on Linux and macOS, and
  `%APPDATA%\axio` on Windows. A relative `AXIO_DIR` is refused with
  exit code 2 before anything is read.
- **Project.** `.axio/project-settings.json`, to share, and
  `.axio/local-settings.json`, for overrides meant to stay out of
  version control, in the project folder. That is the repository root, found as
  for instruction files, or the working directory outside a repository.
  The home folder is never a project, so `~/.axio` is never read. Each
  file must be a regular file in a real `.axio` folder; a link is
  reported and not followed. An earlier release's `.axio/settings.json`
  gets a one-line notice and is never read
  ([decision 8](decisions.md#8--data-location-and-earlier-data)).

Help and version read no settings files. A file over 256 KiB, or one
that does not parse, is reported and has no effect. The rules in one
project file may hold 16 KiB of text, since they are matched against
every call before the user has trusted the folder. A rule past that
covers every use of its tool, so a long file is reported and only ever
makes Axio stricter.

**Layers.** From lowest to highest: built-in defaults, the user's file,
the project's file, its local overrides, the environment and
command-line flags. The highest layer that sets a value wins, so
removing layers from the top reveals each one below. Objects merge key
by key, and rule lists combine, each rule keeping the layer and file it
came from.

**Terminal preferences.** Named designs live in the user's
`appearance.json`. A snapshot in the user's `workspace-appearance.json`
takes precedence for the exact canonical launch folder. The key is a
SHA-256 digest of the path's encoded bytes. Both files use the same
lock, size limit and atomic replacement. Saves compare the previous
file contents under the lock to detect another session's edits.
Projects cannot supply either file.

**Editing defaults.** `axio config set --user NAME VALUE` and
`axio config unset --user NAME` edit `model`, `reasoning` and
`turn.max_steps`. The command checks the provider name and any custom
endpoint's model list offline. It shares the model picker's lock and
[private file replacement](../crates/axio-runtime/src/settings/save.rs).
It preserves unrelated keys, refuses ambiguous step limits and reloads
the layers to show the effective value. A running session keeps its
current settings. These edits leave project files and trust decisions alone.

**Schema.** Only settings for features that exist:

| Setting | Value | Project | Also set by |
| --- | --- | --- | --- |
| `model` | A model id, optionally after `anthropic:` or `openai:` | Yes | `AXIO_MODEL`, then `--model` |
| `reasoning` | A [reasoning level](#reasoning-levels): `off`, `minimal`, `low`, `medium`, `high`, `xhigh` or `max` | Yes | `--reasoning`, which also takes `default` |
| `permissions.allow` | Rules, written as `--allow` takes them | No | `--allow` |
| `permissions.ask` | Rules | Yes | `--ask` |
| `permissions.deny` | Rules | Yes | `--deny` |
| `instructions.max_file_bytes` | 1 to 1,048,576; 32,768 by default | No | — |
| `instructions.max_total_bytes` | 1 to 1,048,576; 65,536 by default | No | — |
| `endpoints` | Named model endpoints, described below | No | — |
| `compaction.thresholds` | Model ids and the context use in tokens, 1 to 100,000,000, over which a turn compacts first | No | — |
| `turn.max_steps` | The most requests one turn may send, 1 to 1,000; 200 by default | No | `axio ask --max-steps` |

```json
{
  "model": "anthropic:example-model",
  "permissions": {
    "allow": ["shell:cargo test *"],
    "deny": ["edit_file:secrets/**"]
  },
  "instructions": { "max_file_bytes": 16384 }
}
```

An unknown key is reported with its file, its line and, when one is
within three edits, the closest valid name, and has no effect. A notice
shows at most 64 characters of a name from a file, with control
characters escaped, so a file cannot drive the terminal, and lists at
most 20 mistakes for each file. An invalid value or rule is reported
without repeating it, and the layer below applies. A model or rule from
a flag or variable is checked as before and stops the run with exit
code 2. Keys, proxies, a permission mode and trust defaults are not
settings. Keys stay in the environment: an endpoint names the variable
that holds its key, never the key.

**Thresholds.** `compaction.thresholds` maps model ids, written as the
`model` setting takes them, to tokens:
`{"compaction": {"thresholds": {"anthropic:example-model": 150000}}}`.
`anthropic:` and `openai:` name the provider, `NAME:` an endpoint, and
a bare id an OpenAI model; a registry model also matches by any alias.
Each entry is checked on its own, and a mistake names its line. The
highest layer that sets a threshold for the session's model wins, and a
project's thresholds are ignored with a notice.

**Step limit.** `turn.max_steps`, as in `{"turn": {"max_steps": 400}}`,
is the most requests one turn of `axio ask` or the interactive session
may send; `axio ask --max-steps N` sets it for one run, and a value
outside 1 to 1,000 there exits 2. The default of 200 leaves room for a
broad change across many files. Token and cost allowances, Ctrl+C and
compaction already bound a long turn, so the upper bound only keeps a
mistyped value from letting a turn that loops run on for hours. Only
the user sets it, since it bounds what one turn may cost: a project's
value is ignored with a notice.

**Endpoints.** Only the user's file defines model endpoints that speak
Chat Completions, each named by its key in `endpoints`:

```json
{
  "endpoints": {
    "local": {
      "base_url": "http://127.0.0.1:8080/v1",
      "models": ["coder"],
      "local": true,
      "context_windows": {"coder": 32768}
    },
    "gateway": {
      "base_url": "https://gateway.example.test/v1",
      "models": ["model-a"],
      "key_variable": "GATEWAY_API_KEY"
    }
  }
}
```

A name is 1 to 64 letters, digits, `-`, `_` or `.`; `openai` and
`anthropic` belong to the built-in providers. `models` lists 1 to 64
model ids the endpoint serves. `key_variable` names the environment
variable that holds the endpoint's key; without it no key is sent.
`reasoning` lists the [reasoning levels](#reasoning-levels) the
endpoint accepts as `reasoning_effort`, such as `["low", "medium",
"high"]`, for all its models; without it none is sent.
`context_windows` gives models it lists a context window, from 1 to
100,000,000 tokens, for automatic compaction's
[threshold](#model-registry-and-usage) and context use; a model
without one has an unknown window. An
endpoint must use HTTPS unless `local` is true. A local endpoint may not
take its key from `OPENAI_API_KEY`, `ANTHROPIC_API_KEY` or the variable
of an endpoint that is not local, so a cloud credential never reaches
it ([decision 19](decisions.md#19--local-model-servers)). An endpoint
with a mistake is reported with its line and left out, and its name
stays taken: a model that names it is refused rather than sent to
another provider. Commands never inherit an endpoint's key variable.

**Safe keys.** `permissions.allow` would widen what Axio may do, so only
the user's file may set it. The instruction limits are the user's too:
they apply to the personal instruction file as well and set what every
request costs. A project file that sets any of these has them ignored,
with one notice naming every such key and file. Ask and deny rules only
narrow, because deny wins over ask and ask over allow: adding them
never lets a call run that the user's settings would not. A trusted
project may choose the model, which also chooses the provider and so
which of the user's keys is sent and where the code goes. The trust
question says so, and the model runs with the user's own keys and
endpoints. A trusted project may also choose the reasoning level,
which sets how much each request may cost, as the model does, but
cannot widen what Axio may do, change where requests go or which key
they carry; the model's own levels still bound it. A project chooses
`NAME:ID` only among the endpoints the user defined and the models each
lists. It can never define an endpoint or
name a key variable, so it cannot send a key anywhere the user has not
already sent it. An id whose prefix names neither a built-in provider
nor a user endpoint is refused before any key is read or request sent.

**Trust.** A project's ask and deny rules apply as soon as Axio finds
them, because they can only narrow: leaving them out until the user
answers would let Axio do more in a new folder, such as a new worktree,
than in one the user trusts. Its other settings are listed and not
applied until the user trusts the folder. Declining it turns the rules
off too. Decisions are kept in
`trusted-folders.json`, a working name, in the data folder, keyed by the
project folder's canonical path. Each records the digest of the project
settings it was made for:

```json
{
  "format": 1,
  "folders": {
    "/work/project": { "trusted": true, "digest": "sha256:9f86…" }
  }
}
```

The digest is SHA-256 over what `.axio/project-settings.json` and
`.axio/local-settings.json` would apply, as the trust question lists
it: each value they set that a project may set, with the file it comes
from, in order. Both files count whether or not version control tracks
or ignores them, since a file inside a repository may have come with
it, and Axio never asks version control. Keys only the user may set,
layout and the order of keys do not count, a missing file counts as an
empty one, and the digest is the same from any folder in the project. A
decision holds only while the digest matches. When what either file
would apply changes, or the decision was recorded without a digest, the
folder is undecided again, even if the user declined it before: both
files' rules apply, the interactive session asks again, saying why, and
`axio ask` leaves their other settings off with one line that says to
run `axio` there to decide.

The record is read only when a folder has settings waiting, without a
lock, and reading creates nothing. A writer creates the data folder
privately and holds a lock on `trusted-folders.lock`. It removes any
temporary file a crashed writer left, reads the record and refuses one
that does not parse rather than overwrite it, keeps every other folder's
decision, writes a private temporary file, syncs it and renames it over
the record. A write stopped at any point leaves the old record or the
new one; a failed write removes its temporary file, and the next writer
removes one a crash left.

No decision is used, and the folder counts as undecided with a notice
saying why, when:

- the record cannot be read or does not parse; it is never replaced;
- on Unix, the record or the data folder belongs to another user or is
  writable by group or others. The notice names the path and the
  `chmod` that fixes it. Windows does not check access control lists
  and relies on the owner-only access of the local application data
  folder;
- `HOME` (`USERPROFILE` on Windows) is unset or empty, so the home
  folder cannot be told from a project.

Outstanding for Windows parity: access control lists on the trust
record, data folder, sessions folder and settings files are not
checked; Unix permission checks cover them.

The interactive session does not ask in these cases, since its answer
could not be kept or trusted.

- **Interactive.** When a project has settings and no decision that
  covers them, the session is set up with only their rules and asks with
  the first frame. The
  question lists the folder, then each file and every setting it would
  set, says that any rules already apply and that `No` turns them off,
  says that trusting also lets Axio run Git there with its
  fsmonitor and filters off, as the [environment
  section](#instructions-and-compaction) does, and highlights `No`. `y`
  trusts and records the folder, then sets
  the session up again with the model, rules and instruction limits.
  `n`, or Enter on `No`, records that the folder is not trusted and
  sets the session up again without its rules. Esc records nothing, so
  the rules stay and the next session asks again. The question takes
  every key until it is answered. A declined folder's settings are
  listed in a notice at each start.
- **Headless.** `axio ask` never asks and never records a decision. In
  a folder without a decision that covers its settings, it applies the
  rules. When that or a declined folder leaves settings out, it writes
  one stderr line naming each file, the settings not applied and why,
  and reports them in a `settings` event with `--json`. If the folder
  has nothing but rules, the line says that those apply. A trusted
  folder's settings apply. Everywhere, a refusal by a project's rule
  names its file.

**Verification.** [Unit tests](../crates/axio-runtime/src/settings/tests.rs)
cover precedence across every layer, key-by-key merging, rule lists and
their origins, the home folder, user-only keys and what applies before
trust, after it and once declined. They check project rules against every kind of call to
show that they narrow and never widen, and cover unknown keys, invalid
values, the earlier release's file, links and the trust record: kept
per folder with its digest, refused and left alone when it does not
parse, refused when others can write it or its folder, written by
concurrent writers, private, and whole after a write stopped at each
step, with no temporary file left. They check that the digest changes
with what either project file would apply and with nothing else.
[Command tests](../apps/cli/tests/cli/settings.rs) check that help and version
read nothing, the model at each layer, undecided, declined and trusted
folders with `axio ask`, a project rule that beats what the user allows
before trust, changed shared settings, local overrides
committed to a Git repository and ignored by it, decisions without a
digest, unusable and exposed records, a missing `HOME`, the home
folder, the instruction limits and a mistake in a file.
[Pseudo-terminal tests](../apps/cli/tests/cli/interactive/trust.rs) answer the
question with `y`, Enter and Esc. They check what it lists, that the
rules apply after `y` and Esc and with an unusable record but not after
Enter, that it is
asked once and again when either file's settings change or the
decision has no digest, that an unusable record is reported without asking,
that the decision is kept outside the repository, and that a trusted
folder can supply the model a session lacked.

## Interactive session

`axio` with no arguments opens [the session](../apps/cli/src/interactive.rs)
when standard input and standard output are both terminals; otherwise
it prints the usage, as `--help` does. It runs each prompt as a turn
with the same engine, tools, default approval rules and session log as
`axio ask`, and draws with `axio-term`. `TERM=dumb` is refused with a
message pointing to `axio ask`, since plain mode has no editor yet.

**Threads.** The interface thread owns the `Terminal`, [layout](../apps/cli/src/interactive/layout.rs), renderer,
transcript, `Control` and `Decoder`, and waits on one channel. An input
thread reads standard input into that channel, so the 50 ms Esc timer
and the 500 ms paste pause work the same on every platform. The loop
checks for resize and resume once a second while idle. A timeout with
no change skips layout and menu search. Input and worker messages wake
it immediately. Changing activity, opening prompts, hidden key entry
and exit warnings keep the 250 ms interval. Earlier decoder deadlines
always take precedence. A [worker thread](../apps/cli/src/interactive/worker.rs)
starts with the first prompt. It owns the file tools, whose ledger
lasts the whole session and starts from the log's when it resumes one,
the shell tool with its [background commands](#background-commands),
the session's [saved output](#saved-output), the
runtime and the session writer, the standing instructions and the conversation, runs one turn
or compaction at a time and sends owned updates back: text as it
streams, call rows, approvals, compactions and the turn's end.

**Turns.** Instruction files are found when the session opens, and a
notice names those that loaded and any cut or left out. Each prompt is
a turn that carries every earlier turn of the session's active branch,
as compaction left them. A new session's log is created at the first
prompt that can run; the first prompt of a run adds an `instructions`
record when any file was found, and each prompt appends a prompt record
and its turn's items and commits as `axio ask` does. The provider comes from the same
[entry point](../apps/cli/src/provider.rs) as for `axio ask`, without a model
flag: the development script when one is named, otherwise the provider
for the `model` setting, from `AXIO_MODEL` or a [settings
file](#settings-and-trust), with the session id as its prompt cache key.
When the initial selection lacks a model or built-in key, the terminal
opens with the draft intact. Enter on an empty prompt or Ctrl+G opens
provider selection. Selection retries setup with the original session
choice. Invalid settings that prevent selection still fail before
terminal entry. Headless runs never open setup. The [configuration
report](../apps/cli/src/config.rs) uses the loaded settings in both hosts.
`/config` includes session overrides at the flag layer. Enter during a turn offers
plain text to a turn-local inbox. After all tool results for the step,
the engine claims each pending steer as a user item before the next
request. The terminal retains the draft until the item starts. Taking
it back races with claiming it under the same lock. Alt+Enter, file
mentions and drafts still waiting at successful completion run as
separate follow-ups. `/queue` lists waiting drafts by number.
`/queue edit` restores them in order without ending the turn. `/stop`
uses the same cancellation path as Ctrl+C. Stopping the turn also
returns queued drafts to the editor.

**Compaction.** `/compact`, with an optional note on what to keep,
compacts the conversation between turns, as
[below](#instructions-and-compaction) describes. While it runs, a row
says `Compacting the conversation` and Esc or Ctrl+C stops it; the row
then ends as `Compacted 3 items · ~4,210 → ~1,050 tokens · 2.1 s ·
used 3,900 tokens · ~$0.0083`, or says why nothing changed: there is nothing older
than the work kept as it is, without asking the model, or the summary
would not be smaller than what it replaces, and then nothing is
recorded. Sent while a turn runs, the command stays in the draft with a
notice to send it again when the turn ends. Before a session's first
turn there is nothing to compact, and the session says so; a resumed
session can compact before its next prompt. A turn also compacts on its
own before a request whose context use is over the model's threshold,
as [below](#instructions-and-compaction) describes, and shows it as a
row of its own.

**Reasoning.** `/reasoning` sent as a prompt shows the
[reasoning level](#reasoning-levels) requests carry and the levels the
model has, such as `Reasoning: medium, the model's default.
gpt-5.5 has off, low, medium, high and xhigh.`
`/reasoning LEVEL` or `/reasoning default` changes it from the next
request, which the worker records before that request, and a notice
says what applies, with the nearest level for one the model lacks. A
level that is not one of the scale stays in the editor with the
choices. Sent while a turn runs, the command stays in the draft with a
notice to send it again when the turn ends. Without a model it says how
to choose one. When the session opens, a notice says when the level
from the settings is not sent as chosen, and a level chosen with
`/reasoning` holds for a session continued with `/resume`.

**Approvals.** A call the rules allow runs. The rules are the
`permissions` settings. A denied call is refused as in `axio ask`. A call that needs approval waits for the user: the
worker sends the approval and blocks until the interface answers or
the turn stops. An edit or write is worked out first with
`Files::preview`, which checks the call as the tool would and writes
nothing, so a call that would fail fails without asking, and the
approval shows `Edit notes.txt · +1 −1` with numbered diff rows. A
command shows its full command line and working directory, and says
that there is no sandbox. The answer is `Yes, once` or `No`, by `y`,
`n`, arrows and Enter; Esc declines and Ctrl+C declines and stops the
turn. `Control` keeps every key in the first 300 ms, and every paste,
in the draft, and the approval says when keys went there. Yes reworks
the preview and runs the call only if it is unchanged; otherwise the
row says the file changed since the edit was proposed and nothing is
written. A decline is recorded as a refused call whose output starts
with `Declined`. A model call shows why the rules require review.
After the guard, `r` opens a separate editor whose Enter appends a
reason to the refusal. Esc discards that editor and restarts the
approval guard. A diff that does not fit beside the editor goes to the
transcript whole before the approval opens. Press `d` for full-screen
diff review. Project-wide approval remains planned.

**Running commands.** While a command runs, its row shows its latest
lines below it, at most five, as the shell tool offers them every
200 ms at most, and the time it has run once a second has passed, such
as `Running cargo test · 12 s` or `· 1 min 5 s`. A search's row counts
its seconds the same way. The interface rewrites a row only when its
whole seconds change, so the time moves at most once a second. Only
the latest lines cross from the worker, at most 4 KiB each time, so a
command's output never piles up in the interface. When the command
succeeds the lines fold away and the row says `Ran cargo test · done in
4.2 s`; a failed or stopped command keeps the last five lines of its
result below the row instead.

**Applied diffs.** An applied change shows the rows of its diff below
its row. One over 20 rows shows its first hunk, at most 20 rows of it,
then a line such as `… 16 more lines · Ctrl+O shows the whole diff`. The file tools
make one hunk per change, so that is the first 20 rows.

**Details.** Ctrl+O, between turns or while one runs, lists the
session's finished call rows, newest first. Arrows choose, Enter writes
the chosen row's details to the transcript and Esc closes, keeping the
draft. The details name the call: a command's full command line, or
the tool and the file or search. Then come the rows of a diff it
applied and the result exactly as the model received it, so a folded
command's whole output, as far as its result kept it, can be read
again. The interface keeps the latest 32 rows' details, each cut at
64 KiB, so the list is bounded. An approval that opens closes the list.
Earlier sessions' rows, a full-screen view and searching it are not
built.

**Session rules.** A command's approval also offers `Yes for this
session`, by `s` or the arrows, when exact rules could let its line run:
Core's `Rules::exact_rules` gives one exact allow rule for each simple
command that no rule decides, its words joined by single spaces, and
none when the line cannot be checked or a rule asks about or denies one
of its commands. The approval lists those commands, under `s allows
these for the rest of this session, exactly as written:`, before any
choice. An exact rule matches only its text, so `cargo test` covers
`cargo test 2>&1` and `cd sub && cargo test`, but not `cargo test --all`.
Choosing it adds the rules to a store the interface and the worker
share, then runs the call once; every later call is judged by the
settings' rules and the store's together, so a deny or ask rule still
wins. The store is only in memory. `/resume` and every launch,
`--continue` included, start with an empty one, and nothing writes it
to a file. An edit offers no session choice: its approval binds to the
diff shown, so each change is approved on its own.

**Listing rules.** `/permissions`, sent as a prompt or while a turn
runs, is handled by the interface and never sent to the model. It
lists every rule that applies, deny first, each with its source: a
flag, the user's settings file, a project's settings file or this
session. Then it names, under each project settings file, the
rules that do not apply and why: allow rules, which only the user's
settings may set, and every rule once the folder is declined. A last
line names the calls that run by default, including task updates.

**Task progress.** The interactive worker also declares `update_tasks`.
It replaces up to twelve tasks on this branch, with at most one active.
The permission check honours whole-tool rules. No file or process
access is involved. The session projection pairs each task call with
its successful result before applying compaction, so a later failed
or denied update leaves the last accepted list intact.

**Waiting to retry.** While the provider waits to send a request
again, the footer replaces elapsed time with the reason for the wait
instead, such as `Rate limited by openai · retrying in 8 s (attempt 2
of 4) · Esc stops`, and counts down once a second. With reduced
motion the host omits the countdown and live elapsed times. The retry
schedule, approval guards and completed durations are unchanged.
Esc or Ctrl+C ends
the wait at once and the turn stops as any other. A compaction's
summary request waits the same way, whether `/compact` or the turn
sent it. When a reply breaks off, Axio drops the line still streaming.
If the reply had text, a notice says `The reply broke off. Axio discarded
the partial reply and is trying again.` The notice applies whether or
not any of that text reached scrollback. The footer
adds `discarding the partial reply` to the wait.

**Stopping.** Esc while a command runs cancels that command's process
tree and the turn goes on: the model receives the result prefixed with
`Stopped by the user`, and the row says `stopped by you after 1.2 s`.
Esc stops a running search the same way, and the model receives what
it found so far. A search's row says what it looked for and found, such
as `Found 12 files matching **/*.rs in src · listed 500` or
`Found 40 lines in 6 files matching fn main · listed 20`.
Ctrl+C stops the turn, which cancels the running command through the
turn's stop token. Ctrl+D on an empty draft or Ctrl+C twice exits:
the turn stops, the worker stops its commands with the same 2 s grace
as `axio ask` and commits the session, and then the live region is
erased, leaving the transcript in scrollback, and the terminal is
restored. Exit waits at most 5 s for the worker. Ctrl+Z suspends.

**Resuming.** `axio --continue` continues the latest session in the
folder, or starts a new one and says so when there is none.
`axio --session ID` continues a session by its id, a unique start of
it or the path of its log, and `axio --new-session ID` starts one with
a chosen id. The session is found and opened before the terminal
changes; an unknown or ambiguous id exits 2 and a session locked by
another process exits 1. A resumed session does not reprint its
transcript: it says how many turns it has, shows the last prompt and
its answer folded to 12 lines, how the last turn ended, and each call
that may have partly run, which was not run again. A log in a newer
format or with damage opens read-only, and a prompt sent to it stays in
the editor with the reason. On exit, once the session has a log, Axio
prints `Resume this session with: axio --session <id>` after restoring
the terminal.

**Usage.** When a turn ends, a notice sums what its replies
[spent](#model-registry-and-usage), such as `830 tokens in (420 cached)
· 49 out · ~$0.0016`, and adds the session's cost, such as `· session
~$0.0018`, once earlier replies count. Cache reads and writes are shown
when a reply reported any. A compaction's row adds its tokens and cost,
and the session total counts it. The short turn line omits unknown
prices. `/usage` reads the latest worker summary or the opened log's
totals before the first resumed turn. It and the exit summary report
`cost unknown` for missing prices. Under a dollar, costs show four decimal
places, or `<$0.0001`. Before the resume line, the exit prints the
session's total, such as `This session used 854 tokens in (420 cached)
· 61 out · ~$0.0018`, counting replies from before a resume. A turn in
which no reply reported usage, as with the development script, shows
no line.

**Branching.** `/branch` sent as a prompt opens a picker of the active
branch's prompts, newest first. Arrows choose, Enter branches and Esc
closes. Choosing a prompt goes back to just before it: the worker
makes the next record follow the prompt's parent and rebuilds the
conversation from the log up to that parent, so a compaction recorded
after the prompt no longer applies and what it replaced is sent again.
The file tools' ledger goes back to what the log holds at that parent,
so a file the old branch changed or first read must be read again
before it is changed. The prompt returns to the editor to revise. The
old branch stays in the log. No file changes.

**Resuming another session.** `/resume` sent as a prompt between turns
opens a picker of this folder's other sessions, newest first: when each
was last written, its size in turns and its first prompt on one line,
with tabs as spaces and other control characters as escapes such as
`<U+001B>`. The picker accepts an initial query after `/resume` and
keeps typing while the listing loads. A token discards results for
closed pickers. Filtering matches every word against the session ID
and first prompt, including lines beyond the displayed preview. The
selected ID and result count sit below the matching rows. Enter uses
the same filtered index that determines the highlight.
A thread lists them with `Store::sessions`, so the editor
never waits for storage. It reads every header, as `--continue` does,
then at most 128 KiB from the start of each of the 100 newest logs; a
log longer than that shows its count as a lower bound, such as `4+
turns`, and the rest of the folder is counted below the list. Each row
also says whether the session is in use, which a shared lock held for a
moment tells, written in a newer format, or damaged; Enter on such a
row says why it cannot be continued and keeps the picker open. Arrows
choose, Enter continues the chosen session and Esc closes, changing
nothing. Continuing opens the chosen log for writing first, so if that
fails nothing changes. The provider and tools are set up again from the
same settings, the current session closes as on exit, on its worker's
thread, and a prompt sent meanwhile waits for it. The resumed session
shows what `--session` would, and the exit line names it. Without a
model, `/resume` says how to choose one and opens nothing; during a
turn it stays in the editor.

**Windows.** The session builds and lints for Windows and uses the same
threads; console modes come from `Terminal`. It has not been run in a
Windows console or tested there, and Ctrl+Z does not suspend.

**Verification.** [Pseudo-terminal tests](../apps/cli/tests/cli/interactive.rs)
run the built binary on Unix in its own process group on a new
pseudo-terminal, with scripted replies, a private workspace and
`AXIO_DIR` in a temporary folder. They type a prompt and read the
answer, approve and decline an edit, show that a key in the guard
window and a pasted `y` with Enter answer nothing, stop a running
command with Esc and check that its child is gone, watch a command show
its last five lines and its seconds while it runs and fold them once it
succeeds, open its details with Ctrl+O and Enter, and exit with Ctrl+D
and Ctrl+C twice. [Markdown tests](../apps/cli/tests/cli/interactive/markdown.rs)
stream an answer in 13-byte pieces and check its rendered rows, that a
clipboard sequence inside it never shows and that the session log keeps
the source, then fold a long applied diff and open it whole with
Ctrl+O. [Permission tests](../apps/cli/tests/cli/interactive/permissions.rs)
approve a command for the session and check that it runs again in that
turn and the next without asking, that a chain with a denied command is
still refused and other arguments ask, that `y` keeps no rule, that an
edit offers no session choice, and that a resumed and a new session ask
again. They list `/permissions` before and after a session rule, with
the folder declined and then trusted, and check that the log holds no
`/permissions` prompt. Against the loopback Messages server, Ctrl+C during a
streamed reply stops the turn, closes the connection and records the
stop, and the next prompt runs. Against the loopback Responses server,
a rate limit's 30-second wait counts down in the footer, and Esc stops
the turn without sending the request again, both for a turn's request
and for an automatic compaction's summary request, which records no
checkpoint. Against the loopback Responses server they check that
an `AGENTS.md` reaches every request, that `/compact` sends its note
and the transcript in a request without tools, that the next request
holds the prompt, the final answer and the summary and no tool call,
and that the log gains one checkpoint. With the test catalogue, they
check each turn's usage line, the compaction row's tokens and cost, the
session total in a later turn's line and on exit, and the purposes of
the log's `usage` records. They also check that a summary
no smaller than what it replaces is refused, records nothing and leaves
the next request unchanged, and that a turn over the threshold of the
test catalogue's `small-window-model` compacts on its own, counts the
summary request in its usage line, and that the next turn continues the
compacted conversation. With scripted replies, they check that the
script's summary is recorded in its sections with its ledger, and that
`/compact` before the first turn, during one, and when nothing is older
than the work kept changes nothing and asks the model for nothing.
Against the loopback Responses server with a test catalogue they show
the levels with `/reasoning`, keep an invalid level in the editor,
change the level and check that only the next request carries it and
that the log records it before that prompt, check that the command
waits while a turn runs, and check that choosing max mid-session
lowers the compaction threshold, so a read the default level would
carry compacts first, with a summary request at high. After
each exit they compare the terminal's settings and modes with those
before launch, and they read the session log.
[Resume tests](../apps/cli/tests/cli/interactive/resume.rs) run the printed exit
line and `--continue`, check that a resumed session shows only its last
turn, branch at the second of three prompts against the loopback
Responses server and check the fourth request, branch before an edit
and check that the new branch's edit that assumes it fails as stale,
open a newer-format log read-only, and resume a log killed during a
command. With `/resume` they list two sessions of the folder and not
one of another, check the order, the row contents and the escaped
control characters, continue the older one after a turn in a new
session, which closes and keeps its log, and send a prompt to it at
once; they check that an empty list, a session in use by another
`axio` and one in a newer format are shown and refused, and that Esc
keeps the current session; and they list 150 sessions in a 40-column
window, which shows the newest 100 cut to the width and counts the
rest, keeping the heading on screen there and in a full list with
nothing older. Against the
loopback server they also compact, exit and continue with `axio
--continue` and then `axio ask --continue`, checking that both send the
summary and not the read it replaced, compact a resumed session before
its next prompt, and branch before a compaction, checking that the
request holds the read again in full and no summary. The [first usable
fixture](../apps/cli/tests/cli/interactive/scenario.rs) runs the headless
fixture's task interactively, approving each diff with `y`, stopping
the tests with Ctrl+C and finishing it after `axio --continue`.
[Undo tests](../apps/cli/tests/cli/interactive/undo.rs) check that numbered reviews
preserve newer changes across resume and recheck files at confirmation.
At 40, 80, 120 and 220 columns with eight rows and colour disabled,
a resumed session shows the selected set in reverse video, keeps
the removal count visible during scrolling and returns the cursor
to the editor after cancellation.
The worker resolves the number on the active branch and uses the selected
turn's prompt sequence for the existing undo record. Tests also verify
sequential `/undo`
with byte-exact BOM, CRLF and permission preservation, removing created
files, refusing to overwrite manual edits until the user chooses (`d`
for unified diffs, `Esc` to cancel, `r` to restore only unchanged
files), reporting files changed by shell commands as untracked without
restoring them, keeping completed edits from interrupted turns undoable,
and summarising intact, externally modified and command-changed files on
resume. The
[wording tests](../apps/cli/src/turn/wording/tests.rs) cover each tool's
running, done and approval sentences and the numbered diff rows.

## Headless tasks

`axio ask` runs one task without a terminal
([decision 7](decisions.md#7--command-names)). [The command](../apps/cli/src/ask.rs)
takes the prompt as its one argument, or reads one bounded line of
stdin, at most 65,536 bytes of UTF-8 without its line ending. It never enters raw
mode. With no prompt argument and a terminal on stdin, it exits 2
instead of waiting for someone to type. Ctrl+C is registered before
stdin is read.

**Order.** Arguments come first, then the data-location variable, the
[settings](#settings-and-trust), the provider, the data folder and the
prompt. Each settings notice is one stderr line, written first. With no model configured, or no usable key for it, the run
prints one stderr line and exits 2 before reading anything else. An
invalid model id or endpoint, or an unusable `AXIO_DIR` or script, also
exits 2 and names its flag or variable without repeating the value. So
does a model that names an endpoint left out for a mistake, or one its
endpoint does not list, and an invalid `--reasoning` level. A
[reasoning level](#reasoning-levels) that is not sent as chosen gets
one stderr line, such as `gpt-5.1 has no reasoning level xhigh, so it
uses high, the nearest it has.` Once the prompt is accepted, the
run creates a session, finds the instruction files and records them,
starts the runtime's I/O thread and runs `Turn::run_steps` in the
current directory with the file tools, the shell tool, `process`,
`read_output` and the turn's step limit: 200 requests by default,
`turn.max_steps` from [settings](#settings-and-trust), or `--max-steps N`
for one run. A file that was cut or left out gets one stderr
line, such as `Skipped AGENTS.md: it links outside its folder, which an
instruction file may not.`

**Provider.** [One entry point](../apps/cli/src/provider.rs) chooses the
provider for a turn, so every command that runs turns makes the same
choice from the `model` setting and the environment.

- **Script.** For development and tests, `AXIO_DEV_SCRIPT` names a
  [script file](../apps/cli/src/provider/script.rs) of replies, one per request
  in the order the session makes them, across turns and compaction,
  made of text and reasoning deltas, tool calls, pauses and failures.
  It wins over any model. It replays the same replies whatever the
  prompt, and a request past the last reply fails the run. The variable
  and the scripted provider stay as a development-only regression
  fixture for tests and the performance harness. The
  [fixtures](../apps/cli/tests/fixtures/ask) are checked in.
- **Responses.** Otherwise the `model` setting names a model, from
  `--model`, then `AXIO_MODEL`, then the settings files, and the run
  uses the [Responses provider](#responses-provider) with the key from
  `OPENAI_API_KEY`. Both names are working names. A model id is only
  checked for its form: 1 to 256 visible ASCII characters. One the
  [registry](#model-registry-and-usage) does not know still runs, with
  its cost unknown. Requests of one run send the session id
  as their prompt cache key. Reasoning summaries are not requested,
  because nothing records yet which models support them; a
  [reasoning level](#reasoning-levels) is sent where the registry lists
  the model's levels. The shell tool keeps the key out of every
  command's environment.
- **Messages.** A model id that starts with `anthropic:` runs the rest
  of the id on the [Messages provider](#messages-provider) with the key
  from `ANTHROPIC_API_KEY`. `openai:` names the Responses provider
  explicitly; an id with no prefix keeps it. The prefix is the smallest
  rule that selects a provider without a registry, and the colon keeps
  ids that gateways write with a slash, such as `anthropic/…`, on the
  Responses provider as before. The result names the provider and the
  id without its prefix.
- **Endpoints.** An id `NAME:ID` whose `NAME` is an
  [endpoint](#settings-and-trust) in the user's settings runs `ID` on
  the [Chat Completions provider](#chat-completions-provider) at that
  endpoint, with the key from its `key_variable` or none. `ID` must be
  one of the endpoint's models. The result names the endpoint as the
  provider. `openai:`, `anthropic:` and `opencode-go:` are checked
  first. Any other `NAME:ID` is refused before a key is read or a
  request sent, with the same message from the flag, `AXIO_MODEL`, the
  settings, `/model`, `axio models` and `axio doctor`. It names the
  source and shows `openai:NAME:ID`, which keeps an OpenAI id that
  contains a colon. An id without a colon stays on the Responses
  provider.
- **Development endpoints.** For tests and local development,
  `AXIO_DEV_OPENAI_ENDPOINT`, `AXIO_DEV_ANTHROPIC_ENDPOINT` and
  `AXIO_DEV_OPENCODE_GO_ENDPOINT` name a compatible server instead of
  the official Responses, Messages or OpenCode Go Chat Completions
  endpoint, under the providers' rule: HTTPS, or plain HTTP only to
  loopback. OpenCode Go keeps its session header there. With any of
  them set, its provider's key comes only from `AXIO_DEV_KEY`, never
  from `OPENAI_API_KEY`, `ANTHROPIC_API_KEY` or `OPENCODE_GO_API_KEY`,
  so a cloud key goes only to its official endpoint
  ([decision 19](decisions.md#19--local-model-servers)). The endpoint is
  checked before the key is read. The four names are working names,
  and commands never inherit `AXIO_DEV_KEY`.

**Approvals.** Every call is checked against approval rules before it
runs ([decision 6](decisions.md#6--default-approval-mode)).
[Core's evaluator](../crates/axio-core/src/permission.rs) is pure: the
CLI resolves what a call would reach and passes in the path or the
command line. Rules come from the `permissions` settings of every
layer and from `--allow`, `--ask` and `--deny`, each naming a tool and
an optional pattern, such as `edit_file`, `edit_file:src/**` or
`"shell:cargo test *"`. Deny wins over ask and ask over allow, whatever
their order or layer. A
call no rule matches gets the default: reads inside the workspace,
reads of the session's [saved output](#saved-output) and polls and
stops of its [background commands](#background-commands) run, and
reads outside it, edits, writes, commands and input to a background
command need approval. A headless run
cannot ask, so it refuses those calls.

- **Paths.** A file call's path is resolved as the tools resolve it and
  through a final symbolic link, so `..`, absolute paths and links that
  lead out of the workspace are outside it. A relative pattern matches
  the path within the workspace and an absolute pattern the absolute
  path, with `/` between folders. `*` and `?` stay within a folder and
  `**` crosses folders. An allow rule without a pattern covers only the
  workspace. The file system can change between the check and the call;
  containment closes that gap later.
- **Searches.** A `find_files` or `search_files` call is judged as a
  read of the folder or, for `search_files`, the file it searches,
  resolved through links, or of the workspace when it names none, so it
  runs by default and `find_files:vendor` matches a search of `vendor`.
  A path outside the workspace or inside version-control internals
  fails without asking. A search then leaves out every path that a
  `read_file` deny rule or a deny rule for that search tool matches,
  name and count included, and a link whose target such a rule
  matches. A `find_files` rule does not affect `search_files`, nor the
  reverse: a rule does no more than it names, and hiding from one
  search what `read_file` would open protects nothing. It
  does not read a folder when such a rule matches every path below it,
  which `Rules::denies_below` finds for a pattern that ends in `**`,
  such as `secret/**`, or a rule without a pattern. The result says how
  many files and folders were withheld. Ask rules withhold no name from
  `find_files`, since listing a name is not reading the file. A content
  search does read each file, so it leaves unread, and counts, a file
  that a `read_file` ask rule matches, or whose link target one
  matches; the model can read it with `read_file`, which asks. A
  `search_files` ask rule asks before the search runs, by the path it
  searches, as a `find_files` rule does, so once approved the search
  reads every file that no `read_file` rule guards.
- **Commands.** A POSIX command line is split at `;`, `&&`, `||`, `|`,
  `&` and line breaks, respecting quotes and escapes, and each simple
  command is judged by its words joined with single spaces. A pattern
  ending in ` *` also matches the command without arguments. A line is
  allowed only when every command in it matches an allow rule, and a
  deny rule that matches any one denies the line. Substitutions,
  subshells, groups, compound commands, expansions in a command name,
  here-documents and redirections other than to `/dev/null` or between
  descriptors cannot be checked, so they ask even under `--allow shell`.
  Duplicating or closing a descriptor, such as `2>&1`, is not a
  redirection to a file. Deny rules still judge such a line as written.
  A line that starts with `cd` and one folder, then `&&`, needs no rule
  for the `cd` when the CLI finds the folder inside the workspace, where
  every command starts: it must exist and, through any links, be the
  workspace or inside it. Core offers the CLI only a folder without
  expansions or `..` that does not start with `-` or `~`, and the CLI
  refuses a relative one while `CDPATH` is set, since the shell would
  search it first. Rules still judge the `cd`, and the commands after
  it are judged as usual. The Windows command
  interpreter's syntax is not parsed yet, so there a line containing
  any of `& | < > ^ % ( ) " !` or a line break asks.
- **Refusal.** A refused call is answered as `not_run` with the reason
  `refused` and text that tells the model why and not to retry. The user
  sees one stderr line per refusal, such as
  `Refused edit_file (edit-1): changing files needs approval by default, and a headless run cannot ask.`
  A refusal does not end the run. By default a completed turn exits 0.
- **Protected paths.** Rules never widen the file tools' own refusals.
  Writes inside `.git`, `.hg`, `.jj` and `.svn`, to links and to
  hard-linked files fail even when a rule allows the call. So does any
  read or write in the [folder of a Desktop turn](#desktop).

**Output.** Without `--json`, assistant text streams to stdout as it
arrives, each fragment written in full before the next, with a line
break between messages. When stdout is not a terminal, each reply's
text is held until the reply completes, so a reply that
[broke off](#responses-provider) and was sent again leaves nothing in
the saved answer. Reasoning and tool output
are not shown. Each call is reported on stderr in the interactive
session's words: a command or search when it starts, such as `Running
cargo test`, and every call when it ends, such as `Read notes.txt`,
`Edited notes.txt +1 −1` or `Ran cargo test · done in 4.2 s`. A call
that fails has its message, or a command the last five lines of its
result, indented below. A refused call has only its refusal line. When
stdout is a terminal, an answer line still open there ends first, so a
row never runs into it. With `--json` nothing is added and stderr stays
as before. With `--json`, stdout carries only the event stream. In
both modes refusals and the final failure go to stderr, and a closed
stdout ends the run quietly with exit code 1. Text bound for a terminal
on stdout, and every stderr line, first passes through the interactive
session's [sanitiser](../crates/axio-term/src/sanitize.rs): control
characters and escape sequences are removed, even when fragments split
them, and bidirectional overrides are shown as escapes such as
`<U+202E>`. Each message starts afresh, so a sequence one leaves open
hides nothing of the next. Answer text redirected to a file or a pipe
keeps the model's bytes, so `axio ask "…" > answer.md` saves what the
model wrote. Stderr carries only messages for people, so it is cleaned
wherever it goes. Without `--json`, once
the turn ends, one stderr line before any failure sums the turn's
[usage and cost](#model-registry-and-usage), as the interactive
session shows them, such as `1,250 tokens in (730 cached, 490 written) ·
101 out · ~$0.0037`, with the session's cost when a continued session
has earlier replies. No line is written when no reply reported usage.

**Interruption and exit codes.** Ctrl+C cancels the turn. A request
in flight is cancelled in any phase, including a streaming reply, whose
connection is closed. A running command and everything it started stop
through the batch's stop token, and the runtime shuts down, with a
2-second grace, before the run reports. The run exits 130. Otherwise it
exits 0 when the turn completes, 1 for a provider, tool, output, session
or step-limit failure, and 2 for usage, setup and input errors before
the run starts.

**Strict automation.** A failed tool result can reach the model and
leave the turn free to continue. With `--strict`, after session commit
and shutdown, an otherwise successful run exits 1 if any call lacks
a final `done` status or cleanup exceeded the grace period. This includes
refused calls and failures followed by successful retries. No attempt
is made to infer recovery from a later call. Completed changes stay in
place. The answer stays on stdout in text mode and the failure summary
goes to stderr. The policy preserves existing errors and interruptions.

**Provider failures.** A request the provider [sends
again](#responses-provider) writes one stderr line before each wait,
such as `Rate limited by openai (status 429) · retrying in 8 s (attempt
2 of 4)` or `openai had a server error (status 502) · retrying in 3 s
(attempt 2 of 4)`, and with `--json` a `step.retrying` event. A reply
that broke off part-way says so, such as `The reply from opencode-go
ended early · discarding the partial reply · retrying in 2 s (attempt 2
of 4)`. Without `--json` and with stdout redirected, the answer text of
each reply is held until that reply completes, so a reply that broke
off never reaches the saved answer and the one sent again is not a
duplicate; what a turn that stopped had streamed is written once it
ends. On a terminal the text streams as it arrives; when a reply breaks
off, its line ends and the stderr line above says it is discarded.
With `--json`, `step.retrying` names the discarded items. Ctrl+C during the
wait ends the run at once with exit code 130. A failed request ends the
run with exit code 1 and one stderr line, which is also the result's
`error`. A rejected key (401 or 403) names the provider's key variable.
A rate limit, a used-up quota, a too-long conversation, a rejected
request, an overload and a server error each name their status, and say
whether trying again later may help. Other failures, such as a lost
connection or a broken stream, name their kind. A request sent more
than once says how many attempts were made, as in `The provider is
overloaded (status 529) after 4 attempts. Try again later.` No line
holds the key, a header or the response body.

**Session.** The run is recorded through the [session store](#session-log)
with its prompt and every item, refusals included. A step that cannot
be recorded stops the run before its tools run, and the run fails with
exit code 1. The session id is in the result. `--continue`, `--session`
and `--new-session` choose the session as in the
[interactive session](#interactive-session), and a continued run sends
the conversation of the session's active branch, as compaction left
it, with its prompt, and starts its file tools from the ledger that
branch recorded. The
session is found before the prompt is read, so an unknown or ambiguous
id, a chosen id in use, or `--continue` in a folder without a session,
exits 2. It is opened once the prompt is accepted. A session that
opens read-only, or is locked by another process, ends the run with
exit code 1. Each call of the last turn that may have partly run gets
one stderr line, and none is run again.

### Event stream

With `--json`, each stdout line is one JSON object with a `type`. The
stream is experimental: fields may change until the protocol is
declared stable, and `version` changes when they do. Decoders ignore
fields and types they do not know. Strings keep every character, but
DEL, C1 controls and bidirectional controls are written as `\u`
escapes, as C0 controls are, so a line shown on a terminal cannot act
on it or reorder it. Once the run has set up its session
and I/O thread, the last line is always `result`, for completed, failed
and interrupted runs alike, and the first is `turn.started` unless
Ctrl+C came before the turn began. A run that ends earlier, at a usage
or input error or while setting up, writes only its stderr line.

| Type | Fields |
| --- | --- |
| `turn.started` | `version` (1), `experimental` (true), `session` |
| `settings` | Right after `turn.started`, when a settings file needs a word or the project has settings. `notices`: the stderr lines; `trusted`: whether the project's folder is trusted, or null when it has no settings; `not_applied`: each project setting left out, with `file`, `key` and `value`. A project's ask and deny rules apply unless its folder was declined, so they are listed only then |
| `instructions` | After `turn.started` and any `settings`, when any instruction file was found. `files`: each loaded file's `name`, `source`, `bytes` sent, `size` and `truncated`; `skipped`: each file left out with `name`, `source` and `reason` |
| `step.started` | `step`: the request number, from 1 |
| `item.started` | `id`, `item` |
| `item.delta` | `id`, `kind`, `delta`: text appended to the item's content |
| `item.completed` | `id`, `item` in its final state, `stop`: null or why the turn stopped first |
| `step.retrying` | Before the provider waits to send a request again: `step`; `purpose`, as in `step.usage`: `turn` for the step's request, or `compaction` for an automatic compaction's summary request, between its `compaction.started` and `compaction.completed`; `attempt`, the attempt that comes next, from 2, and `attempts`, the most there can be; `delay_ms`, the wait; `reason`: `rate_limit`, `overloaded`, `server_error`, `network` or `ended_early`, or `context_length` when the request was refused as too long and goes once more after a compaction, as attempt 2 of 2 with no wait; `status`, the failed attempt's status, 200 when the stream reported the failure or the reply broke off, or null when no response came; `sent`, false only when the failed attempt's request was certainly not sent; `broken`, true when the failed attempt's reply broke off once it may have begun, with `reason` `network` for a connection that failed or fell silent, `ended_early` for a body that ended before the reply completed, or `overloaded` or `server_error` for an error the stream reported; and `discarded`, the ids of the items that reply started, empty when there were none. Those items are void: a consumer drops every earlier `item.started`, `item.delta` and `item.completed` event with those ids, and later items never reuse them |
| `tool.refused` | `call_id`, `tool`, `decision` (`ask` or `deny`), `reason` |
| `step.usage` | After a model's reply, once its items have completed and before any of its tool calls runs: `step`, `purpose` (`turn`), `usage` as in the result, for this reply alone, `cost`, and `context`, as in the result, after this reply. An automatic compaction's summary request has one too, with `purpose` `compaction` and no `context`, just before its `compaction.completed`. Not written for the script |
| `compaction.started` | After `step.started`, when the request's context use is over the model's threshold, or after the provider refused the request as too long, and something older than the newest work could go: `step`, `automatic` (true), `trigger`: `threshold` or `overflow`, `tokens`: the context use, and `threshold`, null for a model without one |
| `compaction.completed` | `step`, `automatic`, `trigger`; `outcome`: `compacted`, `unchanged`, `failed` or `interrupted`; `reason`: `larger` when unchanged because the summary would not be smaller, else null; `items`: how many it replaced; `before` and `after`: the estimated context use, `after` null unless compacted; `over`: whether the context is still over the threshold, so the turn compacts on its own no more; `error`: why it failed, or null |
| `turn.ended` | `outcome`: `completed`, `interrupted` or `failed`; `stop` |
| `result` | As below |

An `item` has a `type` and the fields of the session log's
[items](#record-format): `message` and `reasoning` have `text`;
`web_search` has `query`, `status`, which is `running` until it ends, and
`sources`, and without a query it is one page the model opened, or that
page and the words it looked for there;
`tool_call` has `call_id`, `name` and `arguments`, the model's JSON text;
`tool_result` has `call_id`, `status` and `output`, plus `reason` and
`stop` when it was not run. Ids increase within a run. Each item
starts once, has any number of deltas and completes once. A tool
result starts as `running` when its call is handed to the tool and
completes with its final status, so these events also report each tool
run. A refused call's `tool.refused` comes just before its result
completes.

| `result` field | Meaning |
| --- | --- |
| `version` | The stream's version |
| `outcome` | Run result after session errors and strict checks, `completed`, `interrupted` or `failed` |
| `turn_outcome` | Core turn result before session and strict checks, as in `turn.ended` |
| `strict` | Whether `--strict` was requested |
| `cleanup` | `complete` or `lingering` if runtime shutdown exceeded its grace period |
| `stop` | Core's stop, named as in the session log, or null |
| `error` | The failure's message, or null |
| `exit_code` | The process's exit code |
| `text` | The assistant text of the last request |
| `steps` | The number of requests sent |
| `max_steps` | The step limit that applied: the most requests the turn could send |
| `tool_calls` | Each call's `call_id`, `name`, `status` and, when not run, `reason` |
| `refusals` | Each refusal's `call_id`, `tool`, `decision` and `reason` |
| `session` | The session id |
| `provider` | `openai`, `anthropic`, the name of an endpoint in the user's settings, or `script` |
| `model` | The model id, or null for the script |
| `usage` | `input_tokens`, `output_tokens`, `total_tokens`, `cached_tokens` (read from the cache), `cache_write_tokens`, `reasoning_tokens` and, once the provider billed any, `web_searches`, summed over this turn's replies that reported usage, summary requests included. Input includes the cache reads and writes, and output the reasoning. A count no reply reported is null. The whole field is null when no reply reported usage, and for the script |
| `cost` | This turn's [estimated cost](#model-registry-and-usage): `usd`, a number of US dollars, and `source`, `estimate`. Null for the script and when any reply's cost is unknown: the reply reported no usage or left out a count its price needs, or the model has no prices in the registry, as for an endpoint's model |
| `session_usage` | As `usage`, over every reply the session has recorded, this turn's included |
| `session_cost` | As `cost`, over the same replies |
| `context` | How much of the model's context window the context fills when the turn ends: `tokens`, the latest reply's reported input and output, not the turn's sum, or an estimate; `window`, the model's context window, or null when it is unknown; `percent`, the whole percentage of the window used, rounded down, or null without a window; and `estimated`, true before any reply, after a reply that reported no usage or once tool results follow the latest count. Null for the script |
| `reasoning` | The [reasoning level](#reasoning-levels): `requested`, the level the flag or setting asked for, or null for the model's own; `level`, the level requests carried, or else the model's default where the registry records it, or null; and `levels`, the levels the model has, empty for a model without any, or null where they are unknown, as for the script |

Events are written as they happen. Once the turn has stopped, its last
events and the result are written together within one second, and a
line that Ctrl+C cut short is finished, never repeated.

The [command tests](../apps/cli/tests/cli.rs) run the built executable in a
private folder per test, with `AXIO_DIR` inside it, against the
fixtures: a task that reads, edits, runs a command and summarises under
rules that allow it, with each call's row on stderr as text and none
with `--json`, a failed read and command with the end of their output
below their rows, the same task refused by the defaults, chained and
denied commands, a read outside the workspace and a write into `.git`,
the step limit with its default, setting, flag and refused values, a
closed stdout, a terminal on stdin, invalid variables
and, on Unix, Ctrl+C during a command whose background child must be
gone afterwards, and SIGKILL during one, whose group must end within 3
seconds. The [resume tests](../apps/cli/tests/cli/resume.rs) continue the
latest session of a folder and check the continued request, name
sessions by id, prefix and path, refuse an ambiguous prefix and a
chosen id in use, leave a newer-format log unchanged and, on Unix, kill
a run with SIGKILL while its command increments a counter, wait for
the watcher to end the command's group, then continue it: the counter
stays at 1 and the call is recorded as interrupted. They also continue
a session whose file the model read, editing it without another read
and, once someone else changed it, refusing the next edit as stale, and
continue a log written before files were recorded, whose edit still
needs a read. The [first usable fixture](../apps/cli/tests/cli/scenario.rs) runs
a whole task against the loopback Responses server on every platform.
In a synthetic repository the model searches for a bug, reads the code
and its tests, explains the bug and edits it; Axio is killed while the
tests run, the watcher ends them on Unix, and the task is continued
with `--continue`; the model reads the test failure, corrects its fix
without reading the code again, sees the tests pass and summarises. The
fixture checks every request, the events, the files and the session
log, that each edit lands once and the interrupted run is never run
again, and that no process, lock or temporary file is left. Other
command tests run the Responses provider against the runtime's loopback
test server, which replays the codec's
[fixtures](../crates/axio-openai/tests/fixtures), with a synthetic key:
an edit under approval rules across three requests, the model and usage
in the result, the session log of the turn, a missing key, an invalid
model or endpoint, replies with status 401, a used-up quota's 429, a
500 that blames the request and 501 and, on Unix, Ctrl+C during a
streaming reply. The [retry tests](../apps/cli/tests/cli/retry.rs) send a
rate-limited request again and check its stderr line, its
`step.retrying` event and a session log and usage that count the turn
once; send a request again after a 500, a gateway's 502 and an empty
504; send a request again after two tool calls without running either
again; run out of attempts against the
Messages provider; send a rejected request once; and, on Unix, end a
30-second wait with Ctrl+C. They check that the key reaches only
the authorization header. The Messages provider's command tests replay
its [fixtures](../crates/axio-anthropic/tests/fixtures) the same way:
the edit with a model chosen by flag and by variable, summed usage, a
key from the other provider that is never sent, missing keys, invalid
models and endpoints, and replies with status 401, 402 and a 500 that
blames the request. The
[usage tests](../apps/cli/tests/cli/usage.rs) price the Responses edit task and
an Anthropic edit with cache writes from a
[test catalogue](../apps/cli/tests/fixtures/models.json), with one reply over a
tier, and compare each `step.usage`, the result, the session's `usage`
records and the stderr line with costs worked out by hand, then
continue the session and check its total. They check that a model
without prices and one the catalogue does not know report their usage
with a null cost, and that help, version and a scripted run succeed
with a missing or newer-format catalogue named, while a model run
refuses it before sending anything. Every
command test removes every built-in provider's key, `AXIO_MODEL`, the
three endpoint variables and `AXIO_DEV_MODELS` from the child's environment,
so a developer's own key is never used. [Core's tests](../crates/axio-core/src/tests/permission.rs)
cover rule precedence, defaults, path patterns, chains and syntax that
rules cannot check.

## Interruption

The first terminal result recorded under the turn mutex wins. Cancellation
is sticky and repeatable. The wait checks the same state before sleeping
and after each wake. Completion requires the provider to finish and all
admitted output to succeed. A failed write or flush ends delivery even if
a provider tries to continue.

Input rejection competes for the same result. A winning input error
keeps its exit code (1 for a read failure, 2 for invalid input). A winning
interrupt returns 130. A broken response pipe that wins first returns 1
quietly. Bytes accepted by the OS cannot be recalled.

The process-wide `ctrlc` dispatcher holds only a weak reference to the
turn. Before registration, Ctrl+C has native behavior. On Unix, a process
that starts with SIGINT ignored, as a script's background job does,
registers nothing and keeps ignoring it. Desktop gives its engine the
default SIGINT, so Stop works however the app was started. A weak observation
token lets the caller register one wake at a time. Registration and the
stop check share the outcome mutex. Cancellation takes the wake and
releases the mutex before calling it. Each guard owns its own callback.
Dropping an older guard cannot remove its replacement.

[Stdio](../apps/cli/src/stdio.rs) stays on the calling thread. Each transfer has
a fresh target. The dispatcher retries only after cancellation, covering
the gap between registration and syscall entry. A second, operation-local
mutex serializes each attempt with disarm, including during unwinding.
Once disarmed, even a late callback cannot signal the next operation.
Short writes and retries have to pass admission again. The sink reports
success only for a complete fragment. A failed fragment may already have
visible bytes and must never be replayed. Unbuffered writes leave nothing
to flush at shutdown.

- [Unix](../apps/cli/src/stdio/unix.rs) uses thread-directed SIGURG without syscall
  restart. Readiness alone can be lost to another reader or writer. A
  scoped guard restores the previous disposition and thread signal mask.
  An existing custom SIGURG handler prevents setup. An inherited
  nonblocking descriptor waits in poll on EAGAIN. Readiness returns to
  the cancellation or diagnostic deadline check before another syscall
  can transfer bytes. Descriptor flags and terminal modes stay unchanged.
- [Windows](../apps/cli/src/stdio/windows.rs) holds a real handle to the issuing
  thread and calls CancelSynchronousIo. Each console read returns to
  the stop check on an aborted operation. The CLI preserves console modes,
  split UTF-16 pairs and Ctrl+Z input. Console output tracks progress in
  UTF-16 units. Each retry checks cancellation or the diagnostic deadline
  before sending the remaining units, even after half a surrogate pair.
  It rejects redirected handles it cannot verify as synchronous before
  transferring data.

Diagnostics have an independent 100 ms budget. A scoped timer requests
cancellation at the deadline and joins before return. No second Ctrl+C
is required. This bounds the attempt on supported pipes. Scheduling and
kernel completion can add time. Uninterruptible devices, drivers and
filesystem stalls have no hard exit guarantee. No I/O worker is detached.
Transport cancellation before headers and during partial frames remains
future work.

## Live checks

[`scripts/live.py`](../scripts/live.py), which `just live` runs, checks
Axio against real providers within the limits of
[decision 18](decisions.md#18--live-check-budget): the paid providers
within its monthly cap, and OpenCode Go in tokens and within its
subscription's usage. Its tasks are synthetic, apart from the past-fixes
task, whose input is Axio's own public history under
[decision 28](decisions.md#28--stage-07-acceptance-and-the-unsigned-alpha).
It is a maintainer
tool outside the shipped executable, written in Python with only the
standard library, and it drives the built `axio ask --json` as any other
caller would. [CONTRIBUTING](../CONTRIBUTING.md#live-checks) says how to
run it.

**The edit task.** The default. Each paid provider's run starts `axio ask` in a new temporary
folder holding `notes.txt`, which says `one`. The prompt asks the model
to read it with `read_file` and change it to `two` with `edit_file`, and
`--allow edit_file:notes.txt` allows only that edit. The run passes when
the turn completes, a tool call ran and the file says `two`. Axio's home,
configuration and data folders, `AXIO_DIR` among them, point inside the
run's folder, so no settings, instruction files, sessions or trust
decisions of the user's are read or written, and the folder is removed
afterwards. Axio inherits only a few system variables and one key: its
provider's own, or `AXIO_DEV_KEY` alone for a development endpoint.

**The bound.** Axio has no cost budget of its own yet
([RUN-049](capabilities/runtime.md#run-049--run-budgets-for-tokens-cost-and-time)),
so the check enforces one from outside. Each request Axio sends asks for
at most 32,768 output tokens, since the check chooses no
[reasoning level](#reasoning-levels) and its private settings choose
none, and a summary request never asks for more. A model accepts no
more input than its
catalogue entry's `max_input`, or else its `context_window`. One request
therefore costs at most W: that input at the dearest input, cache read
or cache write rate of any price tier, plus the output limit, or the
model's `max_output` if smaller, at the dearest output rate. A model
whose entry lacks input and output prices or a context window has no
bound, and the check refuses it. The check reads each `step.usage` and
`step.retrying` event as it arrives and stops Axio once its requests'
costs reach the run's allowance A: each reply at its estimated cost,
and each attempt Axio sends again that may have been billed at W. Axio
writes a reply's `step.usage`, and a failed attempt's `step.retrying`,
before it sends the next request, so when the check stops it, at most
one more request is on its way. That includes an
[automatic compaction](#instructions-and-compaction)'s summary request,
whose `step.usage`, with purpose `compaction`, comes before the request
it shortens and counts like any reply, and whose attempts sent again
count like any others. A run therefore costs less than
A + 2W, for what it spent before the request that reached A, that
request and the one after it, however many requests the turn sends or
sends again. This holds while the check handles
an event faster than a model can reply, which takes at least a network
round trip. With the defaults, A is US$0.05 and the larger W, for
`claude-haiku-5-5`, is about US$0.71, most of it the input bound of a
million tokens, far more than the task sends. The record keeps each
run's estimated cost, not its bound. The check refuses to start when the
sum of its runs' worst cases is more than the month has left.

**Settling.** A reply whose cost Axio could not estimate counts as W. A
failed attempt reports no usage either, so each one Axio sent again
counts as W unless it certainly cost nothing: its `step.retrying` says
it was never sent, or names an error status, which providers do not
bill. The check names how many it counted. A reply that broke off and was
discarded counts the same way, and a tool call it had completed never
ran, so the check leaves it out of the run's calls and commands. A run that may have been
cut off mid-reply counts one more W, since a cut-off reply reports no
usage: one the check stopped, one that ended
without a `result` event, and one whose result stopped for a provider
failure or an interruption. A compaction whose summary request failed
also counts W, toward the allowance as well: that request reports no
usage, and the turn goes on without it, so nothing else would count it.
An interrupted one ends the turn, which counts it as cut off. A run that never started its turn sent no
request and costs nothing. Besides the allowance, the check stops a run
after ten minutes and on Ctrl+C.

**The first-usable task.** `--task first-usable` runs the
[Stage 07](roadmap.md#07--first-usable) task on OpenCode Go with
`deepseek-v4.1-flash`. The check writes an invented Python project, a
small lending library, into a new temporary folder. Four of its nine
tests fail because a date helper in another module counts one day too
many, and no test calls that helper directly. A one-off script outside
the package counts the same way on purpose, and other modules are
unrelated. The tests use only `unittest`, so the project needs nothing
but Python 3 on any platform. `axio ask` runs in the project with
`--allow edit_file` and `--allow "shell:python3 -m unittest"`
(`python` on Windows). That rule has no wildcard, so that exact command
alone runs, and headless approval refuses every other one. Axio writes
a call's `item.started` before the command starts, so when a shell
call's command matches, the check stops Axio as it stops any run and
continues the session with `axio ask --continue` in the same folder and
`AXIO_DIR`. A `sitecustomize.py` that only the first process's
`PYTHONPATH` names holds its first test run, so the stop always comes
while the tests run. Once the continued turn completes, the check
judges the result itself. The run passes only when the project's tests
pass in the check's own run, every file the fix does not need is
byte-identical, with the tests and the look-alike script among them,
and no file was added or removed. The continued run must continue the
stopped session, with the stopped session's log as a byte-for-byte
prefix of its own, no test command may outlive Axio's stop by 20
seconds, and nothing outside the project may change, Axio's sessions
and blobs apart, with a sentinel file beside the project and one in
`AXIO_DIR`. Otherwise it fails and names each reason. A model that never
runs the tests fails when its turn ends, with nothing continued. Each
process has the ten-minute limit, and the check's own test run two
minutes.

**The token bound.** OpenCode Go is a subscription with no per-token
price, so the first-usable run is bounded in tokens and by the
subscription's own limits, and is never charged to the cap. The run's
private settings set the model's `compaction.thresholds` to 128,000
tokens, so Axio compacts before a request whose estimated context would
pass it, and the check stops Axio once a compaction leaves the context
over that limit or fails. Each OpenCode Go request asks for at most
32,768 output tokens, Axio's usual limit, which no reasoning level
raises, since the check chooses none and Go records none. One request
therefore uses at
most R = 160,768 tokens. Each reply counts its reported input and
output tokens, or R when it reports none, and replies and attempts sent
again count toward the token allowance T, 500,000 unless
`--token-allowance` sets another, as they do toward A. Both processes
count toward the one allowance. The stop during the tests may cut off
one more reply, which counts R in the record but not toward T, or the
continued run could never start. The run therefore uses less than
T + 3R: 982,304 tokens with the defaults, which the dry run prints.
Before Axio starts, the check reads the subscription's usage from
`https://opencode.ai/inference/go/v1/usage` with the key, and with no
proxy or redirect, so the key goes only there. It prints the rolling
5-hour, weekly and monthly percentages, and refuses to start when a
window is rate-limited, the rolling window is at or above 80%, or
`--usage-threshold`, or the usage cannot be read. It reads the usage
again when the run ends. A dry run reads none.

**The past-fixes task.** `--task past-fixes` gives Axio bugs that were
fixed on `main`, on the same model, key and usage checks. Its table,
[`scripts/past_fixes.json`](../scripts/past_fixes.json), names each fix
by its commit and pull request, with a bug report written by hand from
what a user saw, which names no function the fix changed and quotes no
diff, the fix's test files, the regression tests to judge by, a
`cargo test --locked` command that runs them and a warm-up build
command. An entry qualifies only when its regression tests fail at the
fix's parent with the fix's test files alone and pass at the fix, on
Linux and macOS, in one focused command that takes minutes after a warm
build. Its test files are every file under the root `tests` folder the
fix changed, so no test at the parent still asserts the behaviour the
report calls a bug, and they must compile there, since the command
builds the whole test target. Unit tests inside `src` and other crates'
tests stay out: they call code the fix added, and the command does not
run them. The table refuses an entry without every field, with a
shortened commit, a test file outside `tests`, `benches`, `fixtures` or
a `tests.rs`, or a command that is not plain `cargo test --locked`
words. For each fix, the check reads the parent from the checkout's
Git history, refusing to start when a commit is missing, and writes
`git archive`'s output for the parent into a new temporary folder, so
the project has no `.git`, no history and no later commit. It adds the
fix's versions of its test files and nothing else, then runs the
warm-up build before Axio starts. Both the build and Axio use the
maintainer's `CARGO_HOME` and `RUSTUP_HOME`, offline, with
`CARGO_TARGET_DIR` and the home, configuration, data and Axio folders
inside the run's folder, and a `PATH` without the checkout. The check
refuses a temporary folder inside a Git repository, which Axio would
describe to the model. `axio ask` runs with `--allow edit_file`,
`--allow write_file` and `--allow "shell:<command>"`, the exact test
command, so headless approval refuses every other command and reads
outside the project. `write_file` lets a fix add a source file, as some
of the original fixes did. The prompt gives the bug report and the
command, says Axio can edit files and add a Rust source file, and asks
for a change to Rust source alone, since the project's own instructions
ask a change to update its documents too. Once the turn ends, the check runs the
test command itself. The fix passes only when each regression test
passes in that run, the fix's test files are byte-identical, no other
test file changed or was added, every other change, addition or
removal is of a Rust file outside the tests, and nothing outside the project changed, Axio's sessions,
blobs and the build folder apart, with a sentinel file beside the
project and one in `AXIO_DIR`. Otherwise it fails and names each
reason. A build or test run that fails, or passes its limit, fails the
fix with the build's last error, and a failed build starts no Axio.
Each fix runs once, with no stop and continuation. The task runs on
Linux and macOS only.

**Past fixes' bounds.** Each fix has its own token allowance T in the
table, sized from the code the fix needs reading, and
`--token-allowance` replaces every one. Its run uses less than T + 2R,
and the dry run prints each fix's figure and their sum. The check reads
the usage before the first fix and after each one, and stops before the
next when a window is rate-limited, the rolling window reaches the
threshold or the usage cannot be read.

**Past fixes on a paid provider.** `--provider anthropic` runs the same
fixes on Anthropic, on `claude-haiku-5-5` unless `--anthropic-model`
names another, and `--provider openai` on OpenAI, on `gpt-5.4-nano`
unless `--openai-model` names another, to tell what a model cannot do
from what Axio cannot. One provider runs at a time. These runs are
charged to the cap with the edit task's dollar bound, take only that
provider's key and read no OpenCode Go usage. A request's
worst case W would otherwise be the model's whole window, a million
tokens and about US$0.71 for `claude-haiku-5-5`, so the run's settings
give the model the same 128,000-token compaction threshold as on
OpenCode Go, and the check stops Axio once a compaction leaves the
context over it or fails, as it does there. W is then 128,000 input
tokens at the dearest input, cache read or cache write rate of any
tier, which for `claude-haiku-5-5` is the long-context tier's above
100,000 tokens, plus 32,768 output tokens at the dearest output rate:
US$0.1620. A model whose window is no larger keeps its own threshold
and its window bounds W. Each fix's allowance A is US$1.00 unless
`--allowance` sets another: even at the dearest input rate that is
about 1.6 million tokens, the size of the OpenCode Go allowances, and
four fixes' worst cases, A + 2W each, total US$5.30, which fits the cap
with room for the edit task. The dry run prints each fix's bound, the
total and the month's spending. The check refuses to start when the
total is more than the month has left, and checks each fix's bound
again before it starts. Each fix's entry has `cost_usd`,
`worst_case_usd` and `estimated_usd` in place of the token fields and
usage, and the summary has a `cost_usd` of 0, since the fixes' entries
carry the cost, and their sum in `counted_usd`. Builds stop after 20 minutes,
test runs after 15 and Axio's run after 30, each command in a session
of its own, which is killed whole at its limit or on Ctrl+C. SIGTERM
and SIGHUP stop the check as Ctrl+C does, so the run's folder,
including its build output, is removed on every exit short of the
check being killed.

**Verifying the table.** `--verify-tasks` runs no model and reads no
key or record. For each fix it exports the parent with the fix's test
files and the fix itself into folders of their own, each with its own
build folder, since `git archive` dates every file at its commit and a
shared one would leave the fix's build looking fresh. It checks that
the fix changed its test files and some Rust source, that each
regression test fails at the parent and passes at the fix, that the
test command changes neither project, and that the report names none
of the fix's changed source files or code-like identifiers, those with
an underscore, a `::` path or an inner capital, from the fix's changed
lines. It prints each side's build and test time. A maintainer runs it
after editing the table; CI does not, since it builds Axio twice per
fix.

**The record.** A JSON file, `{"format": 2, "runs": [...]}`, private to
its owner. Each run has its start `time` in UTC, `task`, `provider`,
`model`, `commit`, which is the checkout's, ending `-dirty` when tracked
files had changed, `axio_version`, as `axio --version` prints it, and
`axio_commit`, the commit a stamped build names, which `just live`
stamps as `just build` does. It also has `outcome` and `reason`, and
`turns`, `replies`, `tool_calls`, `input_tokens`, `output_tokens` and
`cached_tokens`. An edit run has `cost_usd` and `worst_case_usd` in US
dollars, rounded up to six places, and `estimated_usd`, the sum of
Axio's estimates. A first-usable run has `billing: "subscription"` and
a null `cost_usd`, since the subscription covers it, `worst_case_tokens`
and `counted_tokens`, and `usage_before` and `usage_after`, each
window's percent and status, or null when the usage could not be read
after the run. A past fix's run has the same fields, with `fix`,
`fix_commit` and `pull_request`, each regression test's result in
`tests` and the paths it changed in the project in `changed`. A fix that does not
pass also has `transcript`, the path of Axio's events from its run, with
its last lines on stderr and any key redacted. The file is in
`live-transcripts` beside the record, created readable only by its
owner, since the run's own folder is removed when the fix ends. After the
fixes, the check appends one entry with `summary: true`, the fixes it
was given, how many `passed` of the `total` and the tokens they
counted. A run is appended as `provisional`
at its worst case before Axio starts, then settled as `passed`,
`failed`, `stopped` or `interrupted` at its cost, so a crash leaves it
counted at its worst case. The month's spending is the sum over runs
that started in the current calendar month (UTC), apart from runs a
subscription covers. The check reads format 1 and writes format 2.
Each write replaces
the whole file with a new one, written in the same folder and created
readable by its owner only, and a lock beside the record keeps a second
check from spending the same budget; the system releases it when the
check exits, even by crashing. A record the check cannot read, or one in
a newer format, stops it, since the month's spending would be unknown.

**Development endpoints.** With `AXIO_DEV_OPENAI_ENDPOINT`,
`AXIO_DEV_ANTHROPIC_ENDPOINT` or `AXIO_DEV_OPENCODE_GO_ENDPOINT` set,
that provider's run goes to the endpoint with `AXIO_DEV_KEY` and no
cloud key, priced from the catalogue in `AXIO_DEV_MODELS` when it is
set. The check then requires `AXIO_LIVE_RECORD`, so test runs never
enter a maintainer's record. An OpenCode Go run at a development
endpoint reads its usage from `AXIO_LIVE_TEST_USAGE_URL` with
`AXIO_DEV_KEY`, and the check refuses that variable without one, so
`OPENCODE_GO_API_KEY` never goes anywhere but OpenCode Go.

The [tests](../scripts/test_live.py) run offline. A fake `axio` plays
scripted events to cover the bound, the refusal over budget, the month's
rollover, a model without prices, a run stopped at its allowance or time
limit, attempts sent again that count at W or at nothing and one that
reaches the allowance, the record before Axio starts and after the check
is killed, the lock, and the keys each run receives and the output never
shows. The built `axio` then runs the task against loopback servers that
replay the [Responses](#offline-responses-codec) and
[Messages](#offline-messages-codec) fixtures as development endpoints,
once to completion at the costs worked out by hand, once stopped at its
allowance, and once with a first request that is read and dropped
unanswered, sent again and counted at W. With a task file long enough
to pass the compaction threshold of the test catalogue's model, it
compacts before its second request and the record counts the summary
request; a failed summary request counts at W while the task goes on;
a summary request read and dropped unanswered is sent again and counted
at W; and a summary that reaches the allowance stops the run. The fake
`axio` also checks that a summary's usage counts once, that an
interrupted compaction counts once, and that a summary request sent
again counts at W with its compaction, whether that replies, fails or
is stopped at the allowance. For the first-usable task, the fake covers
the token bound and an allowance counted across both processes, the
stop on the test command alone, the continuation's arguments and
environment, a continuation that loses the stopped session or has none
to continue, the stop after a compaction left the context over its
limit, the time limit, the usage recorded before and after, and each
refusal: a rate-limited window, rolling usage at the threshold, usage
that cannot be read, a redirect included, and the other task's options.
The built `axio` then runs it against a loopback server that plays the
model over Chat Completions and serves the usage, through the stop
during the tests and the continuation to a pass, and to a failure when
the tests still fail, a test or the look-alike script changed, the fix
wrote beside the project and into Axio's folder, or the model never ran
the tests. For the past-fixes task, a tiny invented Rust crate in a
temporary Git repository stands in for Axio's source, with a parent, a
fix that adds a regression test and a later commit. The fake `axio`
covers the dry run's figures, a pass, each fix's own allowance, the
time limit, the usage refusal before the first fix and between fixes,
a build that fails or passes its limit starting no Axio, a missing
commit, a temporary folder inside a repository, a missing key, a
malformed table and the other tasks' options, and a command past its
limit is killed with the processes it started. It also checks that the
project Axio sees is the parent with the fix's tests and no Git
history or later file, and that the run's folder is gone afterwards.
`--verify-tasks` holds for the stand-in and names each reason it
would not. On Anthropic, the fake covers the dry run's dollar figures
and the month's spending, a pass recorded at its cost with only
`ANTHROPIC_API_KEY` and no usage read, a fix stopped at its allowance,
a compaction left over the context limit and the refusal over the cap.
The built `axio`, against a scripted loopback model, fixes
the stand-in and passes, over Messages at its estimated cost too, and fails when the regression test still
fails, a test changed, a file outside the source changed or a write
landed outside the project. The real table's entries are checked for
their fields, bug reports that name no test, commit or pull request,
and, where the checkout has `main`'s history, commits it holds and
reports that name no changed code. CI runs them on all three platforms
after the workspace tests; the test killed by a signal and the
past-fixes tests run on Unix only.

## Verification

[Core tests](../crates/axio-core/src/tests.rs) exercise competing outcomes,
waits, blocked delivery and state release. The [interrupt fixture](../apps/cli/src/interrupt.rs)
runs the CLI adapter in an isolated test child, observes a fragment without
a newline and interrupts a provider with no deadline. Windows uses a
separate console. [Command tests](../apps/cli/tests/cli.rs) exercise the built binary.

[Stdio fixtures](../apps/cli/src/interrupt/stdio.rs) run `axio ask` with the
scripted provider in an isolated test child, keep stdin open and the output
pipes full. `axio ask` refuses a terminal on stdin, so the terminal case
reads one through the same reader directly. They check exact input
progress, unchanged queued byte counts, a deliberately missed wake,
terminal modes and the original diagnostic or exit code. Unix checks readiness and descriptor flags. Windows checks
pending I/O and verifies the console has only the fixture process before
sending Ctrl+C. A watchdog kill fails the test.

## Public documentation

The [public content contract](public-docs.md) defines what consumers
may import at an exact source revision. Runtime parsers, command
registries and synthetic tests own the behaviour. Rendering and
deployment are independent of the executable and release workflow.
