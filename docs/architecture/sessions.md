# Sessions

For the commands that read the log, see [the CLI](cli.md).

## Session log

The runtime's [session store](../../crates/axio-runtime/src/session/mod.rs)
keeps one append-only log per session, `<id>.jsonl`, with a lock file
`<id>.lock` beside it. `axio ask` and the interactive session record
every turn, and both can [continue a session](#resuming-and-branching).
Content-addressed blobs and the session index are later work; the
whole output of a cut command result is [saved](tools.md#saved-output) beside
the log.

**Location.** When `AXIO_DIR` (a working name) is set, sessions live in
`$AXIO_DIR/sessions`, and a relative value is an error. Otherwise they
live in `$XDG_DATA_HOME/axio/sessions`, or `~/.local/share/axio/sessions`
when that variable is unset or relative, on Linux and macOS, and in
`%LOCALAPPDATA%\axio\sessions` on Windows. `AXIO_HOME` and `~/.axio` are
never consulted
([decision 8](../decisions.md#8--data-location-and-earlier-data)). Nothing
is created until the first session is. [Places](../../crates/axio-io/src/places.rs)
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
| `session` | Only at `seq` 0: `format` (an integer), `id`, `created` (milliseconds since the Unix epoch), `workspace` and, for a session that recorded one, `environment`: the [environment section](engine.md#instructions-and-compaction) its requests send. In a chat that another agent answers, `agent`: its `id`, `kind` (`claude`, `codex` or `acp`) and `name`. `needs`, if it is there, lists features a reader has to know |
| `prompt` | The typed `text`, optional `model` (provider and id), model-facing `attachments` suffix, file `reads` and `pictures`: for each one the `sha256` of its file under `blobs/`, its `type` (`image/png` or `image/jpeg`), `width` and `height`. For a turn that Desktop started, `run`: the name of its folder under `runs/` |
| `instructions` | `files`: each instruction file the session found, in prompt order, then those left out, with `path` (its name as shown to the user), `source` (`personal` or `project`), `state` (`loaded`, `truncated`, or why it was left out: `link`, `total`, `text` or `unreadable`), `bytes` sent to the model and, for a file that was read, its `size` |
| `compaction` | `boundary`, `before`, `after` and `summary`, as [below](engine.md#instructions-and-compaction) |
| `item` | One finished Core item, by `type`: `message` or `reasoning` with `text`; `web_search` with `query`, `status` (`done`, `failed`, or `later` when a later reply has its outcome) and `sources`, each with a `url` and any `title`; `tool_call` with `call_id`, `name` and `arguments` (the model's JSON text); `tool_result` with `call_id`, `status`, `output` and, for a file call, `seen` |
| `interrupted` | `stop`: why the turn stopped early, one of `cancelled`, `input`, `provider`, `output`, `step_limit` and `tool` |
| `reasoning` | `requested`: the level the flag, setting or command asked for, or null for the model's own, and `level`: the level the turn's requests carry, or null when they carry none; a summary request carries it up to high. Written before the prompt or `/compact` it first applies to, when it differs from the branch's latest `reasoning` record |
| `usage` | What one reply spent: `purpose` (`turn` or `compaction`), `provider`, `model`, `usage` with the counts the [result](cli.md#event-stream) lists, or null when the reply reported none, and `cost`: `usd` and `source` (`estimate`), or null when unknown. Written after the step's items, or after its `compaction` record, before the next commit. A reply the provider [paused](providers.md#web-search) has one for each part |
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

A prompt's `run` was added within formats 1 and 2. Axio writes the name
of the folder that the turn holds locked, so each try of a message has a
name of its own. It is in the prompt's own record, so a turn that is cut
off at once has it too. An earlier reader ignores it, and what an
earlier writer adds has none. A value that no folder can have counts as
no name and is no damage. Nothing is written into older records.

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

The [tests](../../crates/axio-runtime/src/session/tests.rs) cut the final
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
  [listing tests](../../crates/axio-runtime/src/session/tests/listing.rs)
  check the order, the workspace filter and the limit, a session held
  by a live writer, a newer format, damage and the read bound.

The [history tests](../../crates/axio-runtime/src/session/tests/history.rs)
rebuild turns and their endings, settle a call killed mid-run exactly
once, branch before an earlier prompt and keep the old branch byte for
byte, apply a checkpoint only on its own branch, report calls that may
have partly run after a compaction replaced them, find the latest
session per workspace and sessions by prefix, and refuse a chosen id in
use. The [read tests](../../crates/axio-runtime/src/session/tests/reads.rs)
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
- **Then what it used.** The [folders](../../crates/axio-runtime/src/runs.rs)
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

The [tests](../../crates/axio-runtime/src/session/tests/delete.rs) stop a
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

If a prompt of the chat has a `run`, every part of each page has `turn`:
the `run` of the prompt that it follows, or null. It is null where the
prompt has none, where two prompts of the log share one, where the
`turn_ended` of the turn names another folder, and where the name is
malformed or would be redacted. The version stays 1, and the
snapshot does not depend on it. In a chat without any `run` no part has
`turn`. The other exports never show it.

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
