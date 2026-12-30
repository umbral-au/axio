# Checks and public documentation

For the commands to run, see the [contribution guide](../../CONTRIBUTING.md#verification).

## Live checks

[`scripts/live.py`](../../scripts/live.py), which `just live` runs, checks
Axio against real providers within the limits of
[decision 18](../decisions.md#18--live-check-budget): the paid providers
within its monthly cap, and OpenCode Go in tokens and within its
subscription's usage. Its tasks are synthetic, apart from the past-fixes
task, whose input is Axio's own public history under
[decision 28](../decisions.md#28--stage-07-acceptance-and-the-unsigned-alpha).
It is a maintainer
tool outside the shipped executable, written in Python with only the
standard library, and it drives the built `axio ask --json` as any other
caller would. [CONTRIBUTING](../../CONTRIBUTING.md#live-checks) says how to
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
([RUN-049](../capabilities/runtime.md#run-049--run-budgets-for-tokens-cost-and-time)),
so the check enforces one from outside. Each request Axio sends asks for
at most 32,768 output tokens, since the check chooses no
[reasoning level](providers.md#reasoning-levels) and its private settings choose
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
[automatic compaction](engine.md#instructions-and-compaction)'s summary request,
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
[Stage 07](../roadmap.md#07--first-usable) task on OpenCode Go with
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
[`scripts/past_fixes.json`](../../scripts/past_fixes.json), names each fix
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

The [tests](../../scripts/test_live.py) run offline. A fake `axio` plays
scripted events to cover the bound, the refusal over budget, the month's
rollover, a model without prices, a run stopped at its allowance or time
limit, attempts sent again that count at W or at nothing and one that
reaches the allowance, the record before Axio starts and after the check
is killed, the lock, and the keys each run receives and the output never
shows. The built `axio` then runs the task against loopback servers that
replay the [Responses](providers.md#offline-responses-codec) and
[Messages](providers.md#offline-messages-codec) fixtures as development endpoints,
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

[Core tests](../../crates/axio-core/src/tests.rs) exercise competing outcomes,
waits, blocked delivery and state release. The [interrupt fixture](../../apps/cli/src/interrupt.rs)
runs the CLI adapter in an isolated test child, observes a fragment without
a newline and interrupts a provider with no deadline. Windows uses a
separate console. [Command tests](../../apps/cli/tests/cli.rs) exercise the built binary.

[Stdio fixtures](../../apps/cli/src/interrupt/stdio.rs) run `axio ask` with the
scripted provider in an isolated test child, keep stdin open and the output
pipes full. `axio ask` refuses a terminal on stdin, so the terminal case
reads one through the same reader directly. They check exact input
progress, unchanged queued byte counts, a deliberately missed wake,
terminal modes and the original diagnostic or exit code. Unix checks readiness and descriptor flags. Windows checks
pending I/O and verifies the console has only the fixture process before
sending Ctrl+C. A watchdog kill fails the test.

## Public documentation

The [public content contract](../public-docs.md) defines what consumers
may import at an exact source revision. Runtime parsers, command
registries and synthetic tests own the behaviour. Rendering and
deployment are independent of the executable and release workflow.
