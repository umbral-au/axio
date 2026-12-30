# Engine

Follow a turn from its [host](cli.md) through the engine to the point where it can stop.

## Data flow

1. [The CLI](../../apps/cli/src/main.rs) handles help and version before setting up
   a turn. For a prompt on stdin, `axio ask` registers Ctrl+C before
   reading the first byte. It reads one bounded UTF-8 line, including the
   extra read for a possible CRLF at the 65,536-byte limit, and rejects
   invalid input before provider entry.
2. Core calls the provider synchronously with a borrowed prompt. The
   provider starts items and sends their deltas through `Stream`, and
   Core reports each as an event keyed by item id. The CLI writes each
   assistant message delta in full and flushes it before returning.
3. In tests, the [scripted provider](../../crates/axio-core/src/script.rs)
   stands in for a live one. A pause waits on the turn's condition
   variable, and cancellation wakes it. The performance fixture's
   one-second pause makes streaming visible and is excluded from Axio
   overhead.
4. The caller receives one result after the provider returns. Core
   creates no workers or queues. It keeps the content of open items until
   they complete and nothing after the turn. A slow writer holds up the
   provider, so pending fragments cannot accumulate.

## Tool steps

[`Turn::run_steps`](../../crates/axio-core/src/step.rs) runs a turn across
several requests. Each request carries the standing instructions, the
conversation before the turn, the prompt, the declared tools and every
finished item so far. When a reply ends, Core completes any
item the provider left open. A tool call among them was cut off and
never runs. Core then checks every call against its
[declaration](../../crates/axio-core/src/tool.rs) before any runs, and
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
[approval rules](cli.md#headless-tasks) do not allow. The turn's `Prompt`
can also carry standing instructions and the conversation before it,
as a list of `Entry` values: earlier prompts, finished items and
compaction summaries. Every request carries both before the prompt.

## Instructions and compaction

**Instructions.** [The loader](../../crates/axio-settings/src/instructions/mod.rs)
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
- **Prompt.** [The engine](../../crates/axio-engine/src/context.rs) prepares a built-in prompt of
  under 1 KiB, in sections for the workspace, tools, safety and
  verification, then an `Instructions` section with each file under its
  name: the personal file, then project files from the root down, so
  closer files come later and win. A cut file ends with a line saying
  so. The `Environment` section, described next, comes last. The same
  text goes with every request of the session.

**Environment.** When a new session is created,
[the engine](../../crates/axio-engine/src/environment/mod.rs) gathers
details about the workspace and [writes the section](../../crates/axio-engine/src/context.rs).
It includes the working directory, operating system and architecture, the shell's name,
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
  the repository root through the [process door](tools.md#process-door-and-shell-tool),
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
  ([CTX-014](../capabilities/context.md#ctx-014--context-changes-appended-as-notes)).
  The section ends the instructions rather than starting the
  conversation. Every wire format then sends it where the instructions
  go, and compaction never replaces it. The built-in prompt and
  instruction files before it keep their bytes from one session to the
  next.

**Compaction.** [Core's planner](../../crates/axio-core/src/context.rs)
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
- **Summary.** [The request](../../crates/axio-core/src/summary.rs) sends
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
[compact first](../../crates/axio-engine/src/compaction.rs) when it is over.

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
- **Threshold.** The registry's, [above](providers.md#model-registry-and-usage),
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
  reasons at the turn's [level](providers.md#reasoning-levels) up to high, with the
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
  ([Responses provider](providers.md#responses-provider)), compacts the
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
  any compaction's does, and a [live check](operations.md#live-checks) counts the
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
  [the status row](../../apps/tui/src/status.rs) after a turn. It shows
  the percentage or a token count for an unknown window. Switching
  models, changing branches or compacting clears stale context.
- **Reporting.** The interactive session shows a row,
  `Compacting automatically: ~7,972 tokens, over the threshold of
  6,300`, that ends as `Compacted 3 items automatically · ~7,972 →
  ~1,087 tokens · 0.1 s · used 18 tokens · ~$0.0001` or says why
  nothing changed, with a line below it when the turn will not compact
  on its own again. `axio ask` writes the same lines to stderr, or with
  `--json` the `compaction.started` and `compaction.completed` events
  ([below](cli.md#event-stream)), whose `trigger` says whether the threshold
  or an overflow started it. After an overflow the row starts as
  `Compacting automatically: the request was too long for the model at
  ~9,120 tokens`, and one that does not happen says the turn stops. A
  wait to send the summary request again
  shows as a turn's request's does, as the footer's countdown, the
  stderr line or a `step.retrying` event with `purpose` `compaction`
  between those two. The summary request's usage counts toward
  the turn and the session in both, and toward a
  [live check](operations.md#live-checks)'s allowance and record, as does each
  attempt sent again that may have been billed.

The [planner tests](../../crates/axio-core/src/tests/context.rs) cover the
budget, cuts inside one long turn, calls and results kept together,
nothing to drop, nothing older than the entries kept and replaying a
boundary, and that the summary request keeps the newest reasoning
whole, that kept after the cut included. They also check the estimate's bounds, the measure across
replies with and without usage, and that a request compacted inside a
turn sends its summary after its prompt and keeps each call with its
result. Loader tests use synthetic
repositories with a private home and data folder. The
[automatic compaction tests](../../apps/cli/tests/cli/compaction.rs) run `axio ask`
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
The [overflow tests](../../apps/cli/tests/cli/overflow.rs) refuse a request as too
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
sent again. The [context use tests](../../apps/cli/tests/cli/context_use.rs) check
each reply's own count against `fixture-model`'s window in
`step.usage` and the result, and the same value at the end of the
stderr line; an estimate, marked as one, before any reply and after a
reply that reported no usage, with an unknown window shown as unknown
and a failure still one line; and an endpoint's window that gives its
model a threshold of 5,400 and a share, while the user's threshold for
it still wins. [Pseudo-terminal tests](../../apps/cli/tests/cli/interactive.rs)
recover from a refusal in the interactive session and show context use
on the turn's line.
[Environment tests](../../crates/axio-engine/src/environment/tests.rs)
read `HEAD` in a repository, a linked worktree, a submodule-style
`gitdir:` file, both object formats and a folder outside Git, and check
that an untrusted project runs no Git. On Unix, a synthetic repository
whose configuration names an fsmonitor hook, a clean filter and a
required process filter shows that none of them runs, a `git` inside
the repository is never used, and a slow `git` is stopped at its
deadline. [Section tests](../../crates/axio-engine/src/context.rs) cover its wording, its
budget with every value at its limit and a repository with 10,000
untracked files. [CLI tests](../../apps/cli/tests/cli/environment.rs) in both hosts
check that the section reaches the loopback provider with every field
and no variable's value, and that its bytes stay the same across steps,
automatic compaction in `axio ask`, `/compact` in the interactive
session and resume, with the section once in each request and in the
log and never in a summary request.

## Settings and trust

[axio-settings](../../crates/axio-settings/src/lib.rs) decides whether a
project's files apply and adds settings from the environment and flags.
Its [settings module](../../crates/axio-settings/src/settings/mod.rs)
checks settings files against one schema and combines them in layers.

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
  ([decision 8](../decisions.md#8--data-location-and-earlier-data)).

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
[private file replacement](../../crates/axio-settings/src/settings/save.rs).
It preserves unrelated keys, refuses ambiguous step limits and reloads
the layers to show the effective value. A running session keeps its
current settings. These edits leave project files and trust decisions alone.

**Schema.** Only settings for features that exist:

| Setting | Value | Project | Also set by |
| --- | --- | --- | --- |
| `model` | A model id, optionally after `anthropic:` or `openai:` | Yes | `AXIO_MODEL`, then `--model` |
| `reasoning` | A [reasoning level](providers.md#reasoning-levels): `off`, `minimal`, `low`, `medium`, `high`, `xhigh` or `max` | Yes | `--reasoning`, which also takes `default` |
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
`reasoning` lists the [reasoning levels](providers.md#reasoning-levels) the
endpoint accepts as `reasoning_effort`, such as `["low", "medium",
"high"]`, for all its models; without it none is sent.
`context_windows` gives models it lists a context window, from 1 to
100,000,000 tokens, for automatic compaction's
[threshold](providers.md#model-registry-and-usage) and context use; a model
without one has an unknown window. An
endpoint must use HTTPS unless `local` is true. A local endpoint may not
take its key from `OPENAI_API_KEY`, `ANTHROPIC_API_KEY` or the variable
of an endpoint that is not local, so a cloud credential never reaches
it ([decision 19](../decisions.md#19--local-model-servers)). An endpoint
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

**Verification.** [Unit tests](../../crates/axio-settings/src/settings/tests.rs)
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
[Command tests](../../apps/cli/tests/cli/settings.rs) check that help and version
read nothing, the model at each layer, undecided, declined and trusted
folders with `axio ask`, a project rule that beats what the user allows
before trust, changed shared settings, local overrides
committed to a Git repository and ignored by it, decisions without a
digest, unusable and exposed records, a missing `HOME`, the home
folder, the instruction limits and a mistake in a file.
[Pseudo-terminal tests](../../apps/cli/tests/cli/interactive/trust.rs) answer the
question with `y`, Enter and Esc. They check what it lists, that the
rules apply after `y` and Esc and with an unusable record but not after
Enter, that it is
asked once and again when either file's settings change or the
decision has no digest, that an unusable record is reported without asking,
that the decision is kept outside the repository, and that a trusted
folder can supply the model a session lacked.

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

[Stdio](../../apps/cli/src/stdio.rs) stays on the calling thread. Each transfer has
a fresh target. The dispatcher retries only after cancellation, covering
the gap between registration and syscall entry. A second, operation-local
mutex serializes each attempt with disarm, including during unwinding.
Once disarmed, even a late callback cannot signal the next operation.
Short writes and retries have to pass admission again. The sink reports
success only for a complete fragment. A failed fragment may already have
visible bytes and must never be replayed. Unbuffered writes leave nothing
to flush at shutdown.

- [Unix](../../apps/cli/src/stdio/unix.rs) uses thread-directed SIGURG without syscall
  restart. Readiness alone can be lost to another reader or writer. A
  scoped guard restores the previous disposition and thread signal mask.
  An existing custom SIGURG handler prevents setup. An inherited
  nonblocking descriptor waits in poll on EAGAIN. Readiness returns to
  the cancellation or diagnostic deadline check before another syscall
  can transfer bytes. Descriptor flags and terminal modes stay unchanged.
- [Windows](../../apps/cli/src/stdio/windows.rs) holds a real handle to the issuing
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
