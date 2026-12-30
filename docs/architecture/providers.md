# Providers and models

The [engine](engine.md) uses these codecs and transports to talk to providers.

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

- The [SSE framer](../../crates/axio-wire/src/sse.rs) accepts a single
  initial BOM, LF, CR and CRLF, comments and joined data lines. It
  validates UTF-8 even on ignored lines. Limit each frame to 256 KiB
  including ignored input. A blank CR dispatches immediately. Its
  optional LF counts only against the 4 MiB consumed body limit.
- The [event reducer](../../crates/axio-openai/src/events.rs) checks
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

The [offline tests](../../crates/axio-openai/src/tests.rs) split synthetic
streams at every byte boundary, exercise simultaneous failures and check
exact and excessive byte counts. The [stream fixtures](../../crates/axio-openai/tests/fixtures/README.md)
cover text, reasoning, one and several tool calls, an error event and an
incomplete reply; [item tests](../../crates/axio-openai/src/tests/items.rs)
decode each one at many chunk sizes and reorder and corrupt them.

## Offline Messages codec

The [axio-anthropic](../../crates/axio-anthropic/src/lib.rs) package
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

- The [event reducer](../../crates/axio-anthropic/src/events.rs) requires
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

The [tests](../../crates/axio-anthropic/src/tests.rs) decode each
[fixture](../../crates/axio-anthropic/tests/fixtures/README.md) at every
chunk size and split at every byte boundary to the same Core events,
cut every fixture short, reorder and reshape events, fill each limit
exactly and pass it, and stop a turn mid-stream. The
[request tests](../../crates/axio-anthropic/src/tests/request.rs) check
exact bytes, message grouping, cache markers, the byte-stable prefix and
every refusal.

## Offline Chat Completions codec

The [chat module](../../crates/axio-openai/src/chat/mod.rs) of axio-openai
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

- The [chunk reducer](../../crates/axio-openai/src/chat/events.rs) reads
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

