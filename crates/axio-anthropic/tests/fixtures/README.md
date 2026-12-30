# Messages stream fixtures

Synthetic server-sent event streams in the shape the Anthropic Messages
API sends when `stream` is on, written by hand from its public
[streaming documentation](https://platform.claude.com/docs/en/build-with-claude/streaming).
The codec's [tests](../../src/tests.rs), the runtime's
[provider tests](../../../axio-providers/src/provider/tests/anthropic.rs)
and the [command tests](../../../../apps/cli/tests/cli.rs) of `axio ask` use them;
the last two serve them from a loopback server. None was captured from a
live provider, and they hold no real identifiers, keys, signatures or
output. Each event has its name line, and some carry fields the decoder
ignores.

| File | Contents |
| --- | --- |
| `text.sse` | One text block in three deltas, one splitting a word, a `ping` and usage |
| `thinking.sse` | A signed thinking block in two deltas, a redacted thinking block, then text |
| `read-call.sse` | Signed thinking, then a `read_file` call whose input arrives in four pieces, the first empty |
| `edit-call.sse` | Signed thinking, text, then an `edit_file` call in three pieces |
| `answer.sse` | A final text block, the reply after the edit, with full usage in `message_delta` |
| `calls.sse` | Text and two `read_file` calls |
| `error.sse` | Text cut short by an `error` event |
| `max-tokens.sse` | Text that stops at the output limit |
| `search.sse` | Thinking, text, a web search with two pages, then an answer in three text blocks, one with citations |
| `search-with-call.sse` | Thinking, a web search without its result and a `read_file` call |
| `search-result-first.sse` | The reply after it: the search's result, thinking and a cited answer |
| `search-paused.sse` | A web search whose reply pauses before the result |
| `search-went-on.sse` | The rest of that reply: the search failed, and text says so |

`read-call.sse`, `edit-call.sse` and `answer.sse` are the three replies
of one task that reads `notes.txt`, changes `one` to `two` and answers.
The searches are in the shape of the
[web search tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/web-search-tool),
with made-up pages. Input tokens in each reply add up as the API reports them: uncached
input, cache writes and cache reads are separate counts.
