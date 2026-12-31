# Agent turns in Desktop

For the protocol drivers, see [turns of other agents](../other-agents.md#turns-of-other-agents).

For each confirmed agent turn the [agent adapter](../../../apps/desktop/src/agent.rs) starts the bundled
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
[engine](../../../crates/axio-runtime/src/runs.rs) refuses a folder of another
format and one that was used before, and on macOS and Linux one that
others can open. It then holds `lock` for as long as it lives. The system
releases a lock however its process ends, so a turn that died never looks
alive. Desktop [reads the record](../../../apps/desktop/src/agent/run/record.rs) from its
start, whether or not this app started the turn, and ignores a last line
that was never finished. It deletes the folder once it has read the
result and no other window is reading it.

Only a lock that was free, in a file an engine had written to, says that a
turn has ended. An error while opening or trying the lock says nothing. The
turn then counts neither as ended nor as never sent, its folder stays, and
Desktop looks again. An error that goes away changes nothing. If it stays
for 3.5 seconds after the user stops Axio's own turn, or 7 seconds for
another agent, Desktop lets go of the turn, says that it may still be
working and leaves the folder for the next launch. Quitting waits no
longer than that either.

A turn does not need the app that started it. [Closing the
window](../../../apps/desktop/src/closing.rs) asks whether to keep the turns at work
going, stop them or cancel. It names up to eight and counts the rest. The
answer covers only the turns it counted. One that ends before the answer
keeps its folder for the next launch, unless the window stays open and
shows its result. Keeping them writes `keep` in
each turn's folder, or in none of them if one cannot be written, and the
window then stays open. If the system ends the app without a chance to
ask, the app tells its turns to stop. After a crash or a forced quit they
carry on, but nobody chose that, so none of them changes anything by
itself. A turn of another agent that works without asking
[ends](../other-agents.md#turns-of-other-agents) then. On Windows the tests and the [window
trial](../../../apps/desktop/tests/window/agents.rs)
cover this, but nobody has tried it by hand. A turn started inside a job
that ends its children would end with the app, a log-out may end it
without a result, and nothing checks who else can open its folder.

The next launch [finds each turn](../../../apps/desktop/src/meanwhile.rs) that no
window follows, reads it from the start and lists it in Activity with how
it ended or what it waits for. A turn returns to its chat, or opens its
project when chosen. The earlier messages load once its engine has let go
of the session. The [saved page](chats.md#saved-pages-and-turns-that-came-back)
leaves out a turn that the window shows whole. A folder from another version can
be named and stopped but not answered. A window that follows a turn makes
a damaged `desktop` file again. If two apps do that at once, only the
later file keeps the name, so the engine sees only that app. A folder in
the file's place is moved aside and goes with the turn. A turn's folder
that still cannot be followed stays for a week, and for as long as its
engine works or its lock cannot be checked.

[`axio runs`](../../../apps/cli/src/runs.rs) lists the turns that have not ended, oldest
first. A turn is `starting` for up to a minute after Desktop sent it,
`working` while its engine holds `lock`, `waiting` when the last question
in its record has no answer file, and `stopping` once `stop` is there. It
is `unknown` while its lock cannot be checked, whatever else is true of it.
The time of a waiting turn is when its record last grew. `--json` writes
one object per line with `id`, `state`, `doing` (`model`, `tool`, `question`,
`retry`, `compaction` or `end`), `tool` (one of Axio's own tools or
`null`), `project`, `started` and `waiting_since` (RFC 3339, UTC, or
`null`). A [turn of another agent](../other-agents.md#turns-of-other-agents) also has
`agent`, its name. Its `tool` is the kind of a step, its `doing` can be
`start` or `background`, and its `waiting_since` is `null` once more was
written after the question. The command prints no prompt, reply, command or
file name, and escapes control and direction characters in `project` and
`agent`. A turn from another version or with a damaged `about` has no
`doing`, and neither has an `unknown` one. `axio runs stop ID` writes `stop`
and waits up to 10 seconds for the lock. It exits 1 if the turn still works
then or cannot be checked, or had already ended, and 2 for an empty ID. The
command cannot answer a question or write `keep`.

The [desktop coordinator](../../../apps/desktop/src/work/turn.rs) checks the selected
project, chat, session and requested mode before starting a turn. Two
read-only turns can share a project in separate chats. A turn that can
request changes runs alone in that project until its child exits.
Status counts individual turns. Voice navigation requires the current
turn or a single unambiguous running chat in the selected project.

The engine holds the same rule across windows. Before it sends anything it
[locks the folder](../../../crates/axio-io/src/folders.rs) it works in, by
its real path, with a file in `folders` in the data folder. A turn that may
change files holds the lock alone, and so does every turn of another agent.
Axio's own turns that only read share it. If
another turn has the folder, the new one says so in `errors`, exits 2 and
sends nothing. The lock outlasts a crash of the engine until the
[watcher](../tools.md#process-door-and-shell-tool) has ended its commands. It covers one folder,
not the ones inside or around it, and only turns that Desktop starts: a
command in a terminal is the user's own hand.

A turn that can change something [asks first](../../../apps/cli/src/ask/desktop.rs).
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

A window that stops a turn can miss what another one answered just before.
So it puts the open question aside and looks for an answer once the engine
is gone. After a yes, or an answer it cannot read, the action's outcome is
unknown. What the engine reported about the action counts more.

The reply contains the
current integer `request` and boolean `allow`. A refusal can also carry
a `note`, one visible line of at most 1,024 UTF-8 bytes.
Duplicate keys, additional fields, stale numbers and notes on approvals
stop the turn. Desktop screens the note for likely credentials and asks
for confirmation, then checks the same run, request and input again.
The model receives the instruction in the refused tool result. Session
history and full exports can include it. The diagnostic, refusal event
and final refusal summary give only the decision. Both sides
[check the text](../../../crates/axio-protocol/src/review_text.rs) for invisible formatting
controls, fillers and variation selectors in paths, diffs and commands.
The adapter checks the active run, open review and editor state. An
approval counts only for a request that has been on screen for at least
700 milliseconds, either whole [above its
button](../../../apps/desktop/src/question.rs) or open in the full view. Above the
button goes a command of up to six rows, or a change of up to twelve lines
that fit without wrapping, in printable ASCII only. A command there also
has no two spaces in a row and no `;`, `&`, `|`, backtick, `$(`, `<(` or
`>(`, not even in quotes. The full view says which of these it was. Any
other command asks a second time after the full view, and so does a change
shown only in part. The time starts again when the request, its text or
folder changes, when the window was not in front and when the text or a
button is drawn in another place or size, in whole pixels. A press of the
mouse or a key counts from when it went down, and only if the time had
passed by then and has not started again since. A press of the mouse
belongs to the control it went down on, and answers only once. A key that
goes down or comes up ends it, and a key that is down together with such a
press is no answer either. Any press of the mouse, wherever it goes down, ends a
key that was down before it, because some buttons leave the keyboard on an
answer. The same key then chooses no row in Commands. A press on a control that
answers, but is no answer when it goes down, gives the keyboard to the
conversation. The next key is often meant for the answer. On the button it could
give it later, and where the keyboard was it could send a draft or run a
command. The buttons are dimmed until the time has passed, but the time decides,
not how they were drawn last. `Press` in
[press.rs](../../../apps/desktop/src/question/press.rs) is the one place
that knows when and where it went down, also for questions with choices
and for Axio's own. The first Space or Return after coming back answers
nothing, unless that key came up in the window first or another one shows
that it is new, such as a letter or Tab. X11 does not mark a key that was
held since another window. The other systems do, so there that ends after
three seconds. X11 also has one name for Return and the number pad's Enter.
If both were down, the one that is left can pass for a new press, so none
answers for 0.7 seconds after the second went down. With a repeat delay of
0.7 seconds or more, the first repeat after that still can. Each request
has a button of its own that takes no press before its time has passed, so a
press that began earlier ends nowhere, and a held key does not count. The CLI
checks the rules before asking and rechecks the path and file snapshot
before applying. A denial stands, even in review mode. Closure or an
invalid answer stops the run. Commands have the user's permissions,
including access outside the project. Normal headless invocations keep
their existing stdin and refusal behaviour.

A user can allow a command in one chat. The [chat](../../../apps/desktop/src/agent.rs)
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
[conversation](../../../apps/desktop/src/transcript.rs) merges both lists by id, and
keeps doing so once the result arrives. Folding is state of the steps,
set only while the view follows the end, and only the user's own click
opens or closes a line. Only scrolling or a selection ends following. A
change in the view's size does not, and otherwise keeps the top row.

In every turn the engine says again which files changed since its last
edit and which instruction files it follows. Desktop
[compares both](../../../apps/desktop/src/agent/news.rs) with what the turn before
said and shows only the difference, so a chat that was opened again says
it once more. It compares instruction files by name and by what is missing
of them, not by their text. A file that the turn wrote counts as unchanged
again. Only the newest turn holds what the next one compares with. These
lines come before the turn's first words, and what a summary did stands
after the last item before it, so none of them moves text.

Every question that Axio asks goes through `ask` in
[decision.rs](../../../apps/desktop/src/decision.rs), and a test there finds one
that does not. It is drawn in the window on every system and starts on the
button that does nothing, because a system's dialog can start on another
one. Its answers carry what they mean, so a list that varies cannot shift
them. While one is open, no other opens, the window does not close, and an
approval under it has to be read anew. Only file panels are the system's.

A screen reader still lists what such a question covers. GPUI turns a press of
it into a click in the middle of that control, whatever is drawn there. So an
answer takes the click of a screen reader only if `reader_missed` in
[reader.rs](../../../apps/desktop/src/question/press/reader.rs) finds that the
answer itself was pressed. The sign is no matter of time: GPUI sends the two
events of such a click in one update of the app, and hands over each event of a
real mouse in an update of its own. A trial that answers a question by mouse
therefore sends them in two. GPUI gives a button the keyboard when the mouse
goes down on it, so `reader_missed` also puts it back where it was. Otherwise
the next Tab could go to an answer that nobody chose.

The `--json` stream carries tool output as the model gets it, so Desktop
masks it on arrival and keeps nothing else. Both share the judgement of
known tokens and private keys in [token.rs](../../../crates/axio-protocol/src/token.rs).
[Desktop's rules](../../../apps/desktop/src/agent/redact.rs) also hide every other
long value and then except paths, commits and test names. They first
remove whole terminal sequences, which could split a name, and run on the
whole output, before the chat leaves out its middle.

A saved review turn with file edits can return a digest of the complete
committed session log. Desktop keeps it with the run in memory. Its
[turn review](../../../apps/desktop/src/turn_files.rs) sends the session ID and
digest to the bundled [engine](../../../apps/cli/src/ask/turn_files.rs) on a private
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

A click on Stop ends the turn at once.
[Desktop](../../../apps/desktop/src/turns/stop.rs) notes since when Stop has
been offered for which turn. A click counts 700 ms later at the earliest,
because Stop takes the place of Send. Of several quick clicks one counts only if
the first was already on the Stop of the same turn in the same place. A click on
Send counts as long after the turn on screen is over, and Desktop says so if it
does not. Once one of several quick clicks was on Stop, also of a turn that is
stopping already, those after it press no button, answer no request and choose
no row of a list that takes its place. On an answer they also give the keyboard
to the conversation, as every press does that is none. A click that began before
another window came to the front no longer counts. The one that brings the
window back does. Its 700 ms run on behind another window, since the turn and
not the window decides what Stop would end. If another turn runs by then, that
click stops nothing. A click has the count of its own press. If the right button
goes down before the left one comes up, the system counts anew, and a click that
goes on from Stop would look like the first. A click leaves the keyboard where
it is. If that was on Stop itself, `leave_stop` takes it to the message box, or
to the window's own container if the chat is not on screen, and never to an open
file or the terminal.

Everything else asks first and then checks the turn ID again: the shortcut, the
menu, a key on the button, **Stop** in a conversation, a spoken request and a
turn whose folder is gone. What people press after the shortcut goes to that
question, which starts on the button that does nothing, so it cannot approve,
send or run something behind it.

A new press of the shortcut answers that one question with **Stop turn**, however
soon it comes. `Again` in [decision.rs](../../../apps/desktop/src/decision.rs) says
which press is new, and the question itself keeps what it needs for that. A repeat
that the system marks never is. On Windows and Linux the period or Ctrl also has
to come up after the question opened, and X11 has to leave 100 ms after that, since
it marks no repeat and can send a release right before each. macOS keeps the
release to itself while Command is down, but it marks every repeat, and the
question gets the key before the menu does. If another window was in front, or the
question was opened without the shortcut, the first press on Windows and Linux can
do nothing. The next one counts.

Each press of the period uses up the release before it, whatever else is held,
because X11 can send one such pair in two parts and the next ones without a
release. Axio measures the 100 ms when it handles the keys, not with the time of
X11. If a pair comes in two parts and Axio is stuck for more than 100 ms right
between them, the held key still counts as new.

Stop puts a file named `stop` in the turn's folder. The engine ends its commands, saves the
session and writes its result. It does the same if the folder is deleted,
since nobody could then answer or stop it. Desktop ends an engine it
started after 3.5 seconds for Axio's own turn or 7 seconds for
[another agent](../other-agents.md#turns-of-other-agents). Even when
Desktop is gone, a stuck engine ends itself 5 seconds after it sees
Stop. If the other agent has exited or was never started, or if its group
has been told to stop, the engine has up to 6.5 seconds from the same
Stop to finish cleanup and write the result. On macOS and Linux a
log-out interrupts the turn too.

A chat says **Stopping** or **Stopped** only if `stop` is in the folder or
Desktop has ended the engine itself. If the file cannot be written, Desktop
ends an engine that it started. It can do nothing to one from an earlier
window. The question and Stop then stay as they were, a line says that the
turn still runs, and the queue sends nothing after it. The same line comes
back if the file is gone and cannot be written again when the turn takes too
long to stop. A folder that cannot be read does not count as a stop there.
Each turn keeps [its own failure](../../../apps/desktop/src/work/unheard.rs)
until a stop or an answer gets through to it, also one from another window, or
it ends. The line is made from all of them. An answer that cannot be written
stops the turn, and that can fail too. After a stop that failed, only the user
answers, also in a turn that works without asking and for a command they
allowed in this chat. If nobody can tell whether the engine still runs, the
chat says that it may still be working. Closing the window stays open the
first time a stop cannot be passed on, also in that case. After that it
[offers to close anyway](../../../apps/desktop/src/closing.rs) and leaves the
turns that this question named at work. If another one cannot be stopped by
then, or its stop is gone and cannot be written again, Desktop asks again.
Whoever chose to stop a turn there holds back its queue, even if the turn
ended by itself before the answer, or ends later because Axio stayed open
before it told anybody. A log-out never waits for this.
