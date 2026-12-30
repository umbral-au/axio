# Tools and processes

For how the engine schedules a tool call, see [tool steps](engine.md#tool-steps).

## File tools

[`Files`](../../crates/axio-runtime/src/files/mod.rs) in the runtime holds a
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
and checks every call against its [approval rules](cli.md#headless-tasks)
first; the [interactive session](cli.md#interactive-session) also asks.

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
  [withhold](cli.md#headless-tasks). `path` names the folder, the working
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

The [ledger](../../crates/axio-runtime/src/files/ledger.rs) keeps the
SHA-256 of the content the model last read or wrote for each resolved
path, and records each change's hash before and after. A change applies
only while the file still has that hash. A file that exists but was
never read is refused, and a missing file can be created without a
read. Each call that succeeds also returns the path and hash it left in
the ledger, which the hosts record with the call's result in the
[session log](sessions.md#record-format), and `restore` replaces the ledger's
hashes with those a log's branch recorded. A
[continued session or a branch](sessions.md#resuming-and-branching) therefore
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
`.axio-<process>-<n>.tmp`. The [tests](../../crates/axio-runtime/src/files/tests.rs)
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
[`pictures`](../../crates/axio-runtime/src/pictures.rs) accepts whole PNG
and JPEG files of at most 1,568 pixels on each side and 1.5 MB. It walks
the parts of a file from its first byte to its last without decoding the
picture, so a cut-off, padded or wrongly labelled file is refused. The
file's name plays no part.

Desktop makes such a file from whatever the user pasted, dropped or
chose. It picks the reader by the first bytes, decodes within fixed
limits and writes a new file, which drops all other data in the old one.
The turn's [folder](../../crates/axio-runtime/src/runs.rs) holds the files as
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
  pictures. For a [ChatGPT plan](providers.md#chatgpt-plan-access) the entry of the
  API model with the same ID counts, since a plan serves
  [what its model accepts](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations).
  With another one a new picture is refused before anything is
  recorded or sent, and pictures from before the switch stay out of its
  requests. The note about the switch says so. They go along again after
  a switch back. `axio models --json` gives the same fact as `pictures`.
- **Missing files.** A picture whose file is gone or no longer has its
  digest stays out, with a warning.

### File walker

[`walk`](../../crates/axio-runtime/src/files/walk.rs) lists the files
below one folder of the working directory, for `find_files`,
`search_files` and the `@` file index. `Walk::new` resolves and checks
the folder and loads the ignore rules above it once. `run` calls a
visitor with each file and lets the caller skip a folder before it is
read, which is how a search prunes folders its pattern cannot reach;
`paths` collects every path for a quick candidate list. Both return how
the walk ended. The walker knows nothing of approval rules:
[`Withheld`](../../crates/axio-runtime/src/files/withheld.rs) turns the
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

The [glob](../../crates/axio-runtime/src/files/glob.rs) and
[ignore](../../crates/axio-runtime/src/files/ignore.rs) matchers are Axio's
own and use no dependency. A pattern is at most 4,096 bytes and 127
folder levels, and braces expand to at most 64 patterns. The
[ignore cases](../../crates/axio-runtime/tests/fixtures/gitignore.txt)
were each checked against `git check-ignore` by the
[checker script](../../crates/axio-runtime/tests/fixtures/gitignore.py),
and the [walker tests](../../crates/axio-runtime/src/files/walk/tests.rs)
run them without Git. They also cover order, separators, links,
version-control internals, nested repositories, linked worktrees, both
limits, cancellation, unreadable folders and names that are not valid
UTF-8.

### Content search

[`search`](../../crates/axio-runtime/src/files/search.rs) reads each file
the walker finds, or the one file `path` names, and its
[matcher](../../crates/axio-runtime/src/files/search/matcher.rs) finds the
matching lines. It runs in the calling thread, as every file tool does,
which is the main thread for `axio ask` and the worker for the
interactive session, never the I/O thread. There is no CPU pool yet.

- **Matching.** Each line is matched alone, without its line ending, so
  `^` and `$` anchor to the line, a match never spans lines and a
  pattern with a line break finds nothing. A literal pattern, and a
  regular expression made only of literal characters, is found with
  the standard library's substring search and never compiled as a
  regular expression. Another regular expression is compiled by
  [`regex-lite`](../decisions.md#25--content-search-backend), with a 1 MiB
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

The [tests](../../crates/axio-runtime/src/files/search/tests.rs) cover each
mode, paging, the byte cap, cut lines, context, encodings, binary and
large files, deny and ask rules, and cancellation, and check against
`regex-lite` that narrowing by literal text never misses or adds a
line. An ignored test times searches over 100,000 files and how long
one takes to stop once cancelled.

## Process door and shell tool

Every child process starts through the
[process door](../../crates/axio-runtime/src/process/mod.rs). Its caller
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
with](../../crates/axio-runtime/src/process/dialogue.rs). Its standard output
reaches the caller whole and apart from its standard error, of which the
last 64 KiB are kept. Up to 256 KiB of output wait for the caller, and then
the pipe is left alone, so a child that never stops writing waits too.
Up to 16 MiB of input wait for the child, and writing it never holds up
reading. Such a child has no timeout. It ends as every other does.

- [Unix](../../crates/axio-runtime/src/process/unix.rs): the child calls
  `setsid` before it executes, so it and everything it starts share a
  new process group and have no controlling terminal. A command that
  prompts on the terminal fails instead of stopping, and cannot write
  over Axio's display. It also starts with the default action for SIGINT,
  which it would otherwise inherit as ignored when a script runs Axio in
  the background.
- [Windows](../../crates/axio-runtime/src/process/windows.rs): the child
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
[turn of another agent](other-agents.md#turns-of-other-agents), which looks for them;
containment will close that gap.

If Axio itself dies first, because it is killed, crashes or exits
without shutting its runtime down, no command it started keeps running.
On Windows the job objects already give this guarantee: when Axio
exits, however it exits, the system closes its handle to each job, and
a job kills its processes when its last handle closes. On Unix a
[watcher](../../crates/axio-runtime/src/process/unix/watcher.rs) does that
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

The [shell tool](../../crates/axio-runtime/src/shell/mod.rs) declares a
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

The [door tests](../../crates/axio-runtime/tests/children/door.rs) build
process trees from the test binary itself, whose helper records its
process id, and check on each platform that every process is gone after
a timeout, a cancellation, a normal exit that leaves a background
process and shutdown. The [watcher tests](../../crates/axio-runtime/tests/children/watcher.rs)
run a host, a copy of the test binary that starts one command through
the door, and check on Unix that the command's group ends after the
host is killed, after the grace when the group ignores SIGTERM, after
the host's whole group is killed once the watcher has been sent the
signals a terminal sends, and after the host exits without shutting
down. They also check that a command holds no socket and that the
watcher, found by the host's command line, exits once the command ends.
The [shell tests](../../crates/axio-runtime/tests/children/shell.rs)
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
[saved output](../../crates/axio-runtime/src/outputs/mod.rs) of its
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

The [saved output tests](../../crates/axio-runtime/src/outputs/tests.rs)
save through a keeper and read back by range and search, check the
bytes saved, handles after a reopen, partial files, both budgets, a
folder that cannot be written, refused handles, privacy and links. The
[capture tests](../../crates/axio-runtime/src/process/tests.rs) check what
reaches a keeper and the memory bound, the
[session tests](../../crates/axio-runtime/src/session/tests.rs) read saved
output after a resume and on a branch, and the
[shell tests](../../crates/axio-runtime/tests/children/shell.rs) save a real
command's output, a capped copy, a failed save and a cancelled
command's output. The command tests run it through
[`axio ask`](../../apps/cli/tests/cli/outputs.rs), across `--continue` and under a
deny rule, and through the
[interactive session](../../apps/cli/tests/cli/interactive/outputs.rs).

## Background commands

A `shell` call with `background` set starts its command and returns a
handle such as `bg-1` at once, for servers, watchers and commands that
wait for input. The mutating
[`process` tool](../../crates/axio-runtime/src/background/mod.rs) works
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

The [background tests](../../crates/axio-runtime/tests/children/background.rs)
check on each platform that polls return only new output, input
reaches the command and `end_input` closes it, an exit is announced
once, a stop, the session's end or a dropped handle leaves no process
of the tree running, a cancelled wait returns within 100 ms and leaves
the command running, and a cut poll leads to the saved output. A
[watcher test](../../crates/axio-runtime/tests/children/watcher.rs)
kills a host that started a background command and checks on Unix that
its group ends. The command tests drive a command through
[`axio ask`](../../apps/cli/tests/cli/background.rs) by handle, check which calls
need a rule and that a continued session never gives a handle again.
The [interactive tests](../../apps/cli/tests/cli/interactive/background.rs) check
that input waits for approval with the input shown and is never sent
when declined, and that Esc ends a poll's wait while the command keeps
running.
