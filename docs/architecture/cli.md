# Command-line interface

The interactive and headless hosts both drive the [engine](engine.md).

## Inline renderer

[axio-term](../../crates/axio-term/src/lib.rs) draws a transcript inline,
in the terminal's normal screen, and reads keys into a prompt editor
drawn below it. It depends on `unicode-width` and `unicode-segmentation`
([decision 17](../decisions.md#17--terminal-text-tables-and-test-emulator)),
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
([`markdown.rs`](../../crates/axio-term/src/markdown.rs)). Each finished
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
([open question 7](../interaction.md#open-questions)) are not settled.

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
out or stop as the [control table](../interaction.md#control) sets out, and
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

**Verification.** Unit tests cover the [sanitizer](../../crates/axio-term/src/sanitize.rs),
[width and layout](../../crates/axio-term/src/text.rs), the
[Markdown renderer](../../crates/axio-term/src/markdown/tests.rs), the
[renderer](../../crates/axio-term/src/inline/tests.rs), the
[decoder](../../crates/axio-term/src/input/tests.rs), the
[editor](../../crates/axio-term/src/editor/tests.rs), the
[control state machine](../../crates/axio-term/src/control/tests.rs) and the
[terminal sequences](../../crates/axio-term/src/terminal/tests.rs). The
[replay test](../../crates/axio-term/tests/replay.rs) plays recorded
streams from [fixtures](../../crates/axio-term/tests/fixtures/README.md)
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
hosted runners. The [key tapes](../../crates/axio-term/tests/keys.rs)
replay synthetic terminal input whole, split at every byte and one byte
at a time. The [pseudo-terminal tests](../../crates/axio-term/tests/pty.rs)
run on Unix: each runs the [example host](../../crates/axio-term/examples/prompt.rs)
in a child process on a new pseudo-terminal, answers its queries as a
terminal with or without the kitty protocol, types and pastes, then ends
it with Ctrl+D, Ctrl+C twice, SIGTERM, SIGHUP, SIGINT, a panic, Ctrl+Z
and `fg`, or SIGKILL and a relaunch, and checks that every mode and
setting is back. Tests never put the developer's terminal into raw mode:
the child reads and writes only the pseudo-terminal, in its own process
group. Windows console modes are not yet covered by a test. The
[allocation workloads](../../crates/axio-term/tests/allocations.rs)
`inline-render-60` and `inline-render-1000` join CI's counters.

## Interactive session

`axio` with no arguments opens [the session](../../apps/tui/src/lib.rs)
when standard input and standard output are both terminals; otherwise
it prints the usage, as `--help` does. It runs each prompt as a turn
with the same engine, tools, default approval rules and session log as
`axio ask`, and draws with `axio-term`. `TERM=dumb` is refused with a
message pointing to `axio ask`, since plain mode has no editor yet.

**Threads.** The interface thread owns the `Terminal`, [layout](../../apps/tui/src/layout.rs), renderer,
transcript, `Control` and `Decoder`, and waits on one channel. An input
thread reads standard input into that channel, so the 50 ms Esc timer
and the 500 ms paste pause work the same on every platform. The loop
checks for resize and resume once a second while idle. A timeout with
no change skips layout and menu search. Input and worker messages wake
it immediately. Changing activity, opening prompts, hidden key entry
and exit warnings keep the 250 ms interval. Earlier decoder deadlines
always take precedence. A [worker thread](../../apps/tui/src/worker.rs)
starts with the first prompt. It owns the file tools, whose ledger
lasts the whole session and starts from the log's when it resumes one,
the shell tool with its [background commands](tools.md#background-commands),
the session's [saved output](tools.md#saved-output), the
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
[entry point](../../crates/axio-engine/src/provider.rs) as for `axio ask`, without a model
flag: the development script when one is named, otherwise the provider
for the `model` setting, from `AXIO_MODEL` or a [settings
file](engine.md#settings-and-trust), with the session id as its prompt cache key.
When the initial selection lacks a model or built-in key, the terminal
opens with the draft intact. Enter on an empty prompt or Ctrl+G opens
provider selection. Selection retries setup with the original session
choice. Invalid settings that prevent selection still fail before
terminal entry. Headless runs never open setup. The [configuration
report](../../apps/cli/src/config.rs) uses the loaded settings in both hosts.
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
[below](engine.md#instructions-and-compaction) describes. While it runs, a row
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
as [below](engine.md#instructions-and-compaction) describes, and shows it as a
row of its own.

**Reasoning.** `/reasoning` sent as a prompt shows the
[reasoning level](providers.md#reasoning-levels) requests carry and the levels the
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
[spent](providers.md#model-registry-and-usage), such as `830 tokens in (420 cached)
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

**Verification.** [Pseudo-terminal tests](../../apps/cli/tests/cli/interactive.rs)
run the built binary on Unix in its own process group on a new
pseudo-terminal, with scripted replies, a private workspace and
`AXIO_DIR` in a temporary folder. They type a prompt and read the
answer, approve and decline an edit, show that a key in the guard
window and a pasted `y` with Enter answer nothing, stop a running
command with Esc and check that its child is gone, watch a command show
its last five lines and its seconds while it runs and fold them once it
succeeds, open its details with Ctrl+O and Enter, and exit with Ctrl+D
and Ctrl+C twice. [Markdown tests](../../apps/cli/tests/cli/interactive/markdown.rs)
stream an answer in 13-byte pieces and check its rendered rows, that a
clipboard sequence inside it never shows and that the session log keeps
the source, then fold a long applied diff and open it whole with
Ctrl+O. [Permission tests](../../apps/cli/tests/cli/interactive/permissions.rs)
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
[Resume tests](../../apps/cli/tests/cli/interactive/resume.rs) run the printed exit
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
fixture](../../apps/cli/tests/cli/interactive/scenario.rs) runs the headless
fixture's task interactively, approving each diff with `y`, stopping
the tests with Ctrl+C and finishing it after `axio --continue`.
[Undo tests](../../apps/cli/tests/cli/interactive/undo.rs) check that numbered reviews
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
[wording tests](../../crates/axio-engine/src/turn/wording/tests.rs) cover each tool's
running, done and approval sentences and the numbered diff rows.

## Headless tasks

`axio ask` runs one task without a terminal
([decision 7](../decisions.md#7--command-names)). [The command](../../apps/cli/src/ask.rs)
takes the prompt as its one argument, or reads one bounded line of
stdin, at most 65,536 bytes of UTF-8 without its line ending. It never enters raw
mode. With no prompt argument and a terminal on stdin, it exits 2
instead of waiting for someone to type. Ctrl+C is registered before
stdin is read.

**Order.** Arguments come first, then the data-location variable, the
[settings](engine.md#settings-and-trust), the provider, the data folder and the
prompt. Each settings notice is one stderr line, written first. With no model configured, or no usable key for it, the run
prints one stderr line and exits 2 before reading anything else. An
invalid model id or endpoint, or an unusable `AXIO_DIR` or script, also
exits 2 and names its flag or variable without repeating the value. So
does a model that names an endpoint left out for a mistake, or one its
endpoint does not list, and an invalid `--reasoning` level. A
[reasoning level](providers.md#reasoning-levels) that is not sent as chosen gets
one stderr line, such as `gpt-5.1 has no reasoning level xhigh, so it
uses high, the nearest it has.` Once the prompt is accepted, the
run creates a session, finds the instruction files and records them,
starts the runtime's I/O thread and runs `Turn::run_steps` in the
current directory with the file tools, the shell tool, `process`,
`read_output` and the turn's step limit: 200 requests by default,
`turn.max_steps` from [settings](engine.md#settings-and-trust), or `--max-steps N`
for one run. A file that was cut or left out gets one stderr
line, such as `Skipped AGENTS.md: it links outside its folder, which an
instruction file may not.`

**Provider.** [One entry point](../../crates/axio-engine/src/provider.rs) chooses the
provider for a turn, so every command that runs turns makes the same
choice from the `model` setting and the environment.

- **Script.** For development and tests, `AXIO_DEV_SCRIPT` names a
  [script file](../../crates/axio-engine/src/provider/script.rs) of replies, one per request
  in the order the session makes them, across turns and compaction,
  made of text and reasoning deltas, tool calls, pauses and failures.
  It wins over any model. It replays the same replies whatever the
  prompt, and a request past the last reply fails the run. The variable
  and the scripted provider stay as a development-only regression
  fixture for tests and the performance harness. The
  [fixtures](../../apps/cli/tests/fixtures/ask) are checked in.
- **Responses.** Otherwise the `model` setting names a model, from
  `--model`, then `AXIO_MODEL`, then the settings files, and the run
  uses the [Responses provider](providers.md#responses-provider) with the key from
  `OPENAI_API_KEY`. Both names are working names. A model id is only
  checked for its form: 1 to 256 visible ASCII characters. One the
  [registry](providers.md#model-registry-and-usage) does not know still runs, with
  its cost unknown. Requests of one run send the session id
  as their prompt cache key. Reasoning summaries are not requested,
  because nothing records yet which models support them; a
  [reasoning level](providers.md#reasoning-levels) is sent where the registry lists
  the model's levels. The shell tool keeps the key out of every
  command's environment.
- **Messages.** A model id that starts with `anthropic:` runs the rest
  of the id on the [Messages provider](providers.md#messages-provider) with the key
  from `ANTHROPIC_API_KEY`. `openai:` names the Responses provider
  explicitly; an id with no prefix keeps it. The prefix is the smallest
  rule that selects a provider without a registry, and the colon keeps
  ids that gateways write with a slash, such as `anthropic/…`, on the
  Responses provider as before. The result names the provider and the
  id without its prefix.
- **Endpoints.** An id `NAME:ID` whose `NAME` is an
  [endpoint](engine.md#settings-and-trust) in the user's settings runs `ID` on
  the [Chat Completions provider](providers.md#chat-completions-provider) at that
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
  ([decision 19](../decisions.md#19--local-model-servers)). The endpoint is
  checked before the key is read. The four names are working names,
  and commands never inherit `AXIO_DEV_KEY`.

**Approvals.** Every call is checked against approval rules before it
runs ([decision 6](../decisions.md#6--default-approval-mode)).
[Core's evaluator](../../crates/axio-core/src/permission.rs) is pure: the
CLI resolves what a call would reach and passes in the path or the
command line. Rules come from the `permissions` settings of every
layer and from `--allow`, `--ask` and `--deny`, each naming a tool and
an optional pattern, such as `edit_file`, `edit_file:src/**` or
`"shell:cargo test *"`. Deny wins over ask and ask over allow, whatever
their order or layer. A
call no rule matches gets the default: reads inside the workspace,
reads of the session's [saved output](tools.md#saved-output) and polls and
stops of its [background commands](tools.md#background-commands) run, and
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
  `Refused edit_file: changing files needs approval by default, and a headless run cannot ask. To allow it, add --allow edit_file or run axio in a terminal and answer there.`
  It names a rule only for one of the five file tools, and only when
  that rule would let the call run. An `--allow shell` would let every
  command run, so for any other tool it names the session alone, and a
  denied call gets no advice. With `--json` the line has the call's ID
  and no advice, such as
  `Refused edit_file (edit-1): changing files needs approval by default, and a headless run cannot ask.`
  Programs read it beside `tool.refused` and the result, and Desktop
  shows it in a turn's details, never with a decline's note. A refusal
  does not end the run. By default a completed turn exits 0.
- **Protected paths.** Rules never widen the file tools' own refusals.
  Writes inside `.git`, `.hg`, `.jj` and `.svn`, to links and to
  hard-linked files fail even when a rule allows the call. So does any
  read or write in the [folder of a Desktop turn](../architecture.md#desktop).

**Output.** Without `--json`, assistant text streams to stdout as it
arrives, each fragment written in full before the next, with a line
break between messages. When stdout is not a terminal, each reply's
text is held until the reply completes, so a reply that
[broke off](providers.md#responses-provider) and was sent again leaves nothing in
the saved answer. Reasoning and tool output
are not shown. Each call is reported on stderr in the interactive
session's words: a command or search when it starts, such as `Running
cargo test`, and every call when it ends, such as `Read notes.txt`,
`Edited notes.txt +1 −1` or `Ran cargo test · done in 4.2 s`. A call
that fails has its message, or a command the last five lines of its
result, indented below. A refused call has only its refusal line. When
an answer line is still open on stdout, it ends first, so a row never
runs into it, not even where both streams go to one file. An answer
whose text lacks a final line end gets one, and no answer gets none.
With `--json` nothing is added: stdout carries only the event stream,
whose texts are the model's, and stderr has a line for a refused call
but for no other. In both modes the final failure goes to stderr, and a
closed stdout ends the run quietly with exit code 1. Text bound for a terminal
on stdout, and every stderr line, first passes through the interactive
session's [sanitiser](../../crates/axio-term/src/sanitize.rs): control
characters and escape sequences are removed, even when fragments split
them, and bidirectional overrides are shown as escapes such as
`<U+202E>`. Each message starts afresh, so a sequence one leaves open
hides nothing of the next. Answer text redirected to a file or a pipe
keeps the model's bytes, with the final line end if it lacked one, so
`axio ask "…" > answer.md` saves what the model wrote. Stderr carries
only messages, no answer, so it is cleaned wherever it goes. Without `--json`, once
the turn ends, one stderr line before any failure sums the turn's
[usage and cost](providers.md#model-registry-and-usage), as the interactive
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
again](providers.md#responses-provider) writes one stderr line before each wait,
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
A rate limit, a used-up quota, a reached spending limit, a too-long
conversation, a rejected request, an overload and a server error each
name their status, and say whether trying again later may help. Other
failures, such as a lost connection or a broken stream, name their kind.
A request sent more than once says how many attempts were made, as in
`The provider is overloaded (status 529) after 4 attempts. Try again
later.` No line holds the key, a header or the response body.

**Session.** The run is recorded through the [session store](sessions.md#session-log)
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
[items](sessions.md#record-format): `message` and `reasoning` have `text`;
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
| `items` | How many items the turn had, which is the id of the last one, so that a reader notices when it lacks some. Results from before this field was added lack it |
| `max_steps` | The step limit that applied: the most requests the turn could send |
| `tool_calls` | Each call's `call_id`, `name`, `status` and, when not run, `reason` |
| `refusals` | Each refusal's `call_id`, `tool`, `decision` and `reason` |
| `session` | The session id |
| `provider` | `openai`, `anthropic`, the name of an endpoint in the user's settings, or `script` |
| `model` | The model id, or null for the script |
| `usage` | `input_tokens`, `output_tokens`, `total_tokens`, `cached_tokens` (read from the cache), `cache_write_tokens`, `reasoning_tokens` and, once the provider billed any, `web_searches`, summed over this turn's replies that reported usage, summary requests included. Input includes the cache reads and writes, and output the reasoning. A count no reply reported is null. The whole field is null when no reply reported usage, and for the script |
| `cost` | This turn's [estimated cost](providers.md#model-registry-and-usage): `usd`, a number of US dollars, and `source`, `estimate`. Null for the script and when any reply's cost is unknown: the reply reported no usage or left out a count its price needs, or the model has no prices in the registry, as for an endpoint's model |
| `session_usage` | As `usage`, over every reply the session has recorded, this turn's included |
| `session_cost` | As `cost`, over the same replies |
| `context` | How much of the model's context window the context fills when the turn ends: `tokens`, the latest reply's reported input and output, not the turn's sum, or an estimate; `window`, the model's context window, or null when it is unknown; `percent`, the whole percentage of the window used, rounded down, or null without a window; and `estimated`, true before any reply, after a reply that reported no usage or once tool results follow the latest count. Null for the script |
| `reasoning` | The [reasoning level](providers.md#reasoning-levels): `requested`, the level the flag or setting asked for, or null for the model's own; `level`, the level requests carried, or else the model's default where the registry records it, or null; and `levels`, the levels the model has, empty for a model without any, or null where they are unknown, as for the script |

Events are written as they happen. Once the turn has stopped, its last
events and the result are written together within one second, and a
line that Ctrl+C cut short is finished, never repeated.

The [command tests](../../apps/cli/tests/cli.rs) run the built executable in a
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
seconds. The [resume tests](../../apps/cli/tests/cli/resume.rs) continue the
latest session of a folder and check the continued request, name
sessions by id, prefix and path, refuse an ambiguous prefix and a
chosen id in use, leave a newer-format log unchanged and, on Unix, kill
a run with SIGKILL while its command increments a counter, wait for
the watcher to end the command's group, then continue it: the counter
stays at 1 and the call is recorded as interrupted. They also continue
a session whose file the model read, editing it without another read
and, once someone else changed it, refusing the next edit as stale, and
continue a log written before files were recorded, whose edit still
needs a read. The [first usable fixture](../../apps/cli/tests/cli/scenario.rs) runs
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
[fixtures](../../crates/axio-openai/tests/fixtures), with a synthetic key:
an edit under approval rules across three requests, the model and usage
in the result, the session log of the turn, a missing key, an invalid
model or endpoint, replies with status 401, a used-up quota's 429, a
500 that blames the request and 501 and, on Unix, Ctrl+C during a
streaming reply. The [retry tests](../../apps/cli/tests/cli/retry.rs) send a
rate-limited request again and check its stderr line, its
`step.retrying` event and a session log and usage that count the turn
once; send a request again after a 500, a gateway's 502 and an empty
504; send a request again after two tool calls without running either
again; run out of attempts against the
Messages provider; send a rejected request once; and, on Unix, end a
30-second wait with Ctrl+C. They check that the key reaches only
the authorization header. The Messages provider's command tests replay
its [fixtures](../../crates/axio-anthropic/tests/fixtures) the same way:
the edit with a model chosen by flag and by variable, summed usage, a
key from the other provider that is never sent, missing keys, invalid
models and endpoints, and replies with status 401, 402 and a 500 that
blames the request. The
[usage tests](../../apps/cli/tests/cli/usage.rs) price the Responses edit task and
an Anthropic edit with cache writes from a
[test catalogue](../../apps/cli/tests/fixtures/models.json), with one reply over a
tier, and compare each `step.usage`, the result, the session's `usage`
records and the stderr line with costs worked out by hand, then
continue the session and check its total. They check that a model
without prices and one the catalogue does not know report their usage
with a null cost, and that help, version and a scripted run succeed
with a missing or newer-format catalogue named, while a model run
refuses it before sending anything. Every
command test removes every built-in provider's key, `AXIO_MODEL`, the
three endpoint variables and `AXIO_DEV_MODELS` from the child's environment,
so a developer's own key is never used. [Core's tests](../../crates/axio-core/src/tests/permission.rs)
cover rule precedence, defaults, path patterns, chains and syntax that
rules cannot check.
