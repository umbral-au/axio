# Other agents

For the part of a turn that belongs to the window, see [Desktop](desktop/agent-turns.md).

[axio-agents](../../crates/axio-agents/src/lib.rs) drives other coding agents
that a person has installed, which are Claude Code and Codex so far. It has
one module for each agent's protocol. A driver turns the agent's lines and
the person's commands into messages for the agent and events in Axio's own
words. It does no I/O and starts nothing: the caller owns the process and
its pipes, files and time limits, and is a [mode of the
CLI](#turns-of-other-agents). The driver uses `serde_json`. Only its tests
use `axio-protocol`. Its docs list
what the caller must do. A driver allows
nothing by itself and never lifts an agent's limits. It answers a request
with exactly what was shown, for one action. A request that the agent did
not describe in full cannot be allowed by hand.

Axio asks Claude Code for user settings only and disables hooks in every
mode. An organisation's managed hooks can still run. In Read only, Axio
also asks Claude Code to skip the Git status snapshot and its built-in
Git instructions, and to disable shell commands embedded in custom
skills. Bundled and managed skills are exempt from that setting. These
requests do not sandbox the process.

A command allowed by the person's Codex rules or
by a project they trust in Codex runs without a question and outside the
sandbox. Codex therefore offers only Review actions and Work without asking.
The [driver tests](../../crates/axio-agents/src/tests.rs) run whole turns
from made-up lines and start no agent.

## Turns of other agents

A turn of another coding agent runs in `axio agent --desktop-run ID`, which
Desktop is to start in place of `axio --print`. It does not do so yet. The
agent is a separate program that the user installed and signed in to, never
a part of the engine. [This process](../../apps/cli/src/agent.rs) stands between it and
the window: it hands over the prompt, passes on questions and answers, and
writes the record and the session log. Its module docs define every event,
and [runs.rs](../../crates/axio-runtime/src/runs.rs) defines the folder.

The folder has `format` 2 and so has the chat's [log](sessions.md#record-format). An
Axio that knows only format 1 lists and shows such a chat but never goes on
with it, answers none of its questions and changes neither file. The chat
belongs to the agent's `id` for good. `axio ask --session`, `--continue`
and `/resume` refuse it and say whose it is, while listing, search, export,
renaming and deleting work as for any chat.

The process takes the turn's lock, opens the log and writes `turn.started`
before it looks for the agent. It then locks the project folder alone, finds
the [program](../../apps/cli/src/agent/program.rs) on the search path, passing over one
that the project brings along, and refuses it if it is not the one the user
agreed to. Listing and sending use the same search. Both skip empty and
relative entries. They skip the project, every enclosing repository up to
but excluding one that contains the home folder, and the main and linked
checkouts of those repositories unless one contains the home folder. Axio
also checks the worktree list in a bare repository or a separate Git
directory, and finds the main checkout of a submodule. A listed worktree
counts if its own `.git` leads back to the repository. Git keeps no note of
the main checkout of any other separate Git directory, so only its linked
ones are skipped there. When the opened folder is the home folder itself,
the person's own programs there are available. Axio checks each step of up
to 16 links and skips broken links. On Mac and Linux it tells folders apart
by what the system says they are, not only by their names. On Windows it
compares the paths that the system gives for them, without regard to the
case of the letters A to Z.

Volta, asdf and mise put a [launcher](../../apps/cli/src/agent/program/launcher.rs)
on the search path, which chooses a version by folder. Axio asks the
manager in the home folder with its own `which` command, checks the answer
as it checks any program, and starts the program itself. It does the same
for `node` if npm installed the agent, and starts Node with the agent's
script. On Windows Axio reads npm's batch file and starts what it names
without a shell. A turn asks at most two such questions of up to 10 seconds
each. It looks for a stop before each one and once more when the answer is
there. If the manager names no single program that Axio can use, such as
when the home folder has no default version, neither the list nor a turn
starts the launcher. Both name the command that sets a default. If the
manager did not answer in time, they say that instead. An agent that Volta
installed starts there with the Node that it was installed with. Axio does
not ask Volta which one that is. If such an agent needs Node, Axio refuses
it instead of guessing. A home folder inside the project is not used for
these questions. Any other program in a folder named `shims` looks like a
launcher and is refused, but one of Scoop's always starts the program that
the `.shim` file beside it names. Axio uses it if that file names one
program and both pass the checks of any program here. A script of the
person's own starts as it is, and Axio cannot tell which program it chooses.
The commands that the agent runs still go through the launchers.

Axio passes on the environment it was started with. What a terminal has
already loaded from a project then also reaches the manager, Node and the
agent. Axio itself loads nothing of that kind from the opened folder.

The version and sign-in status are asked in the home folder too, or in the
temporary folder if the home folder is inside the project. If both are,
neither is asked and no turn starts. All of these programs inherit the
filtered search path. On Windows Axio also disables the default current
directory lookup. Axio checks the agent, its Node and the search folders,
not every program in them. The user's consent holds for the path that was
found. Axio checks where it leads at every start, once more before these two
questions and again right before the dialogue. If it then leads to another
file, the turn ends before the message goes out. `agent.starting` in the
turn's record has the path that was found and the files that Axio was about
to start. The target can change outside the project, since agents update
that way. The agent gets the user's environment without any `AXIO_*`
variable and without those its driver names, which would tie it to an outer
conversation. The 60 seconds to answer include the questions to a manager
and the version check, which has at most 10 seconds too.
The command must succeed and print one version line for the chosen
agent on standard output, such as `codex-cli 0.180.0` or
`2.1.314 (Claude Code)`. A number in a diagnostic cannot start the
dialogue. An older agent might lack the options that enforce the user's
choice.
Model and effort ids can contain ASCII letters, digits and `._:/@-[]`.
They cannot start with `-`. The same applies to a Claude Code conversation
id, since Windows may pass these arguments to a batch file.

The [log](../../apps/cli/src/agent/log.rs) has every message as `sending` on disk before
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

[Questions](../../apps/cli/src/agent/asked.rs) are asked one at a time under a number
that never means anything else. A yes counts for exactly the text that was
shown, once, and no longer once the turn was asked to stop. Nothing is
allowed because time ran out, a window closed or an
answer was damaged, and Axio never passes on a lasting approval. A turn that
works without asking decides only what no window was there for. The rest
waits for a person, and so does what a person declined, also when another
step asks for the same under a new number or for another reason. If the
agent has begun with an action and asks to try it again, `tried` stands in
the question and only a person can say yes, in the window and without one.
The turn goes on after a no, and only a stop ends it. In a read-only turn
the process declines every request itself. Codex gets none, as a command that a rule
allows runs outside its sandbox. In Read only, Claude Code gets no commands,
edits, helpers or external tool servers. It also loses web search and fetch
because a web address could carry away what it read. Claude Code enforces
these limits itself, so even this turn holds the folder alone.

Everything the agent says is cut to a limit, stripped of control characters
and [filtered](../../apps/cli/src/agent/filter.rs) for credentials before it is written.
A name that would not stay the same, such as that of a model, is left out,
and a conversation whose id would not ends the turn.

Codex can send a `warning` or `configWarning` before it names the conversation.
The driver quotes the first visible line of the message or settings
summary once, even if a helper repeats it. The `agent.notice` has at
most 200 characters including the label. It drops incomplete words so
the filter never gets part of a credential. After five distinct
warnings in a turn, Axio adds a notice of its own if Codex sent others.
Desktop recognises this summary by its text in older records. It shows
each notice as plain text beside the reply. It never becomes a request,
part of the answer or a message in the chat log. Axio marks its own
notices with `axio: true` so a flood of retries cannot hide what it
declined or stopped.

Stop interrupts the agent. If it is still running after 2 seconds, Axio
asks its process group to stop and gives it 1 second before using force
on Unix. Windows ends the job at once. The turn's process ends after
5 seconds if it gets stuck before it can stop the agent. If the agent
has exited or was never started, or if its group has been told to stop,
the process has up to 6.5 seconds from the same Stop to check what is
left and write the log and result. Desktop gives a process it started
7 seconds in all.

Whatever the agent left running ends with the turn and is named in a
notice. Agents give each command a process group of its own, so on Unix
this process also
[looks for those](../../crates/axio-io/src/process/strays.rs), ten times a
second and before each end, and ends them with the turn. That can also be a
helper that a command leaves running on purpose, such as a key agent or a
build server. A process whose parent ended between two looks is not found. If
this process is killed, the [watcher](tools.md#process-door-and-shell-tool) ends the
agent and its group. A command in a group of its own can go on then, so
Desktop says that one may still be running if the record has no result.
It does so once the record has `agent.starting`, and not on Windows, where
the job ends them all.

Axio cannot promise for another agent what it promises for its own tools.
It sees only what the agent reports, so it cannot undo its changes, does not
count its tokens in the usage of the chat, and cannot tell which actions the
agent's own settings allowed. A command of Codex that the user allows by hand
may run outside its sandbox, and the question in the window has to say so.

So a turn that works without asking cannot just wait when its windows are
gone. If none follows it and the user had not let it work on, this process
stops the agent and what it started in the same way, and tells the
turn as interrupted with the cause `unattended`. Nothing takes back what was
changed until then. The record says that the agent and everything it was
seen to start were stopped only once all of that has ended, and otherwise
that Axio cannot tell. If no program of the agent was started, not even for
its version, it says so. In the same way a step is told as declined or not
run only if none of it can have run.

[`axio agents --json`](../../apps/cli/src/agents.rs) writes one line for each agent that
Axio knows: whether it can run, its version, how the user is signed in but
never as whom, and what to do next. It uses the same search as a turn, including
the exception for the home folder itself. An agent found only in an
excluded folder has the state `inside_project`, so nobody is told to
install it. A launcher whose program Axio cannot find has the state
`launcher`. It asks only the programs themselves and the managers of
launchers, in the
home folder and for at most 10 seconds each. It reads a launcher or a script
to see what that starts, but no file with an agent's account or settings.

In the [Desktop trial](../../apps/desktop/tests/window/agent_choice.rs),
opening the model list or choosing Check again asks the CLI for these lines
in the background. Desktop allows 45 seconds for launchers, the version
and sign-in checks, and startup. If a launcher cannot find the program
or a link cannot be followed, the list shows what the CLI suggests.
A refresh keeps the search and follows the selected
agent only while its action stays the same. Sign in opens a new terminal and
types a fixed command without pressing Return. The user can edit the command
before running it. The shell looks up the program in its own search path.
Desktop keeps the last agent beside the last Axio model. It leaves a newer
file or one it could not read in full alone. The regular window still uses
only the Axio model and offers no other agents.

In that trial the first message needs an answer for this chat. The
[question](../../apps/desktop/src/models/agents/plan.rs) names the program
and the folder, lists only the modes that program offers and explains
which rules it follows. With Work without asking, Axio can hold back
a change to a file with unsaved edits only if the agent first asks to
make it. The question says when the account type is unknown and
that the agent uses its own default model. Desktop checks again after the
answer and before each later message. A change in the path to the
program, the target of a link, the available permissions, the kind of
account or its plan
ends that consent. An update in place leaves the path unchanged. Two
accounts on the same plan can look the same to Axio. A new worktree
gets its own check after set-up. The question names each `.codex`
folder from the opened folder through the nearest folder with a
`.git` file or directory. Without one, Axio checks only the opened
folder. It reads no settings. Codex’s own settings can extend the search.
If the list of folders changes before launch, the draft stays in place.

Changing agents after a conversation has begun starts a new chat with
the draft and its pictures. The transcript and [queued messages](desktop/queues.md)
stay in the first chat. A saved chat keeps its agent by ID. Desktop
does not open a chat with an unreadable agent as one of its own.

Desktop gives back an unsent message once, including its pictures,
only in the window that took it from the draft. It needs proof that the
agent never started or a matching delivery report saying the message
did not arrive. This also applies when the report comes during closing
and the window stays open because Desktop could not save the choice to
keep working. A newer draft stays in place. If several messages
come back at once, one notice says how many did not arrive.

A missing or conflicting report after the turn began leaves delivery
uncertain unless the agent already confirmed receipt. A later unreadable
event still pauses the queue but cannot take back that confirmation.
Desktop never retries such a message on its own. On restart a recorded
failure to deliver appears beside the full, selectable message in the
conversation. It leaves the draft alone.

The [tests](../../apps/cli/tests/cli/agent/turn.rs) drive the built command with a
made-up agent that follows a script in the protocol of each driver, on a
search path that holds nothing else. They run on macOS, Linux and Windows,
except for the few that need something only Unix has, such as a limit for
the size of a file or a request to stop that a program can ignore.