The [tests](../../crates/axio-openai/src/chat/tests.rs) decode each
[fixture](../../crates/axio-openai/tests/fixtures/README.md#chat-completions)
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
([decision 19](../decisions.md#19--local-model-servers)).

The [tests](../../crates/axio-io/src/tests.rs) run loopback servers
with a synthetic certificate authority, cancel every phase, and point
names at loopback, beyond it and at mixed and mapped addresses.

## Responses provider

[`Responses`](../../crates/axio-providers/src/provider/mod.rs) in `axio-providers`
is a provider for `Turn::run_steps`. For each step it maps the
conversation to the codec's input: the conversation before the turn,
as compaction left it, the prompt, then the turn's transcript. It sends one
POST with `Runtime::fetch`
and feeds each body chunk to a decoder, so items reach Core as they
arrive. It returns at the terminal event and drops the response, which
closes the connection. Usage per reply is kept on the provider, since
Core has no place for it, and the host records it after each step as
[usage and cost](#model-registry-and-usage) describe. `axio ask` runs it
when a model is configured, as [Headless tasks](cli.md#headless-tasks)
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
  [compaction](engine.md#instructions-and-compaction) the turn's reasoning so far
  is forgotten, the summary's own included. Reasoning of
  earlier turns is never sent, since its encrypted content is not kept.
- **Credentials.** OpenAI uses `OPENAI_API_KEY` or its saved key. A key must be visible ASCII, cannot be printed
  and travels only in the authorization header to the configured
  endpoint. The endpoint defaults to the official one and can name a
  compatible server. It must use HTTPS, or plain HTTP to a loopback
  address or `localhost`, and then every connection is limited to
  loopback in the transport. Redirects are reported, never followed.
  The CLI sends a cloud key only to the official endpoint, as
  [Headless tasks](cli.md#headless-tasks) describes.
- **Failures.** A step that fails ends the turn with `Stop::Provider`,
  and `failure` says why: a missing key or refused endpoint, a request
  that cannot be encoded, a transport failure by kind and phase, a
  redirect, an error status, a success without an event stream, a
  refusal, an incomplete reply, a failure the stream reported, a rate
  limit or overload the stream reported before any output, an overload
  or server error the stream reported once the reply may have begun
  (`Failure::Broken`), a protocol break, a size limit or a body that
  ended early. An error status is
  classified as authentication, rate limit, quota, spending limit,
  context length, invalid request, overload, server error or other, from
  the status and the error's structured code, or its type when it has
  none, in the first 16 KiB of the body. A 5xx whose code or type blames
  the request, such as `invalid_request_error`, `not_found_error` or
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
  [hosts](engine.md#instructions-and-compaction) recover from either.
- **Retries.** A transient failure before any of the reply reached Core
  sends the same request again: status 408, a 429 that is neither a
  used-up quota nor a reached spending limit, 503 and 529, a server or
  gateway error with status 500, 502 or 504 that does not blame the
  request, a rate limit or overload the stream reported before any
  output, and a connection that failed or timed out before the response
  head. One [`Policy`](../../crates/axio-providers/src/provider/retry.rs),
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
  A [compaction](engine.md#instructions-and-compaction)'s summary request is
  sent again by the same policy.

The [tests](../../crates/axio-providers/src/provider/tests.rs) run a loopback
server that replays the synthetic streams in small chunks. One runs the
file tools through three requests (read, edit, answer) and checks every
request's headers and body, the reasoning replay and the byte-stable
prefix. Others cancel during lookup, while waiting for the head and
while reading the body, refuse a redirect and unsafe endpoints, classify
each failure and check that no failure or debug output shows the key.
The [retry tests](../../crates/axio-providers/src/provider/tests/retry.rs)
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
wait. The [planner's tests](../../crates/axio-providers/src/provider/retry/tests.rs)
decide every failure class and check the backoff, the jitter, the
hint's cap, both bounds and `Retry-After` dates against a chosen clock.
No test reads the environment's key or leaves loopback.

## Messages provider

[`Messages`](../../crates/axio-providers/src/provider/anthropic.rs) is the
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
  [compaction](engine.md#instructions-and-compaction) the turn's thinking so far is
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
  `billing_error` is a used-up quota, 529 an overload. A 429 whose
  `error.details.error_code` is `enforced_spend_limit_reached`, in the
  form that only this API uses, is the account's spending limit and is
  not sent again, since Anthropic answers nothing until the limit is
  raised or the next month begins. Its
  `type` is `rate_limit_error`, as for any other limit. An
  `overloaded_error` or `rate_limit_error` event before any content
  block is an overload or rate limit the stream reported. An
  `overloaded_error` event after one, or an `api_error` event at any
  point, broke the reply off, and the reply is sent again as above. The API
  reports a too-long conversation only in its message, a 400
  `invalid_request_error` that says `prompt is too long`, so that
  message is read, as above, and nothing else in it.

The [tests](../../crates/axio-providers/src/provider/tests/anthropic.rs)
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
[Decision 33](../decisions.md#33--web-search-in-axio-desktop) says why it is
off by default and what risk stays. Axio opens no page.

- **The switch.** Desktop keeps it [with the chat](../../apps/desktop/src/agent.rs),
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
  and the [event stream](cli.md#event-stream) carry the item as `web_search`, and
  the record's addresses are checked again when they are read.
- **Commands.** Desktop asks about every command while a turn can search,
  also one the user allowed in the chat, since a page could try to make the
  model run it.
- **Later turns.** They get the answer with its links, as text, and not the
  search or the pages.
- **Cost.** A reply's `web_searches` are priced at $0.01 each on top of its
  tokens. With a ChatGPT plan they have no price and use up the plan.

The tests use made-up replies: [both providers](../../crates/axio-providers/src/provider/tests/web_search.rs),
[the engine](../../apps/cli/tests/cli/runs/web_search.rs) and
[Desktop](../../apps/desktop/src/agent/tests.rs). With an API key, no search has run
against a live provider. With a ChatGPT plan, one request with this search
and no other tool ran on 30 December 2026: OpenAI accepted the index setting
and searched once. The search next to Axio's own tools, and a request that
carries an earlier search of the turn, have not run against the live plan.

## Chat Completions provider

[`Chat`](../../crates/axio-providers/src/provider/chat.rs) runs the
[Chat Completions codec](#offline-chat-completions-codec) for an
endpoint the user defines in [settings](engine.md#settings-and-trust). It shares
the Responses provider's transcript mapping and its request,
cancellation and failure handling.

- **Endpoints.** Requests go to the endpoint's base URL followed by
  `/chat/completions`. A base URL is absolute, without credentials, a
  query or a fragment. A remote endpoint must use HTTPS. A local one, a
  model server on this machine, may use plain HTTP or HTTPS. Its host,
  when an address, must be loopback, and every request is limited to
  loopback in the transport, so a name that resolves elsewhere is
  refused before anything is sent
  ([decision 19](../decisions.md#19--local-model-servers)).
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
  ([PRV-009](../capabilities/providers.md#prv-009--switch-model-mid-session)).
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

The [tests](../../crates/axio-providers/src/provider/tests/chat.rs) replay
the Chat fixtures from the loopback server: a keyless file task across
three requests with every header and body and the byte-stable prefix; a
configured key only in its header; instructions and earlier turns;
reasoning sent back to OpenCode Go within a turn and from earlier turns
only with tools, and never to another endpoint; each
failure class; a redirect with and without a key; a name that resolves
to loopback and one that resolves beyond it; the endpoint rules; and
cancellation while waiting for the head.

## Model registry and usage

The [model registry](../../crates/axio-models/src/models/mod.rs)
answers what a known model accepts and what it costs, and
[usage](../../crates/axio-models/src/usage.rs) records what each reply
spent.

**Catalogue.** A [catalogue](../../crates/axio-models/src/models/catalogue.json)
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

**Lookup.** The [provider choice](cli.md#headless-tasks) looks a model up only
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
([below](engine.md#instructions-and-compaction)): nine tenths of the model's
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
([below](engine.md#settings-and-trust)), or unknown. The endpoint's server
decides how long a reply may be, so the room for one is a quarter of
the window, at most 32,768 tokens, and the threshold is nine tenths of
what is left: 5,400 for a window of 8,000. `Provider::window` gives the
window either way, for [context use](engine.md#instructions-and-compaction), and
`Provider::threshold` the threshold, with the user's
`compaction.thresholds` still first.

**Accounting.** After each step, the host takes the reply's usage from
its provider as a `Spent`: its purpose, `turn` or `compaction`, the
provider, the model, the usage as reported and the estimated cost.
Unreported counts stay unknown. `Totals` sums them per turn and per
session: each count is the sum over the replies that reported it, or
unknown when none did, and the cost is unknown as soon as one reply's
cost is. The session log records each `Spent` as a
[`usage` record](sessions.md#record-format), and `Log::spent` sums every one in a
log, on every branch, since branching does not refund what was spent. A
resumed session starts from that total. A reply cut off by an
interruption or failure reports no usage and is not counted.

The [registry tests](../../crates/axio-models/src/models/tests.rs) price a
reply from a synthetic catalogue against costs worked out by hand,
including cache reads and writes and a reply over a tier, keep unknown
prices and fields unknown, find models by id and alias, refuse a newer
format and each kind of malformed catalogue, work out thresholds with
and without an input limit, and check that every bundled entry has its
limits, a threshold, text input, prices and an official source and
date, and that each Anthropic model with levels says how it thinks. The
[usage tests](../../crates/axio-models/src/usage/tests.rs)
sum totals and keep unreported counts and costs unknown.

## Reasoning levels

[Reasoning](../../crates/axio-models/src/reasoning.rs) is one scale for
every provider: off, minimal, low, medium, high, xhigh and max. The
`--reasoning` flag of `axio ask`, the interactive `/reasoning` command
and the `reasoning` [setting](engine.md#settings-and-trust) choose a level, and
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
has, or why none is sent, and the JSON [result](cli.md#event-stream) has a
`reasoning` field with the level asked for, the level in effect and the
model's levels. A change applies from the next request, and the session
records a [`reasoning` record](sessions.md#record-format) before the request that
first uses it. A changed level changes the request's settings, so the
provider's cache of the earlier prefix no longer applies.

The [level tests](../../crates/axio-models/src/reasoning/tests.rs) check
the names, the order and the nearest level. The codec tests check the
exact bytes of each field, and the
[command tests](../../apps/cli/tests/cli/reasoning.rs) send every level of a
synthetic catalogue to the Responses and Messages APIs from the
loopback server, clamp a level with its notice, send nothing for
unknown levels, an empty list or no choice, let the flag win over the
setting, send an endpoint only the levels it lists, refuse an invalid
level and record each change before the prompt it applies to. They also
check that the same conversation compacts at max but not at the
model's default, since max leaves less room for input, and that a
summary request asks for high at most, with the usual output limit.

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

The [account store](../../crates/axio-providers/src/provider/chatgpt/storage.rs)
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

The [Responses encoder](../../crates/axio-openai/src/request.rs) groups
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
