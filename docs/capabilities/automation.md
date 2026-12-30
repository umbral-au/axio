# Automation

Running Axio without the interactive terminal: one-shot headless runs,
exit codes, JSON results and event streams, the line-delimited RPC mode,
the Agent Client Protocol for editors, embedding and use in CI. Every
mode is a host over the same command and event protocol, as set out
under [Commands and events](../target-architecture.md#commands-and-events)
in the target architecture. Headless behaviour is described under
[Surfaces](../interaction.md#surfaces).

`axio ask`, `--json`, `axio rpc` and `axio acp` are settled by
[decision 7](../decisions.md#7--command-names). Other flags and the
permission modes keep working names until the first terminal release.

| ID | Capability | Core | Stage | Status |
| --- | --- | :---: | --- | --- |
| AUT-001 | Headless one-shot run | ✓ | 04 | Implemented |
| AUT-002 | Stable exit codes | ✓ | 06 | Partially implemented |
| AUT-003 | Several prompts in one invocation |  | 13 | Deferred |
| AUT-004 | Attach files and images from the command line | ✓ | 08 | Planned |
| AUT-005 | Per-run setting overrides |  | 07 | Partially implemented |
| AUT-006 | Headless runs never wait for input | ✓ | 04 | Implemented |
| AUT-007 | Structured JSON result | ✓ | 04 | Implemented |
| AUT-008 | JSON Lines event stream | ✓ | 04 | Partially implemented |
| AUT-009 | Machine-readable output for every command |  | 13 | Planned |
| AUT-010 | Command-line misuse hints |  | 07 | Partially implemented |
| AUT-011 | Version and help output | ✓ | 07 | Partially implemented |
| AUT-012 | Line-delimited JSON RPC mode |  | 10 | Planned |
| AUT-013 | Acknowledge prompt dispositions |  | 10 | Planned |
| AUT-014 | Interface requests over the protocol |  | 10 | Planned |
| AUT-015 | Orderly protocol shutdown |  | 10 | Planned |
| AUT-016 | Typed client for the protocol |  | 14 | Deferred |
| AUT-017 | Signed external control channel |  | 14 | Deferred |
| AUT-018 | Agent Client Protocol server |  | 10 | Planned |
| AUT-019 | Steering over the editor protocol |  | 10 | Research required |
| AUT-020 | Client-supplied tool servers |  | 10 | Planned |
| AUT-021 | Approvals forwarded to the editor |  | 10 | Planned |
| AUT-022 | Session options over the editor protocol |  | 10 | Planned |
| AUT-023 | Editor-buffer file access |  | 13 | Planned |
| AUT-024 | Embeddable agent library |  | 14 | Deferred |
| AUT-025 | Standalone provider library |  | 14 | Deferred |
| AUT-026 | Engine checkpoint and restore |  | 14 | Deferred |
| AUT-027 | Durable sessions across processes |  | 14 | Deferred |
| AUT-028 | Reconnectable event stream |  | 14 | Planned |
| AUT-029 | Execution observation callbacks |  | 14 | Deferred |
| AUT-030 | Terminal interface in a web page |  | 14 | Deferred |
| AUT-031 | Rebrandable command and paths |  | 14 | Deferred |
| AUT-032 | Self-hosted multi-client agent server |  | 14 | Deferred |
| AUT-033 | Chat platform bridge |  | 14 | Deferred |
| AUT-034 | Hands-free voice mode |  | 14 | In progress |
| AUT-035 | Scoped worker command |  | 13 | Planned |
| AUT-036 | CI review workflow |  | 14 | Deferred |
| AUT-037 | Native desktop application |  | 14 | Partially implemented |
| AUT-038 | Declared client capabilities |  | 10 | Planned |
| AUT-039 | Versioned protocol with experimental opt-in |  | 10 | Planned |
| AUT-040 | Published protocol schema |  | 10 | Planned |
| AUT-041 | Attach a second client to a running session |  | 14 | Planned |
| AUT-042 | Reusable task files |  | 13 | Research required |
| AUT-043 | Change record for each mutating turn |  | 14 | Planned |
| AUT-044 | Re-run a change record's checks |  | 14 | Planned |
| AUT-045 | Protocol conformance suite |  | 10 | Planned |
| AUT-046 | Headless and interactive runs emit the same events |  | 05 | Planned |

## AUT-001 · Headless one-shot run

- **Need.** Scripts and CI jobs must run a task without an interactive
  terminal.
- **Behaviour.** `axio ask` runs a prompt given as an argument or on
  stdin. `ask` reads one line. `-p` and `--print` read through EOF as
  one prompt and remove one final LF or CRLF. Each form accepts the
  same options. It never enters raw mode or prompts. The answer goes to stdout
  and diagnostics to stderr. Presentation adapts to whether stdout is a
  terminal.
- **Scope.** One prompt per run.
- **Depends on.** RUN-001, SEC-018
- **Acceptance.**
  1. `axio ask "prompt"` and `axio ask` with the prompt on stdin each run
     one turn against a scripted provider.
  2. Answer text goes only to stdout and diagnostics only to stderr.
  3. A prompt that is empty, not UTF-8 or over the size limit is refused
     with exit code 2, and the refusal does not echo the prompt.
  4. A closed stdout ends the run quietly with exit code 1.
- **Verification.** Unit test; scripted provider fixture
- **Stage.** 04 · **Status.** Implemented for `axio ask` with the
  development-only scripted provider and with the OpenAI Responses
  provider, tested against a loopback server. On a terminal, output
  adapts only by losing escape sequences and controls (SEC-018). Without
  `--json`, each call is reported on stderr in the interactive
  session's words, and with it stderr is unchanged.
  Evidence: `apps/cli/tests/cli.rs`
  `ask_answers_a_prompt_from_the_argument_or_stdin` (statement 1),
  `print_mode_accepts_an_argument_or_one_complete_piped_prompt` (1),
  `print_mode_rejects_invalid_input_after_a_valid_first_line` (3),
  `ask_edits_a_file_through_the_responses_provider_under_its_rules`
  (statements 1 and 2),
  `ask_runs_a_task_that_its_rules_allow`,
  `ask_reports_a_failed_call_with_the_end_of_its_output` and
  `ask_refuses_actions_outside_the_rules_and_says_why` (2),
  `ask_takes_the_first_line_of_stdin_as_sent` (1),
  `ask_refuses_unusable_prompts_without_echoing_them` (3) and
  `ask_stops_quietly_on_a_closed_pipe` (4), with `apps/cli/src/tests.rs`
  `prompt_is_one_bounded_line_of_utf8` and
  `oversize_input_is_rejected_without_reading_to_eof` for the shared
  stdin reader. · **Docs.** [Headless tasks](../architecture.md#headless-tasks)

## AUT-002 · Stable exit codes

- **Need.** Scripts decide what to do next from the exit code.
- **Behaviour.** Exit codes are documented and mean the same in every
  command: 0 success, 1 failure, 2 usage or input error, 130 interrupted.
  A termination signal stops the run with cleanup and a documented code.
- **Scope.** All commands, including `axio ask`, `axio rpc` and the
  Agent Client Protocol server.
- **Depends on.** —
- **Acceptance.**
  1. Success exits 0, a failed run 1, unsupported arguments or input 2,
     and Ctrl+C or SIGINT 130.
  2. SIGTERM and SIGHUP stop the run, release every resource and exit
     with the documented code.
  3. Every command added later passes the same exit code tests.
  4. The codes are listed in the help output or the reference
     documentation.
- **Verification.** Unit test; scripted provider fixture
- **Stage.** 06 · **Status.** Partially implemented: statements 1 and 4
  hold for `axio ask`. With `--strict`, an otherwise successful run exits
  1 for any unsuccessful tool attempt or incomplete cleanup. An interrupt
  still exits 130. See `strict_preserves_the_interrupt_exit_code_and_tool_status`,
  `strict_keeps_completed_edits_when_a_later_command_is_refused`,
  `strict_partial_edits_remain_reviewable_on_interactive_resume`,
  `strict_keeps_failed_attempts_even_after_a_successful_retry`,
  `strict_clean_run_succeeds_and_unsupported_forms_are_usage_errors`
  and the unit test `strict_requires_finished_tools_and_complete_cleanup`.
  Evidence: `apps/cli/tests/cli.rs`
  (`ask_runs_a_task_that_its_rules_allow` for 0,
  `ask_stops_quietly_on_a_closed_pipe` for 1,
  `unsupported_input_fails_without_echoing_it` and
  `ask_refuses_unusable_prompts_without_echoing_them` for 2,
  `interrupting_a_command_stops_its_process_tree_and_still_reports` and
  `interrupting_a_streaming_reply_exits_130_with_a_result` for 130,
  `a_script_can_run_ask_in_the_background_where_interrupts_stay_ignored`
  for a job whose shell ignores SIGINT,
  `provider_errors_are_reported_in_one_line_with_exit_code_1` for
  provider failures, and
  `no_arguments_without_a_terminal_and_help_show_the_same_usage` for the
  codes in the help), `apps/cli/src/interrupt.rs` (`interrupt_after_first_fragment`
  for 130) and `apps/cli/src/interrupt/stdio.rs` (`empty_input`, Ctrl+C before
  `axio ask` reads the first byte of stdin, for 130).
  · **Docs.** [Interruption](../architecture.md#interruption)

## AUT-003 · Several prompts in one invocation

- **Need.** A script may want several prompts in one session.
- **Behaviour.** Not planned. A script can continue a session with a
  second `axio ask`, or queue follow-ups through the RPC mode.
- **Scope.** —
- **Depends on.** AUT-012, RUN-023
- **Acceptance.**
  1. Reconsider if scripts show a need that continuing a session and the
     RPC mode do not meet.
- **Verification.** Manual check
- **Stage.** 13 · **Status.** Deferred · **Docs.** [Commands and events](../target-architecture.md#commands-and-events)

## AUT-004 · Attach files and images from the command line

- **Need.** A headless task often concerns a particular file, log or
  screenshot.
- **Behaviour.** Command-line arguments attach text files or images to
  the prompt. When stdin is piped and a prompt is also given, stdin is
  attached as text.
- **Scope.** Text files from Stage 07; images when image input lands in
  Stage 08.
- **Depends on.** AUT-001, TOOL-001, TOOL-002
- **Acceptance.**
  1. An attached text file appears in the first request with its path.
  2. Piped stdin with a prompt argument is attached as text.
  3. An attachment that is missing or unreadable is refused with exit
     code 2 before any request.
  4. An image attached for a model without image input is refused before
     sending.
- **Verification.** Scripted provider fixture
- **Stage.** 08 · **Status.** Planned · **Docs.** [The prompt editor](../interaction.md#the-prompt-editor)

## AUT-005 · Per-run setting overrides

- **Need.** A script must choose the model, provider, reasoning level or
  permission mode for one run without changing saved settings.
- **Behaviour.** Flags override any setting for a single run. Flags are
  the highest configuration layer and are never written back.
- **Scope.** Settings defined in the schema. A flag can narrow but not
  bypass protected paths or trust.
- **Depends on.** CFG-001
- **Acceptance.**
  1. A model flag changes the model for that run only; the settings file
     is unchanged afterwards.
  2. An unknown setting name is refused with exit code 2 and the closest
     valid name.
- **Verification.** Unit test; scripted provider fixture
- **Stage.** 07 · **Status.** Partially implemented: `axio ask --model`
  (a working name) chooses the model for one run, over `AXIO_MODEL`.
  No settings file exists yet to stay unchanged, and other settings and
  the closest-name hint (statement 2) wait for the settings schema.
  Evidence: `apps/cli/tests/cli.rs`
  `the_json_result_names_the_model_and_sums_its_usage` · **Docs.**
  [Configuration](../target-architecture.md#configuration),
  [Headless tasks](../architecture.md#headless-tasks)

## AUT-006 · Headless runs never wait for input

- **Need.** A CI job that waits for an answer no one can give hangs until
  it times out.
- **Behaviour.** Without a terminal, a run never waits for input. A
  missing model or sign-in prints one stderr line naming the setup
  command and exits 2. Actions outside the rules are refused and
  reported with reasons.
- **Scope.** `axio ask` and any run without a terminal.
- **Depends on.** SEC-004
- **Acceptance.**
  1. With no model configured and no terminal, the run prints one stderr
     line and exits 2.
  2. A scripted edit outside the rules is refused, the file is unchanged
     and the refusal with its reason is in the output.
  3. No headless run reads from the terminal device.
- **Verification.** Scripted provider fixture
- **Stage.** 04 · **Status.** Implemented. With no model configured, or
  a model but no usable key, `axio ask` prints one line naming what to
  set up; no setup command exists yet for it to name. Calls the approval rules do not allow are
  refused with their reason, in the model's tool result and on stderr.
  With no prompt argument and a terminal on stdin, it exits 2 instead of
  reading. Evidence: `apps/cli/tests/cli.rs`
  `ask_without_a_model_prints_one_line_and_exits_2` and
  `ask_without_an_api_key_exits_2_before_reading_anything` (statement 1),
  `ask_refuses_actions_outside_the_rules_and_says_why` (2) and, on Linux
  and macOS, `ask_never_reads_a_terminal` (3) · **Docs.**
  [Launch and first run](../interaction.md#launch-and-first-run),
  [Headless tasks](../architecture.md#headless-tasks)

## AUT-007 · Structured JSON result

- **Need.** Scripts need the outcome of a run in a form they can parse.
- **Behaviour.** With `--json`, the last line of the stream is a result
  object with the final text, model, provider, session id, step count,
  usage, tool calls, refusals and any interruption details. The result
  separates `turn_outcome` from the process `outcome` and reports
  `cleanup` and `strict`. See the CLI test
  `strict_refusals_keep_the_answer_and_distinguish_the_turn_from_the_exit`.
- **Scope.** Every headless run, including failed and interrupted ones.
- **Depends on.** AUT-001, AUT-008
- **Acceptance.**
  1. A successful run's last stdout line parses as a result object with
     every field listed above.
  2. An interrupted run still writes a result with its outcome before
     exiting 130.
  3. A refused action appears in the result's refusals with its reason.
- **Verification.** Scripted provider fixture
- **Stage.** 04 · **Status.** Implemented. With the Responses provider,
  `provider` is `openai`, `model` is the model id and `usage` sums the
  replies' token counts; with the Messages provider it is `anthropic`,
  and with an endpoint from the user's settings the endpoint's name.
  With the development script, `provider` is `script` and `model` and
  `usage` are null. The result also has the turn's estimated `cost` and
  the session's `session_usage` and `session_cost` (RUN-040, RUN-041); a
  cost the registry cannot estimate is null. `reasoning` gives the
  reasoning level asked for, the level in effect and the model's levels
  (PRV-012). Evidence: `apps/cli/tests/cli.rs`
  `json_events_are_keyed_by_item_and_end_with_a_result` and
  `the_json_result_names_the_model_and_sums_its_usage`,
  `apps/cli/tests/cli/usage.rs`
  `a_turn_costs_its_replies_at_the_catalogue_prices_and_the_session_keeps_the_total`,
  `apps/cli/tests/cli/reasoning.rs`
  `a_level_the_model_lacks_becomes_the_nearest_with_a_notice`,
  and `apps/cli/tests/cli/endpoints.rs`
  `a_keyless_local_endpoint_edits_a_file_without_any_key` (statement 1),
  `interrupting_a_command_stops_its_process_tree_and_still_reports` and
  `interrupting_a_streaming_reply_exits_130_with_a_result` on Linux and
  macOS (2), `ask_refuses_actions_outside_the_rules_and_says_why`
  and `deny_rules_win_and_a_chain_needs_every_command_allowed` (3), and
  `reaching_the_step_limit_is_reported_and_fails` and
  `provider_errors_are_reported_in_one_line_with_exit_code_1` for a
  failed run ·
  **Docs.** [Event stream](../architecture.md#event-stream)

## AUT-008 · JSON Lines event stream

- **Need.** Tools that wrap Axio need every step as it happens.
- **Behaviour.** `--json` writes the event stream to stdout as JSON
  Lines, one event per line ending in LF. Events are upserts keyed by
  item id: started, delta and completed. Nothing else is written to
  stdout. The stream is marked experimental until the protocol is
  declared stable, and its fields are documented.
- **Scope.** Turn, item, tool, queue, compaction, retry and result
  events.
- **Depends on.** AUT-001, RUN-006
- **Acceptance.**
  1. Every stdout line of a scripted run parses as one JSON object.
  2. Each item's events share its id and end with a completed event.
  3. A decoder that ignores unknown fields and kinds still reads a
     stream with an added event kind.
  4. The stream's version appears in its first event.
- **Verification.** Unit test; scripted provider fixture
- **Stage.** 04 · **Status.** Partially implemented: statements 1, 2 and
  4 hold for turn, step, item, tool result, refusal, reply usage, retry,
  compaction and result events, documented and marked experimental.
  Statement 3 waits for a decoder of the stream, and queue events for
  the features that emit them. Evidence: `apps/cli/tests/cli.rs`
  `json_events_are_keyed_by_item_and_end_with_a_result`, whose events
  helper parses every line in each JSON test, `apps/cli/tests/cli/usage.rs`
  `a_turn_costs_its_replies_at_the_catalogue_prices_and_the_session_keeps_the_total`
  for `step.usage`, `apps/cli/tests/cli/retry.rs`
  `a_rate_limited_request_is_sent_again_and_the_turn_is_recorded_once`
  for `step.retrying`,
  `a_reply_that_breaks_off_is_discarded_everywhere_and_sent_again` for
  its `broken` and `discarded` fields, and `apps/cli/tests/cli/compaction.rs`
  `crossing_the_threshold_compacts_before_the_next_request_and_reports_it`
  for `compaction.started` and `compaction.completed`, and
  `a_limited_summary_request_is_sent_again_and_its_wait_is_the_compactions`
  for a compaction's `step.retrying` · **Docs.**
  [Event stream](../architecture.md#event-stream)

## AUT-009 · Machine-readable output for every command

- **Need.** Scripts inspect status, sessions, models and settings.
- **Behaviour.** Status, health, configuration, session, model and usage
  commands accept a JSON flag. Inspecting never changes anything.
- **Scope.** Local commands.
- **Depends on.** —
- **Acceptance.**
  1. Each listed command's JSON output parses and has a documented
     schema.
  2. Running an inspection command leaves every file in Axio's
     directories unchanged.
  3. Local commands open no network connection.
- **Verification.** Unit test
- **Stage.** 13 · **Status.** Planned · **Docs.** [Diagnostics](../target-architecture.md#diagnostics)

## AUT-010 · Command-line misuse hints

- **Need.** A mistyped command should say how to fix it.
- **Behaviour.** Unsupported input exits 2 and points to help without
  echoing what was typed. Unknown commands and flags suggest the closest
  match, and common mistakes, such as an unquoted multi-word prompt, get
  a specific hint.
- **Scope.** All commands and flags.
- **Depends on.** AUT-002
- **Acceptance.**
  1. Unsupported arguments exit 2, the message names `--help`, and the
     input is not echoed.
  2. A flag one letter away from a real flag suggests that flag.
  3. An unquoted multi-word prompt gets a hint to quote it.
- **Verification.** Unit test
- **Stage.** 07 · **Status.** Partially implemented: statement 1 holds on
  main. Evidence: `apps/cli/tests/cli.rs`
  (`unsupported_input_fails_without_echoing_it`). · **Docs.** [The prompt editor](../interaction.md#the-prompt-editor)

## AUT-011 · Version and help output

- **Need.** Users and scripts need the installed version and a summary of
  usage.
- **Behaviour.** `--version` and `-V` print the version, with the commit
  for development builds. `--help` and `-h` print grouped commands and
  flags with an example each, generated from the one command registry.
  Both stay local.
- **Scope.** The root command and each subcommand.
- **Depends on.** —
- **Acceptance.**
  1. `--version` and `-V` print `axio` and the package version to stdout,
     write nothing to stderr and exit 0.
  2. `--help`, `-h` and, without a terminal, no arguments print the same
     usage to stdout and exit 0.
  3. A development build's version includes its commit.
  4. Help groups commands and flags and gives an example for each
     command.
- **Verification.** Unit test
- **Stage.** 07 · **Status.** Partially implemented: statements 1 and 2
  hold on main; with a terminal on both stdin and stdout, no arguments
  open the interactive session instead. Statement 3 holds for a build
  made with `just build`, which stamps the commit into `--version`; a
  plain `cargo build` has no build script to find it and shows the
  package version alone. The first screen groups common tasks.
  Command help has options and examples. `axio help COMMAND` and
  subcommand topics match their scoped help (`apps/cli/tests/cli/help.rs`,
  `help_command_shows_the_help_of_a_command_or_subcommand`). Evidence:
  `apps/cli/src/tests.rs` (`the_version_names_the_commit_a_build_was_stamped_with`),
  `apps/cli/tests/cli.rs`
  (`version_matches_the_package`,
  `no_arguments_without_a_terminal_and_help_show_the_same_usage`) and
  `apps/cli/tests/cli/interactive.rs`
  (`no_arguments_open_a_session_only_when_stdin_and_stdout_are_terminals`). · **Docs.** [Launch and first run](../interaction.md#launch-and-first-run)

## AUT-012 · Line-delimited JSON RPC mode

- **Need.** Programs that drive Axio need more than one prompt and need
  to steer, cancel and answer requests.
- **Behaviour.** `axio rpc` accepts JSON Lines commands on stdin and
  writes events and responses on stdout. Commands cover prompt, steer,
  follow up, withdraw a queued message, cancel, answer an approval or
  question, change model, effort or mode, compact, fork, list sessions
  and close.
- **Scope.** The engine's own protocol over stdio.
- **Depends on.** AUT-008, AUT-039
- **Acceptance.**
  1. Each command type has a fixture that sends it and checks the
     response and events.
  2. A malformed line gets an error response naming the line and does
     not end the session.
  3. Requests from the engine, such as approvals, accept only the first
     valid answer.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../target-architecture.md#commands-and-events)

## AUT-013 · Acknowledge prompt dispositions

- **Need.** A client must know whether its prompt started a turn, steered
  the current one or was queued.
- **Behaviour.** Each submitted prompt is acknowledged as started,
  steered into the current turn or queued as a follow-up.
- **Scope.** RPC and the Agent Client Protocol.
- **Depends on.** AUT-012, RUN-022, RUN-023
- **Acceptance.**
  1. A prompt sent while idle is acknowledged as started.
  2. A steer sent during a tool call is acknowledged as steered.
  3. A follow-up is acknowledged as queued and starts a turn after the
     current one ends.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../target-architecture.md#commands-and-events)

## AUT-014 · Interface requests over the protocol

- **Need.** Extensions that ask the user something must work in editors
  and scripts, not only in the terminal.
- **Behaviour.** Extension dialogs and notices become requests and
  notifications in the protocol, with ids, and can be withdrawn. Clients
  that cannot show them answer as unavailable.
- **Scope.** Extension processes.
- **Depends on.** AUT-012, EXT-045
- **Acceptance.**
  1. An extension's question reaches an RPC client as a request with an
     id.
  2. A client that declares no interface support causes an unavailable
     answer, and the extension receives it.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Planned · **Docs.** [Extensions](../target-architecture.md#extensions)

## AUT-015 · Orderly protocol shutdown

- **Need.** Closing a protocol session must not lose work or leave
  processes running.
- **Behaviour.** When stdin closes or a termination signal arrives, Axio
  finishes recording the current step, closes every scope and exits. A
  second signal exits at once, still restoring what it can.
- **Scope.** `axio rpc` and the Agent Client Protocol server.
- **Depends on.** AUT-012
- **Acceptance.**
  1. Closing stdin during a tool call leaves no child process and a
     session log whose last step is recorded.
  2. A second SIGTERM exits within the signal budget.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Planned · **Docs.** [Ownership and cancellation](../target-architecture.md#ownership-and-cancellation)

## AUT-016 · Typed client for the protocol

- **Need.** Programs in other languages want typed methods instead of
  raw JSON.
- **Behaviour.** Not planned now. Bindings follow a real embedding
  consumer.
- **Scope.** —
- **Depends on.** AUT-040
- **Acceptance.**
  1. Reconsider when an out-of-process client commits to using one.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Packages](../target-architecture.md#packages)

## AUT-017 · Signed external control channel

- **Need.** Another program may want to send prompts to a running Axio.
- **Behaviour.** Not planned. RPC, the Agent Client Protocol and the
  later socket transport cover external control.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider if a client cannot own the Axio process and the
     background service does not meet its need.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Background service and remote clients](../target-architecture.md#background-service-and-remote-clients)

## AUT-018 · Agent Client Protocol server

- **Need.** Editors that speak the Agent Client Protocol should be able
  to use Axio.
- **Behaviour.** Axio serves the Agent Client Protocol over stdio as an
  adapter over its own events. It implements version 1 first: initialise,
  authentication, session create and load, prompts with streamed updates,
  cancellation, commands and setup errors. Later protocol versions and
  session list, resume, fork and close follow as the protocol defines
  them. Axio's events are shaped so that version 2 needs no engine
  change ([decision 16](../decisions.md#16--agent-client-protocol-version)).
- **Scope.** Version 1 first.
- **Depends on.** RUN-001, SES-001, AUT-008
- **Acceptance.**
  1. A recorded client exchange for version 1 initialise, new session,
     prompt and cancel passes against Axio.
  2. Cancelling a prompt ends the turn with a cancelled stop reason and
     leaves no child process.
  3. An unsupported protocol version is refused during initialise with an
     error naming the supported versions.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Planned · **Docs.** [10 · Integrations](../roadmap.md#10--integrations)

## AUT-019 · Steering over the editor protocol

- **Need.** Editor users want to correct the agent mid-turn, as terminal
  users can.
- **Behaviour.** To be decided. Version 1 of the Agent Client Protocol has
  no steering method. Open question: offer steering as an experimental
  extension method now, or wait until the protocol defines it?
- **Scope.** The Agent Client Protocol server.
- **Depends on.** AUT-018, RUN-022
- **Acceptance.**
  1. A decision is recorded.
  2. If offered, a client learns whether the steering was delivered or
     dropped.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Research required · **Docs.** [Commands and events](../target-architecture.md#commands-and-events)

## AUT-020 · Client-supplied tool servers

- **Need.** Editors pass their own tool servers to the agent for a
  session.
- **Behaviour.** Model Context Protocol servers supplied by the client
  when it creates a session are connected for that session. Servers from
  the user's own settings join only when the user opts in.
- **Scope.** The Agent Client Protocol server.
- **Depends on.** AUT-018, EXT-008
- **Acceptance.**
  1. A server passed at session creation is available in that session
     and not in another.
  2. Without the opt-in, servers from user settings are not started.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Planned · **Docs.** [Extensions](../target-architecture.md#extensions)

## AUT-021 · Approvals forwarded to the editor

- **Need.** An editor user must approve actions in the editor.
- **Behaviour.** Permission requests, with diffs for edits, go to the
  editor client. The approval binds to the exact action and file content
  as in the terminal, and a stale request is withdrawn.
- **Scope.** The Agent Client Protocol server.
- **Depends on.** AUT-018, SEC-001
- **Acceptance.**
  1. An edit outside the rules produces a permission request with its
     diff.
  2. If the file changes before the client answers, the request is
     withdrawn and nothing is written.
  3. A declined request writes nothing.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Planned · **Docs.** [Review and permission](../interaction.md#review-and-permission)

## AUT-022 · Session options over the editor protocol

- **Need.** Editor users choose the model, reasoning level and mode.
- **Behaviour.** Clients read the available options and choose the
  provider, model, reasoning level and permission mode. The choices are
  stored with the session.
- **Scope.** The Agent Client Protocol server.
- **Depends on.** AUT-018
- **Acceptance.**
  1. A client lists the options before choosing.
  2. A chosen model is used for the next request and stored with the
     session.
  3. Choosing a looser permission mode needs the same confirmation as in
     the terminal.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../target-architecture.md#commands-and-events)

## AUT-023 · Editor-buffer file access

- **Need.** An editor may hold unsaved changes that the agent should see
  and edit.
- **Behaviour.** When the client offers file access, Axio's read, write
  and edit tools go through the editor's buffers. The change ledger still
  records hashes and the stale-read guard still applies.
- **Scope.** Clients that offer file access.
- **Depends on.** AUT-018, TOOL-010
- **Acceptance.**
  1. A read returns the buffer's unsaved content.
  2. An edit to a buffer changed since the read is refused as stale.
- **Verification.** Scripted provider fixture
- **Stage.** 13 · **Status.** Planned · **Docs.** [Tools](../target-architecture.md#tools)

## AUT-024 · Embeddable agent library

- **Need.** Applications may want Axio's engine inside their own
  process.
- **Behaviour.** Not planned now. Embedding packages and bindings for
  other languages follow a real embedding consumer. The engine stays
  free of runtime dependencies so this stays possible.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider when an embedding consumer commits to it.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Packages](../target-architecture.md#packages)

## AUT-025 · Standalone provider library

- **Need.** Other programs may want Axio's wire formats on their own.
- **Behaviour.** Not planned now. The wire-format package has no I/O and
  could be published, but a package is extracted only when a second
  consumer needs it.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider when a second consumer needs the wire formats.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Packages](../target-architecture.md#packages)

## AUT-026 · Engine checkpoint and restore

- **Need.** An embedder may want to save a conversation to bytes and
  restore it later.
- **Behaviour.** Not planned now. Sessions already persist through the
  session log.
- **Scope.** —
- **Depends on.** AUT-024
- **Acceptance.**
  1. Reconsider with AUT-024.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Sessions and persistence](../target-architecture.md#sessions-and-persistence)

## AUT-027 · Durable sessions across processes

- **Need.** A host may want a new process to continue an interrupted
  turn.
- **Behaviour.** Not planned now. Resume already continues from the last
  committed step without rerunning actions.
- **Scope.** —
- **Depends on.** AUT-024, RUN-043
- **Acceptance.**
  1. Reconsider with AUT-024, with an authorisation check on hand-off.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Sessions and persistence](../target-architecture.md#sessions-and-persistence)

## AUT-028 · Reconnectable event stream

- **Need.** A client that disconnects should catch up without missing
  events.
- **Behaviour.** Events carry the session log's sequence numbers. A client
  reconnecting through the background service names the last number it
  saw and receives every later event.
- **Scope.** The socket transport of the background service.
- **Depends on.** AUT-041, SES-001
- **Acceptance.**
  1. A client that reconnects from sequence number N receives every event
     after N once, in order.
  2. A number older than the retained range gets a snapshot followed by
     live events.
- **Verification.** Scripted provider fixture
- **Stage.** 14 · **Status.** Planned · **Docs.** [Background service and remote clients](../target-architecture.md#background-service-and-remote-clients)

## AUT-029 · Execution observation callbacks

- **Need.** Embedders want to trace model requests and tool calls.
- **Behaviour.** Not planned now. The event stream and the opt-in local
  trace cover observation.
- **Scope.** —
- **Depends on.** AUT-024
- **Acceptance.**
  1. Reconsider with AUT-024.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Diagnostics](../target-architecture.md#diagnostics)

## AUT-030 · Terminal interface in a web page

- **Need.** Running the terminal interface in a browser.
- **Behaviour.** Not planned. It is not a terminal-first need.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider if a concrete user need is recorded after the terminal
     workflow is a reliable daily tool.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Deliberately later](../vision.md#deliberately-later)

## AUT-031 · Rebrandable command and paths

- **Need.** Forks may want their own command name and paths.
- **Behaviour.** Not planned. It serves forks rather than users.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider only if a maintained downstream distribution asks for
     it.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Distribution](../target-architecture.md#distribution)

## AUT-032 · Self-hosted multi-client agent server

- **Need.** A personal server hosting sessions for web, terminal and
  desktop clients.
- **Behaviour.** Axio Desktop uses a local CLI process per agent turn.
  Each keeps its record and answers in a private folder, so an app that
  did not start a turn can follow it, answer it and stop it.
  A server remains deferred until a client needs persistent shared access.
  Attaching multiple clients to one session is covered by AUT-041.
- **Scope.** —
- **Depends on.** AUT-041
- **Acceptance.**
  1. Reconsider when a client needs access across machines.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Deliberately later](../vision.md#deliberately-later)

## AUT-033 · Chat platform bridge

- **Need.** Starting sessions from chat channels.
- **Behaviour.** Not planned. Team features are deliberately later.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider with team features.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Deliberately later](../vision.md#deliberately-later)

## AUT-034 · Hands-free voice mode

- **Need.** Dictate a prompt or ask about work without sending a turn.
- **Behaviour.** Hold a key in the prompt or the scratchpad to dictate, or
  choose dictation or a question with a button before speaking. Dictation
  edits only the focused draft. Words that arrive after the draft changed
  are kept in memory to copy and are never inserted. Every desktop build
  has dictation. It uses a speech model on the device, which Axio
  downloads only after a click, checks against a fixed size and checksum
  and removes on request. macOS can dictate without it. The
  [text rules](../../apps/desktop/dictation/src/text.rs) drop fillers and
  spoken corrections, write marks by name, use the user's own words and
  Australian, British or American spelling, and fit the result to the
  text around the cursor. Their
  [tests](../../apps/desktop/dictation/tests/text.rs) use typed transcripts,
  not real speech.
  [Key tests](../../apps/desktop/src/dictation_key.rs) tell the key from a
  shortcut, [session tests](../../apps/desktop/src/voice.rs) cover taps, late
  words and a changed draft, and the
  [key trial](../../apps/desktop/tests/window/dictation.rs) holds it in a
  hidden window without a microphone.
  [Recording tests](../../apps/desktop/dictation/src/listen.rs) feed made-up
  sound through release, cancellation, time limit and a microphone that
  goes away. [Model tests](../../apps/desktop/dictation/tests/model.rs) refuse
  short and changed files, [download tests](../../apps/desktop/src/speech_model.rs)
  stop, fail, retry and remove, and [helper tests](../../apps/cli/src/speech_model.rs)
  follow redirects from a local server. A question can read status, show the
  selected or sole running turn in a project, or ask to stop the selected
  turn. Free-form
  questions can start a local conversation with optional spoken replies.
  Speech cannot start a provider turn or confirm an action. An explicit
  launch opt-in allows manual submission of an idle draft through the
  same confirmation as the regular app. [Shortcut tests](../../apps/desktop/src/keys.rs)
  separate this action from holding a voice control. Voice setup reports
  local prerequisites without opening the microphone. The spoken rendering
  abbreviates long answers and directs the listener to the chat for code
  and tables. It leaves the transcript and follow-up context intact.
  [Playback tests](../../apps/desktop/src/conversation.rs) exercise short and
  standard output. [Session tests](../../apps/desktop/src/voice.rs) check that
  waiting for playback persists across turns without disabling later
  sessions when the preference changes. The
  [voice window trial](../../apps/desktop/tests/window/voice_settings.rs) checks mute,
  reply length, cancellation feedback and hiding unsupported interruption controls with generated
  input and no active audio device.
  [Session tests](../../apps/desktop/src/voice.rs) cover keyboard interruption
  and a time limit that finalizes dictation once without acting on a
  partial question. The [speech trial](../../apps/desktop/tests/SpeechTrial.swift)
  exercises the interval between a physical release and the window event.
- **Scope.** [Dictation](../../apps/desktop/README.md#dictate-into-a-prompt) is in
  every desktop build. Questions, conversations and spoken replies need the
  optional [integrated build](../../apps/desktop/README.md#local-voice-in-the-regular-app),
  which starts in agent mode. Showing the voice controls never starts capture.
  Separate trials use generated speech by default. Using a
  microphone requires an explicit opt-in and a visible hold or an explicitly
  started foreground conversation. macOS asks for the microphone only
  after a click on the offer to do so. On Linux and Windows the OS controls device access.
  No background listening, screen capture or cloud fallback.
- **Depends on.** AUT-037
- **Acceptance.**
  1. Insert a final transcript at the original selection as one undoable
     edit. Cancel without changing text. Reject late or misdirected results.
  2. Answer status questions from speech and text using this window’s
     agents. Keep actions separate from generated text. Confirm a stop manually and
     recheck the exact turn before interrupting it.
  3. Keep only recent completed exchanges in the local model context.
     Display streaming text. Speak only finished replies, honour mute and
     ignore late results after cancellation or a change of chat.
  4. In hands-free mode, finish a turn after a pause. In the original
     focused chat, allow speech to interrupt playback with visible mic
     state and echo cancellation. Pause playback on probable voice onset,
     resume if unconfirmed and keep the beginning of the follow-up.
     If voice processing is unavailable, wait until playback finishes.
     Accept a spoken stop, Escape or a click. Never initiate agent controls.
  5. Verify opt-in capture, interruption, consent for the destination
     and the absence of silent fallbacks on a physical microphone.
- **Verification.** Run `./apps/desktop/check.sh --voice-local` for the
  [event tests](../../apps/desktop/src/voice.rs), [scripted turns](../../apps/desktop/src/agent/tests.rs),
  [native edits](../../apps/desktop/tests/TextViewUndo.m),
  [generated speech](../../apps/desktop/tests/SpeechTrial.swift),
  [conversation state](../../apps/desktop/src/conversation.rs) and
  [on-device round trip](../../apps/desktop/tests/ConversationTrial.swift).
  [Portable trial tests](../../apps/desktop/src/local/tests.rs) check PCM,
  cancellation and release, source selection, refusal of components
  resolved inside opened projects and context transport on Windows and
  Linux. [Local generation](../../apps/desktop/src/local/output.rs)
  checks partial text, process exit and invalid or oversized replies.
  [Interruption tests](../../apps/desktop/src/local/duplex.rs) cover first-word
  retention, false starts, audio drift and replayed text. Run the
  [Linux audio checks](../../apps/desktop/README.md#windows-and-linux-local-voice-trial)
  for generated voices with delayed echo and dummy playback. Without a
  paired echo filter the portable adapter waits through playback.
  [Batch recognition](../../apps/desktop/src/local/batch.rs) bounds speech in
  memory and pipes audio to an explicitly configured local process.
  Hands-free decoding can start after 300 ms of quiet. Continuing speech
  invalidates the partial attempt, including when a single batch contains
  the rest of the phrase and the final pause. Clear speech can end after
  about 720 ms of quiet on the Mac and Whisper paths. The Vosk adapter
  retains the loaded model for about five idle minutes. Tests exercise
  cancellation, model expiry and late input without microphone access.
  Run `./apps/desktop/check.sh --models` for [offline recognition, conversation
  and synthesis](../../apps/desktop/src/local/model_trial.rs) using installed
  models. The optional echo check also tests first-word preservation
  through transcription. Verify speech quality, timing and hardware
  separately per platform.
  On macOS run `./apps/desktop/check.sh --speech` to measure the response to generated
  speech on silent playback, including batched input and false starts.
  [Setup tests](../../apps/desktop/src/speech.rs) check launch modes and polling
  cadence. [Speaker tests](../../apps/desktop/src/conversation.rs) cover link
  labels, fenced code, Unicode and truncation.
  These cover 1–4 where installed assets allow. Check 5 separately with
  an authorised microphone before release. The speech model has recognised
  generated speech on a Mac. It has not been run on Windows or Linux yet.
- **Stage.** 14 · **Status.** In progress · **Docs.** [Dictate into a prompt](../../apps/desktop/README.md#dictate-into-a-prompt)

## AUT-035 · Scoped worker command

- **Need.** CI jobs want a run limited to named tools, declared paths and
  a step count, with a machine-readable outcome.
- **Behaviour.** A headless run takes a list of tools, read and write
  scopes and a step limit. It refuses anything outside them and returns
  JSON with the diff and every refusal.
- **Scope.** Headless runs.
- **Depends on.** AUT-007, TOOL-028, SEC-004, RUN-002
- **Acceptance.**
  1. A write outside the declared write scope is refused and listed in
     the result.
  2. The run stops at the step limit and reports it.
  3. The result includes the full diff of every change.
- **Verification.** Scripted provider fixture
- **Stage.** 13 · **Status.** Planned · **Docs.** [Permissions and containment](../target-architecture.md#permissions-and-containment)

## AUT-036 · CI review workflow

- **Need.** Reviewing pull requests automatically in CI.
- **Behaviour.** Not planned now. Posting to a hosting service is an
  outward action, and `axio ask --json` can be called from any CI
  workflow.
- **Scope.** —
- **Depends on.** AUT-007
- **Acceptance.**
  1. Reconsider when the headless interface is declared stable.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Surfaces](../interaction.md#surfaces)

## AUT-037 · Native desktop application

- **Need.** Ask about a project, review agent actions and edit in one window.
- **Behaviour.** Keep conversations, unsaved edits and up to four terminal
  tabs per project. Confirm before sending. Use the CLI's session store
  and show whether a turn completed, stopped or failed, what each tool
  step acted on and why a turn failed.
- **Scope.** Local macOS, Windows and Linux source builds and development
  archives. Packaging for distribution is separate. Windows and Linux share the
  [Rust text surfaces](../../apps/desktop/src/portable/mod.rs) and
  [editing tests](../../apps/desktop/src/portable/model.rs). Native gates exercise
  [terminal integration](../../apps/desktop/src/terminal/tests.rs), recovery and
  the matching engine. Windows uses a per-tab pseudoconsole and DPAPI.
  Native platform checks and interactive accessibility testing remain
  necessary before release.
- **Depends on.** AUT-007, AUT-008
- **Acceptance.**
  1. Stream and interrupt turns, resume the same session and refuse agent
     shell commands and writes by default.
  2. Retain unsaved files across switches and detect conflicting disk edits.
  3. Run, resize and interrupt a separate manual terminal in each project.
  4. Find and reopen saved sessions in the window after restart.
  5. Find next and previous matches in a file, review or conversation
     without losing the reading position to a streaming reply. Start
     Find from selected text in the editor or review.
  6. Search commands and open project files by name and line. Recall a
     question in its own chat without replacing an edited draft. Search
     loaded prompts and jump back to the latest reply.
  7. Switch, close and reopen files. Refresh clean files after external
     changes and keep unsaved text on conflict. Replace matches as
     one undoable edit. Save and recover a draft copy on
     request without sending or overwriting a working file.
  8. Resize the terminal, select output and search a stable copy of
     retained rows without typing into the shell.
  9. Show the latest agent turn per open chat, elapsed time and
     unread results. Opening activity never sends or stops a turn.
  10. Find text across visible files and unsaved edits. Step across
      matching lines, resume the search per project and refresh stale
      results before switching files. Quick Open revisits recent tabs
      and preserves a keyboard selection through the background scan.
      Show logical line numbers, indent
      selected lines and continue the current indentation on Return.
  11. Ask before keeping local recovery copies for one project. Restore
      prompts without sending and file edits without saving. Respect
      external changes and let the user remove copies or close a project.
  12. Navigate to a one-based line and column from the editor, Quick
      Open or a file link. Count composed characters. Return to earlier
      selections across tabs within a project, including intact lines
      shifted by edits elsewhere. Reject stale or ambiguous locations
      without switching files. Filter declarations and headings in
      the open buffer, including unsaved edits. Select the symbol by
      keyboard or mouse and refuse choices from an earlier revision.
      In the Rust editor, move and
      select across wrapped rows, group consecutive typing and deletion,
      and keep paste and dictation separate in the undo history.
  13. For an explicitly reviewed turn, show the exact command or full
      hunk, confirm each action separately, reject stale answers and
      report individual tool outcomes. Respect existing denials. Once the
      turn was asked to stop, run nothing on a yes, whoever gave it. Refuse
      a hunk over 1 MiB or with characters that do not show, and give the
      model and the user each a reason they can act on. In a turn that
      works without asking, never refuse a hunk for its length. If it has
      to wait, say how many lines are not shown and confirm it twice.
     Let the user allow one command in one chat after showing all of it.
     Run it again only when its text is the same, mark each such run, keep
     deny rules in force and forget it with the chat.
  14. Add selected file text to a draft as one undoable edit. Search
      this folder's saved prompts explicitly, including follow-ups.
  15. Let the user opt into tab and pane recovery separately from draft
      copies. Keep pending agent reviews reachable across projects.
  16. Create a file without overwriting an existing path. Inspect staged,
      unstaged or eligible untracked text without changing the index.
  17. Run two separately confirmed read-only chats per project. Keep
      reviewed actions exclusive, stop only the selected run and filter
      Activity by running turns, pending reviews or unread replies.
      Jump to the next unread reply across collapsed projects.
  18. Jump from a patch to a matching saved line and add a complete
      preview to a draft as one undoable edit without sending.
  19. Change text size between 85% and 150% while retaining editable
      text, undo history and search queries. Resize the shell grid and
      recover the size when restoring a saved layout.
  20. Browse projects, chats and files with one Tab stop per list.
      Move focus without opening an item and use Return to open it.
      Expand sibling folders in place. Reveal the active file and
      refresh the tree without replacing drafts or stealing focus.
      Expose the visible terminal text to accessibility clients.
  21. Page through this folder's saved chats and prompt search results.
      Reveal earlier messages and jump to the matching question even
      when an earlier reply quotes it. Page through large transcripts
      without replacing the current draft or changing recall order.
      Step through matches across pages of this chat, including earlier
      replies. Preserve the current page on no match or cancellation.
  22. Review separate edits with the surrounding source intact. Keep
      markers in the margin, outside the searchable and selectable text.
      Preserve draft undo when returning to the editor.
  23. Remember the pins, archive choices and names that the user gives
      chats, independently of drafts and without a setting to find first.
      List pinned chats when a project opens. Require an explicit history
      request before displaying other saved chats and preserve session logs.
  24. Offer per-folder shortcuts only by request. Resume a project and
      its selected saved chat without starting work or replacing a draft.
      Allow forgetting a shortcut separately from deleting recovery data.
      Item 65 is a separate choice that covers every open project.
  25. Check edited files for conflicts before saving the batch. Combine
      separate edits in memory and preserve undo. Keep unsaved tabs during
      bulk cleanup. Let users switch wrapping and colour common source tokens.
  26. Queue follow-ups within a chat and require the usual review before
      sending a loaded draft. Filter Activity by queue presence. Search
      and reorder only within the current queue, reject stale choices and
      protect nonempty drafts.
  27. Show a searchable, read-only list of keyboard shortcuts from this
      build. Preserve Settings focus and filtering when switching wrapping.
  28. Offer a fresh comparison of all changes after the latest turn
      writes a file. Ignore links for old turns, pending writes or other
      chats.
  29. Close a project without removing shortcuts or recovery copies. Keep
      presentation preferences, draft recovery and queued messages under
      independent controls. Restore queues paused, without overwriting
      a draft. Resolve a missing editor file without replacing new content.
  30. Create a folder, move a file with its unsaved buffer or permanently
      delete a clean file after confirmation. Check paths and file identity.
  31. Choose the model and reasoning per chat. Distinguish retry output,
      declines, blocks, errors and stops. Show reported usage and cost.
  32. Route composed input to the focused shell once. Verify the local
      archive against its build and open an unpacked app with its own CLI.
      The app must draw its first window and keep running.
  33. Keep drafts while retrying, confirm removal of a selected follow-up
      and refresh a saved transcript without replacing live turns. Keep
      reviews usable during model checks and identify missing tool results.
      Protect open copies of missing files. Rank abbreviated filenames
      and handle CRLF in bracketed paste.
  34. Save or explicitly discard an edited tab on close. Reject stale
      decisions. Keep Find open on save, replace only a selected match
      and return focus to the file for Undo after Replace all. Protect
      unsent questions when a turn fails to start.
  35. Keep a terminal selection with its text in scrollback. If it is
      lost, leave the clipboard unchanged. Keep controls within a short
      window and let keyboard users read and answer Linux confirmations.
  36. Combine several separate edits on either side without writing.
      Undo and redo the result together with its selection and disk
      version. Recognize identical external saves without rewriting.
      Protect files that become unavailable during close or removal.
      Preserve reading position across tabs and respect code and line
      boundaries in the portable editor.
  37. Keep the chosen file and match through delayed scans, line and
      column edits and the switch from Find to Replace. Discard stale
      choices. Page through long lists using the keyboard.
  38. Resume each project's saved chat without displacing new drafts.
      Identify recovered follow-ups waiting for a saved chat. Reopen
      a closed file past an unavailable one and keep the reading position
      when another tool inserts lines above it.
  39. Keep the reading position and selection in each open conversation.
      Follow changes to the reply without selecting unrelated words.
      Keep explicit Find and navigation requests ahead of incoming text.
  40. Add selected live or frozen terminal output to the current chat
      draft in one undoable step. Keep the selection separate from
      clipboard operations. Refuse a missing, lost or stale selection,
      likely credentials, invisible formatting and oversized prompts.
  41. Open a selected terminal location from the grid or a Find snapshot.
      Support a modifier click on a leading diagnostic in the live grid.
      Check the painted text and reject stale or clipped locations.
      Validate the file and position before leaving the current editor.
      Preserve the draft, file edits, Undo and editor navigation history.
  42. Insert a project-relative file name at the prompt caret, over
      selected text or in place of an explicit `@prefix`. Accept an
      optional line and column. Leave the prompt editable without
      attaching file contents, opening an editor or sending a turn.
      Cancel stale picks and make each insertion one undoable edit.
  43. Move an unsent project prompt to another open, idle chat with
      an empty prompt. Preserve the cursor and undo history. Keep each
      chat's settings and follow-ups in place. Refuse stale choices,
      keep recovery age and priority, and never send during the move.
  44. Narrow file, review and project searches by case and whole words.
      Apply the same rules to counts, navigation and replacement. Cancel
      pending project choices when filters change and restore each
      search's filters when opening its results. Keep conversation and
      terminal searches independent.
  45. Move, duplicate and comment source lines in the current file.
      Follow the selected text through Undo and Redo without changing
      disk. Reject stale choices and respect composed characters, local
      line endings and the boundary at the start of the next line.
  46. Preview replacements on listed project search lines. Let the user
      exclude files and review the edit count before applying. Check all
      selected drafts and files again. Keep changes in unsaved tabs with
      per-file undo and a way to reverse the latest batch.
  47. Switch existing local Git worktrees, each with its own state.
      Confirm before opening another folder and recheck its repository,
      branch and commit. Keep drafts, tabs and running work in their
      folder.
  48. Quote an added or removed line in the current draft with its
      comparison, file and line number. Refuse stale choices, preserve
      Undo and require a separate send.
  49. Count chats needing attention in the window title. Signal new
      reviews and unread results when inactive, with an option to
      silence the signal. Count unread failures in collapsed projects.
      Filter Activity by failed or blocked turns, including read results.
  50. Keep up to four terminal tabs per project. Drain hidden shells,
      count all running shells when closing and confirm before stopping
      a running tab. Reject actions for a replaced or inactive shell.
  51. Optionally decline one reviewed action with a confirmed instruction
      for the agent. Leave the draft and other reviews alone. Reject
      duplicate fields and refuse notes attached to approvals.
  52. Include saved replies only on explicit request. Identify the speaker
      and show a short redacted excerpt. Discard stale results and
      navigate to the matching page on the active branch.
  53. Let the user choose a local branch or current commit for a new
      task worktree. Confirm the exact branch, commit and destination.
      Recheck before writing. Leave the source checkout and index alone.
  54. Compare tracked files with the merge base of a chosen local branch.
      Keep each comparison in its project and refuse stale patch choices.
  55. Confirm staging or unstaging a whole file in its current comparison.
      Warn before replacing a separately staged version. Allow it for
      any file whose patch can be paged through in full, and otherwise
      say why in place of the button.
  56. Confirm a local commit after reviewing the staged paths, message,
      identity and branch. Leave other changes on disk and never push.
      Compare again just before writing. Name the first file that stops
      the commit and count the others, before a message is typed too.
  57. Name terminal tabs and show two shells side by side. Scroll either
      shell and send input to the selected shell only. Keep both tabs
      alive when the window narrows or the user leaves the split.
  58. Review file edits from the latest saved turn in an open chat.
      Confirm the listed restores and deletions, refuse a stale session
      or changed target and keep commands and staged changes separate.
  59. Drop up to 16 project files into a project prompt. Insert only
      relative names in one undoable edit. Reject the entire list if
      any name is unsafe. Leave newer edits untouched and never send.
  60. Search recent commits by title, date or ID. Inspect a commit
      against its first parent without changing the index or working
      tree. Keep historical patch and line choices bound to that commit.
  61. Read a long patch in pages of 400 lines. Keep an unchanged patch
      open at its page after a refresh and close a changed one. Limit
      line comments to the open page, and adding a whole patch to a
      draft to patches that fit on one page. Show only the first page of
      a file that may hold credentials. Compare a long file as exactly
      as a short one, within a fixed number of steps. Past that the
      patch may be longer but still leads from the old text to the new
      one.
  62. On macOS and Linux, give agent commands and Git hooks the PATH of
      the user's own shell when the app inherits only system folders.
      Take no other variable, never hold up the window and never run a
      turn with the short PATH before the shell answers. Open terminals
      as login shells with startup files and the user's SSH agent, or as
      clean shells by choice. Keep the app's other variables out of both,
      and the agent out of the PATH lookup and clean shells.
  63. Send queued follow-ups in order, one after each turn that finishes,
      also in chats off screen. Pause after a failed or stopped turn, a
      refused action, an unknown outcome or a failed send, and when the
      user stops a message that waits. Wait for
      reviews, dialogs, an edited message and other turns in the folder.
      Never widen a permission, change a draft or send a recovered
      message before the user starts the queue.
  64. Send an unsent prompt in a new task worktree after one review of
      the branch, commit, folder and permission. Suggest a free name
      that holds no path or likely credential. Say when changes stay
      behind, or settings that may hold the project's own rules. Keep the prompt
      in its chat until the engine starts, and send nothing if the user
      moved on.
  65. Offer one choice, off by default, to open each launch where the
      last window stopped. Return the open projects in order with their
      saved chat, tabs, layout and unsent drafts, and list the other open
      chats with how each ended and whether it was read. Start no work and
      write no project file. Say what is kept, where and for how long, and
      offer to delete it. Offer the choice again when closing would lose
      work that it can copy. Survive a crash, skip and name a folder that
      does not open, and leave the list to the first window.
  66. Show a turn's text, steps and command output in the order they
      arrived, also once it ends. Fold long runs of finished reads and
      searches into one line and the output of a command that succeeded.
      Always show a step that did not end well. Never fold where the user
      reads, and say when more steps ran than are listed.
  67. Show why a command failed. Keep indentation, paths, commits and test
      names, and show the first and last lines of long output with the
      rest one step away. Hide every shape of secret that the engine or
      Desktop knows, before shortening, and hide what cannot be told from
      one.
  68. Keep shortcuts and menu commands working after a click removes the
      control that was clicked. Move the keyboard to the open file, or to
      the prompt, only when its old place is gone. Save an edited file
      that another pane covers and name it.
  69. Open Changes with tracked and new files in one list, and say of each
      whether it is new, changed or deleted. Count what the list leaves
      out and call a project unchanged only if nothing was. Follow an
      agent's writes without a timer or a second Git reader. Keep the open
      patch, page, scroll position and focus, and hold back a newer patch
      of the file being read.
  70. Keep what a person looks at or points at in place. A message, a
      longer prompt or a pane beside the chat moves neither the prompt's
      buttons nor the end of the chat, and a row read further up stays on
      screen. A file opened in Changes stays under the pointer although
      the one above it closes. Say to the person, not to the model, why a
      step was blocked, and offer to change what a **Read only** chat may
      do. Find projects, chats and settings in Commands.
  71. Save or remove a built-in provider's API key in the window, from the
      clipboard and only when asked. Keep it where `axio auth set` does,
      never show it and never pass it as an argument or a variable. Offer
      it when a prompt or a finished turn lacks the key, and keep the
      draft. Say when the provider's variable comes first.
  72. List a project and its open worktrees under one heading, in one
      order for the screen and the keyboard. Name a worktree's chat by
      its branch there, by project and branch in Commands, in Activity
      and in the question about agents at work, and show the branch
      beside the prompt before sending. Keep a row for a worktree with
      unsaved edits, an open terminal or copies to recover. Start new
      chats in the main folder unless asked otherwise. Only one in the
      same folder may do what the chat on screen may, and an unused chat
      without a row keeps no permission. Close the project with its
      worktrees after one question, or none of them. Read the relation
      from Git's records without starting Git, save nothing about it and
      open no folder because of it. Without its main folder, or with
      records that belong to another one, a worktree is a project of its
      own. Each folder keeps its own files, terminals, drafts and one
      writer at a time.
  73. Give a chat one state, with the same word, mark and colour in the
      sidebar, in Activity, in Commands and in the window's status. Show
      the most urgent one and speak all of them. Mark how a turn ended
      until it was seen, then keep only the word of one that did not
      finish. Say that Axio can't tell about a turn it cannot read, never
      that it runs or is done. Never show the text of a draft.
- **Verification for 73.** [State tests](../../apps/desktop/src/state.rs) go
  through every kind of turn with and without a draft, a queue and a busy
  folder. They cover seen and unseen failures, a turn from another version
  while it works and after it ended, and chats that the last window left.
  They fix the place, mark and colour of each state and count each chat
  once. [Agent tests](../../apps/desktop/src/agent/tests.rs) check that a
  question ends with its turn and that a failure shows before the engine is
  gone.
  A [row test](../../apps/desktop/src/ui/picker.rs) compares Activity with the
  sidebar, and [theme tests](../../apps/desktop/src/theme.rs) hold the marks to
  a contrast floor. No automated test looks at the drawn marks.
- **Verification for 72.** [Group tests](../../apps/desktop/src/group.rs) read
  records that Git wrote, for named, detached and nested worktrees and a
  submodule, and refuse copied, moved and altered ones and links to a
  name with hidden characters. They cover the order of the list, unused
  chats and what they may do, saved chats and writers in two folders.
  [Agent tests](../../apps/desktop/src/agent/tests.rs) let the engine write in
  both at once. [Recovery tests](../../apps/desktop/src/drafts/tests.rs)
  close a group whole or not at all, without stopping the worker that
  saves drafts, and [place tests](../../apps/desktop/src/drafts/place/tests.rs)
  restore one from a list that says nothing about it and know when the
  next window is full. [Picker tests](../../apps/desktop/src/picker.rs) cover
  the names. The [window trial](../../apps/desktop/tests/window/worktrees.rs)
  walks and folds the list, starts chats in both folders, checks that no
  permission comes back with an unused one and closes them.
  74. Push the branch of a project and open its pull request through the
      person's own signed-in `gh`, after a review of what leaves the
      computer and where it goes. Refuse a remote whose addresses for
      reading and pushing name different repositories. Check commit,
      addresses, hook, account and what GitHub says about the repository
      again and push the branch up to that commit.
      Count as new what neither the branch nor the main branch has there
      now. Report pushing and opening as two results. Never force, delete
      or push tags. Never open two for one branch. Show the state, the
      checks with their commit and what stands in the way. Open only the
      page of that pull request and pages of its repository. Ask GitHub
      nothing before the first click in a project, and unasked at most
      once a minute after it. End open questions with their project. Never
      read the token.
- **Verification for 74.** [Pull request tests](../../apps/desktop/src/changes/pull_request/tests.rs)
  use a made-up `gh` and a bare repository. They cover signing out half
  way, strange and endless answers, different addresses for reading and
  pushing, a remote that moved, an account or repository that is another
  one after the review, a stop before and after a push arrived,
  and a pull request that was opened although `gh` failed. They run on
  macOS and Linux. The tests of [addresses](../../apps/desktop/src/changes/pull_request/remote.rs),
  [hooks](../../apps/desktop/src/changes/pull_request/hook.rs) and
  [late answers](../../apps/desktop/src/changes/pull_request/control.rs) run on
  Windows as well. [Pace tests](../../apps/desktop/src/changes/pull_request/pace.rs)
  use a made-up clock. The [window trial](../../apps/desktop/tests/window/pull_requests.rs)
  opens one, pushes another commit, reads a failed check and closes the
  project during a look. Nothing has been tried against GitHub itself yet,
  and no push has been tried on Windows.
  75. Remove a worktree without losing work. First account for every file
      and commit in it, and say whether all of it is saved elsewhere, what
      is only there, or that Axio cannot tell. Remove a saved one after one
      question, one with work of its own after a second that lists it, and
      never one that is in use, locked or unclear, or the main folder.
      Move the folder to the system's Trash and never delete it. Name
      apart what only Git's record of the worktree holds, since that goes
      for good. Count an ignored file as work, unless the main folder has
      the same one or its folder says that a tool makes it again. Show
      whole names on request, and never call a shortened list complete.
      Look again at the last moment and keep the folder if anything
      changed. Set Git's record aside, compare it byte for byte with that
      look and only then delete it. Keep the branch and run no program of
      the repository. List a worktree whose folder is gone, and offer to
      remove only its record while nothing is at its place. If a removed
      folder comes back, say that Git no longer knows it and show the
      command that makes it a worktree again, but don't run it. Windows is
      not covered yet, and there Axio removes neither folder nor record.
  76. Set up a new worktree as the user chose for the project: copy chosen
      files that Git ignores and run one command. Take neither from the
      repository, and keep names and the command but never what a file
      holds. Name all of it in the review, copy only what the review
      showed and show each step. Stop the command and its process group
      when it ends, on a cancel and when Axio quits, and have the system
      hang up on it if Axio crashes. Send the prompt only when all of it
      worked or the user says so, and only while the folder, branch,
      commit and project settings are the ones that were agreed to. Keep
      the prompt until the engine says that the turn began, and keep prompt
      and worktree after a failure. Let no new set-up replace one that
      waits for a decision. After a cancel, move the folder to the Trash
      only if Axio made it itself, nothing else was written into it and the
      system says that no program of the user works in it. After a restart,
      name a worktree whose set-up did not finish, and never run its
      command again unasked.
- **Verification for 76.** [Set-up tests](../../apps/desktop/src/changes/worktrees/setup/tests.rs)
  copy between real worktrees and refuse links, tracked, large and existing
  files, and files that changed after the review. They run commands that
  fail, flood their output, ignore being stopped, leave children behind
  and ask on the terminal, one that was cancelled before or during its
  start and one whose app is killed. A command starts in the folder that
  was checked, also if another one has its name by then.
  [Task tests](../../apps/desktop/src/changes/worktrees/task.rs) keep a folder
  that somebody else made a moment earlier.
  [Record tests](../../apps/desktop/src/changes/worktrees/made.rs) cover a
  folder that was moved, replaced, switched, committed to or given other
  settings, there or in the main folder, and accept only what Axio copied.
  [Store tests](../../apps/desktop/src/drafts/setup.rs) cover private storage,
  two windows and secrets in a command. [Note
  tests](../../apps/desktop/src/drafts/unfinished.rs) tell a folder whose set-up
  did not finish from a later one at its place.
  [Picker tests](../../apps/desktop/src/picker/setup.rs) cover the choices, the
  steps and what each state offers. The
  [window trial](../../apps/desktop/tests/window/worktree_setup.rs) sends a
  prompt after a set-up, after one that failed and from another chat, but
  not into a folder on another branch or one that took its place, which it
  doesn't open either. It keeps the prompt when the engine cannot start,
  and cancels one set-up before and after it wrote a file. It finds the
  mark of an unfinished one in the list.
- **Verification for 75.** Tests for [folders](../../apps/desktop/src/changes/worktrees/remove/tests/folder.rs)
  and [records](../../apps/desktop/src/changes/worktrees/remove/tests.rs) use
  real repositories. They cover each kind of work that either can hold
  alone, folders that must stay, links that lead out, and a file,
  staged change, commit or other folder that appears at each step of the
  removal. They also cover a move that fails, a record that is left or set
  aside after a crash, and one whose commits, unfinished operation or
  settings change between two looks. Two tests kill a second process of
  Axio at each step and find every file and record whole. [Tests for a
  folder that comes back](../../apps/desktop/src/changes/worktrees/lost/tests.rs) run the shown
  command with real Git, also when the branch is in use elsewhere, has
  moved on or is gone, and compare every file. [Trash tests](../../apps/desktop/src/changes/worktrees/trash.rs)
  move folders into one that stands in for the Trash. One test calls the
  real system and runs only in CI.
  [Picker tests](../../apps/desktop/src/picker/removal.rs) cover the questions
  and what this window still does in a folder. One
  [window trial](../../apps/desktop/tests/window/worktree_trash.rs) removes a
  worktree and the record of another, and keeps them after Return, an
  unsent message, a late file and a project that cannot close. It also puts
  a removed folder back. The [other](../../apps/desktop/tests/window/worktree_removal.rs)
  removes the records of two worktrees whose folders are gone. Both check
  the refusal where Axio removes nothing.
  77. Show Activity as a page in place of the chat, as one list grouped by
      what each chat needs. Open and close it with the same button or key,
      or close it with Escape, and leave the chat, its draft, its panes
      and the keyboard as they were. Never answer a question from it, never
      open it by itself over a question, and never send a draft that it
      hides. Keep search and filters one step away.
- **Verification for 77.** [Page tests](../../apps/desktop/src/ui/activity.rs)
  put every kind of turn in one group, include turns whose project is not
  open and keep the text of drafts and queues out of what is shown and
  spoken. [Key tests](../../apps/desktop/src/keys.rs) cover Escape with and
  without a list above the page. The
  [window trial](../../apps/desktop/tests/window/reopen.rs) opens the page over a
  draft, closes it in each way, moves through the list, searches, tries to
  send and opens the chat that waits. The
  [agents trial](../../apps/desktop/tests/window/agents.rs) checks that a page
  restarts the time to read a question and does not cover one at launch.
  78. Tell the user through the system when an agent needs them, failed or
      is done, each only once they switched it on. Ask for the system's
      permission only after that press, and say what to do if it is
      refused. Never name a chat, project, file or command and never repeat
      an agent's words. Say nothing about the chat on screen, a turn
      somebody asked to stop or what a turn had done before Axio followed
      it, and nothing twice. Join what happens within two seconds. With
      every switch off, look at no chat and ask the system nothing. Open
      the chat on a click only while it still is what the notification
      said, and Activity otherwise, but never end anything the user does
      for it, nor change a chat. Take a notification away once something it
      says is over, where the system can.
- **Verification for 78.** [Notification
  tests](../../apps/desktop/src/notify/tests.rs) go through each rule with
  made-up chats and a made-up clock: once for each question and turn,
  silence for the chat on screen and for a turn that was stopped here or
  elsewhere, several in one, outdated clicks and text without a word from a
  chat with a hostile name. Recovered turns are read from their real files,
  up to where each record ended and past it. With a made-up system they
  cover yes, no and no answer, answers that come late or out of order, a
  permission taken back, that nothing asks without a press, that nothing
  runs with every switch off, a click that has to wait, and the offer. On a
  Mac they also check that a program that is not an app never calls the
  system's notifications, and that the newest look counts. [File
  tests](../../apps/desktop/src/drafts/notifications.rs) cover the saved choice
  and files that are damaged or from a newer version. The [window
  trial](../../apps/desktop/tests/window/notify.rs) goes from the offer to the
  rows, a late refusal, a notification and a click that waits for typed
  text, a search and a recording, also with a made-up system. No automated
  test shows a real notification or the question from macOS. Windows shows
  none yet.
- **Verification for 71.** [Key tests](../../apps/desktop/src/api_key.rs) cover
  what counts as a key, where one comes from and the pipe to the helper.
  On Linux they also save and remove a made-up key with the engine, and
  the [window trial](../../apps/desktop/tests/window/agents.rs) does so in the
  dialog. [Model tests](../../apps/desktop/src/choice/tests.rs) and
  [agent tests](../../apps/desktop/src/agent/tests.rs) cover when Axio offers
  it.
- **Verification for 70.** The [reading trial](../../apps/desktop/tests/window/reading.rs)
  opens a pane and lengthens the prompt with both text renderers. The
  [interaction trial](../../apps/desktop/tests/window/interaction.rs) measures
  the buttons with and without messages and presses the empty part of the
  prompt box. The [window trial](../../apps/desktop/tests/window/changes.rs)
  opens one long file after another. [Agent tests](../../apps/desktop/src/agent/tests.rs)
  cover blocked steps and [picker tests](../../apps/desktop/src/picker.rs) what
  Commands finds.
- **Verification for 69.** [Snapshot tests](../../crates/axio-git/src/changes.rs)
  cover new, deleted and unindexed files, hidden and withheld ones, a
  repository inside the project, full lists and the same screening as in
  the untracked view. [Page tests](../../apps/desktop/src/changes/place.rs)
  cover a refresh under an open patch. [Agent tests](../../apps/desktop/src/agent/tests.rs)
  cover which steps count as writes. The
  [window trial](../../apps/desktop/tests/window/changes.rs) runs scripted
  turns with Changes open and checks the list during a turn, the row on
  screen, keyboard focus, a file that changes again and a view chosen
  during a refresh.
- **Verification for 68.** The [window trial](../../apps/desktop/tests/window/clicks.rs)
  clicks through Changes, the editor, the sidebar and a narrow window with
  both text renderers, then saves and opens Commands by shortcut. It
  checks that a refresh leaves the keyboard in the prompt, the terminal, a
  picker and a button that stays. The [agent trial](../../apps/desktop/tests/window/agents.rs)
  does the same after Stop. A [project test](../../apps/desktop/src/project.rs)
  covers which file Save writes. What VoiceOver says when the keyboard
  moves has no automated test.
- **Verification for 67.** [Output tests](../../apps/desktop/src/agent/redact/tests.rs)
  hold a table of lines that must show and one of secret shapes that must
  not, also behind slashes, file endings and exempt names. Random keys
  with slashes are never taken for a path there. They also cover private
  keys across the cut, long lines and the limits. The
  [reading trial](../../apps/desktop/tests/window/reading.rs) opens and closes
  the middle of a long output in both renderers.
- **Verification for 66.** [Agent tests](../../apps/desktop/src/agent/tests.rs)
  cover the order during and after a turn, a reply sent again, code
  block links, folding, output and steps past the limit. [Project tests](../../apps/desktop/src/project.rs)
  count Find matches in that order. The [reading trial](../../apps/desktop/tests/window/reading.rs)
  ends a read under a reader and opens long output in both renderers. The
  [native conversation test](../../apps/desktop/tests/TranscriptView.m) checks
  that opening output keeps the page and the chosen link.
- **Verification for 65.** [Place tests](../../apps/desktop/src/drafts/place/tests.rs)
  cover consent, the lease, expiry, altered lists, order, skipped folders,
  a clock that moves back, the link between a draft and its chat, and
  deletion. The
  [window trial](../../apps/desktop/tests/window/place.rs) starts the app
  six times across a quit, a crash, an interrupted launch, a missing
  folder, a second copy and an explicit folder. It sends before a chat
  has loaded, quits with a draft that is not copied and turns the choice
  off both ways, also for closed projects.
  Folders that hang rather than fail have no automated test.
- **Verification for 64.** [Task tests](../../apps/desktop/src/changes/worktrees/task.rs)
  cover suggested names, names in use, uncommitted changes and settings
  that stay behind, also when Git is told to pass over them. [Review tests](../../apps/desktop/src/picker/launch.rs)
  check the text and when a remembered permission is dropped. The
  [window trial](../../apps/desktop/tests/window/launch.rs) runs a scripted
  engine through sending, cancelling, renaming, a name taken late, a
  missing engine, moving to another chat and a remembered permission
  whose rules stay behind. The [history trial](../../apps/desktop/tests/window/history.rs)
  covers a failed model check.
- **Verification for 63.** [Queue tests](../../apps/desktop/src/work/queue/tests.rs)
  cover each kind of ending, edited and dropped messages, recovered
  queues, a busy folder and a chat without a permission. They also check
  that a message is in its turn's folder before it leaves the queue, and
  that this folder stays until the message is back in the queue's copy.
  [Agent tests](../../apps/desktop/src/agent/tests.rs) cover a stop that comes
  too late and a refusal hidden by a tool error. The
  [window trial](../../apps/desktop/tests/window/access.rs) sends off screen
  beside two drafts and from another project. It also covers Stop, an open
  dialog, a changed provider, a refused action and an engine that cannot
  start. The
  [history trial](../../apps/desktop/tests/window/history.rs) keeps a message
  that is taken back or fails the model check.
- **Verification for 62.** [Shell tests](../../apps/desktop/src/shell/tests.rs)
  cover startup noise, hangs, failures, unusable entries and withheld
  variables with fake and installed shells. [Terminal tests](../../apps/desktop/src/terminal/tests.rs)
  check startup files, the clean shell and the bundled setup check. The
  [window trial](../../apps/desktop/tests/window/access.rs) runs a turn that
  needs a tool from a startup file. The [package check](../../apps/desktop/package.py)
  starts the Mac app with Finder's PATH.
- **Verification for 61.** [Comparison tests](../../crates/axio-git/src/lines.rs)
  apply the shown change of thousands of made-up pairs to the old text,
  compare the counts of files of up to 20,000 lines with Git's and bound
  the steps for texts of 100,000 lines that are hard to compare.
  [Page tests](../../crates/axio-git/src/changes/pages.rs)
  cover line numbers, page limits, credentials in either version and the
  same counts in every view of a long file. [Place tests](../../apps/desktop/src/changes/place.rs)
  cover late choices and refreshed and moved files. The [changes trial](../../apps/desktop/tests/window/changes.rs)
  opens three small edits in a file of 3,000 lines. The [window trial](../../apps/desktop/tests/window/worktrees.rs)
  pages from the keyboard, refreshes and checks the rows drawn, scroll
  position and controls at 100% and 150% text size.
- **Verification for 60.** [History tests](../../crates/axio-git/src/changes/history.rs)
  cover merges, initial commits, missing parents, scoped history,
  executable bits, empty files and sensitive text. The [window trial](../../apps/desktop/tests/window/worktrees.rs)
  checks stale choices, focus, patch context and unavailable Git writes.
- **Verification for 59.** [Path tests](../../apps/desktop/src/picker/paths.rs)
  cover links, exclusions, ordering and size limits. [Native tests](../../apps/desktop/tests/TextViewUndo.m)
  check drag types, marked input and stale selections. The [window trial](../../apps/desktop/tests/window/paths.rs)
  exercises both editors with synthetic drops, Undo and a newer draft.
- **Verification for 58.** [Engine tests](../../apps/cli/tests/cli/desktop.rs)
  cover stale versions, later edits, a replaced folder, line endings
  and torn logs. [Agent tests](../../apps/desktop/src/agent/tests.rs) check
  that a new turn expires the link. The [window trial](../../apps/desktop/tests/window/editor.rs)
  checks preview, cancellation, a concurrent edit and confirmed removal.
- **Verification for 57.** [Tab tests](../../apps/desktop/src/work/terminals.rs)
  check name validation, shell identity, restart, focus order and close.
  The [terminal trial](../../apps/desktop/tests/window/output.rs) checks
  naming, pointer focus, marked text, scrolling and narrow layouts.
- **Verification for 55 and 56.** [Staging tests](../../apps/desktop/src/changes/stage.rs)
  check path scope, partial staging, filters and stale plans. [Commit tests](../../apps/desktop/src/changes/commit.rs)
  check copied worktree records, hidden changes, hooks, diverging results
  and the file that a refusal names. [Review tests](../../apps/desktop/src/changes/review.rs)
  stage and commit a patch of several pages, refuse it after a later edit
  on its last page and check the reason for each file that is refused.
  The [changes trial](../../apps/desktop/tests/window/changes.rs) stages such a
  patch with its button and commits it.
  The [portable window trial](../../apps/desktop/tests/window/worktrees.rs)
  cancels and confirms each action in a disposable checkout.
- **Verification for 53 and 54.** [Task tests](../../apps/desktop/src/changes/worktrees/task.rs)
  cover collisions, changed plans, filters and dirty projects.
  [Branch tests](../../crates/axio-git/src/changes/branches.rs) cover divergent
  histories and stale branches. The [window trial](../../apps/desktop/tests/window/worktrees.rs)
  checks branch selection, cancellation and opening the confirmed folder.
- **Verification for 51 and 52.** [Review tests](../../apps/cli/tests/cli/desktop.rs)
  cover decisions and tool results. The [workspace trial](../../apps/desktop/tests/window/reopen.rs)
  exercises cancellation and stale confirmations. [Search tests](../../apps/desktop/src/saved/matches.rs)
  and the [history trial](../../apps/desktop/tests/window/history.rs) check
  excerpts, scope and opening the matching reply.
- **Verification for 50.** The [terminal trial](../../apps/desktop/tests/window/output.rs)
  exercises selection, background exit, restart, stale controls, marked
  input, closing and the four-tab limit.
- **Verification for 49.** [Attention tests](../../apps/desktop/src/attention.rs)
  cover transitions and title counts. [Preference tests](../../apps/desktop/src/drafts/preferences.rs)
  and the [window trial](../../apps/desktop/tests/window/reopen.rs) exercise
  the setting. The desktop controls how a signal appears.
- **Verification for 48.** [Change tests](../../apps/desktop/src/changes.rs)
  check the line and chat identity and screen the text.
  The [window trial](../../apps/desktop/tests/window/reopen.rs) quotes both
  sides, rejects a hidden line and undoes the insertions without sending.
- **Verification for 47.** [Repository tests](../../apps/desktop/src/changes/worktrees.rs)
  exercise Git records and changed destinations. The
  [window trial](../../apps/desktop/tests/window/worktrees.rs) covers branch
  search, confirmation, cancellation and switching with unsaved edits.
- **Verification for 46.** [Replacement tests](../../apps/desktop/src/picker/search/replace.rs)
  exercise stale and linked files, filters, Unicode, line endings and
  size limits. The [window trial](../../apps/desktop/tests/window/project_replace.rs)
  checks keyboard and pointer input, changed previews, previous edits,
  undo and unchanged disk contents in both editors.
- **Verification for 45.** [Line edit tests](../../apps/desktop/src/project/lines.rs)
  cover mixed endings, comment styles, selection direction and size.
  The [window trial](../../apps/desktop/tests/window/lines.rs) checks shortcuts,
  Commands, Find, review and unsaved edits in both editors.
  [Native](../../apps/desktop/tests/TextViewUndo.m) and
  [portable](../../apps/desktop/src/portable/model.rs) tests cover composition,
  indentation and undo history.
- **Verification for 44.** The [window trial](../../apps/desktop/tests/window/precision.rs)
  checks pointer and keyboard input, replacement focus, narrow layout,
  review, undo, stale clicks and pending project searches in both editors.
  [Project tests](../../apps/desktop/src/picker/search.rs) cover unsaved edits
  and disk. [AppKit](../../apps/desktop/tests/TextViewReview.m) and
  [portable](../../apps/desktop/src/portable/model.rs) tests check Unicode,
  identifier boundaries, overlapping candidates and replacement size.
- **Verification for 43.** [Picker tests](../../apps/desktop/src/picker/transfer.rs)
  cover duplicate names, eligibility and deliberate selection.
  [Project tests](../../apps/desktop/src/project.rs) check whitespace, titles
  and queued messages. [Recovery tests](../../apps/desktop/src/drafts/tests.rs)
  check the storage limit, expiry and reopening. The [window trial](../../apps/desktop/tests/window/transfer.rs)
  exercises keyboard and mouse moves, cancellation, stale input, cursor
  position, Undo and Redo in both editors.
- **Verification for 42.** [Path tests](../../apps/desktop/src/picker/paths.rs)
  cover token boundaries, Unicode, visible names and the 64 KiB limit.
  The [window trial](../../apps/desktop/tests/window/paths.rs) checks the
  shortcut and pointer, Escape, focus, Undo and Redo, and an edit made
  while a file scan is pending in both text renderers.
- **Verification for 41.** [Project tests](../../apps/desktop/src/project/diagnostic.rs)
  cover diagnostic formats, Unicode columns, unsaved content, unavailable
  positions, linked files and project boundaries. [Terminal tests](../../apps/desktop/src/terminal/tests.rs)
  exercise wrapped and evicted selections, resizing, erased history and
  Unicode positions. The [window trial](../../apps/desktop/tests/window/output.rs)
  checks direct clicks, pointer movement and changed terminal output.
  It opens a location from an expanded shell, checks the visible row, uses
  Back and Forward and opens a snapshot match while the live selection
  points elsewhere. It checks Undo and clicks both controls at 150%
  text size in a 730 × 470 window. It checks that the buttons fit
  and leave room for the longer Windows shell name.
- **Verification for 40.** [Terminal tests](../../apps/desktop/src/terminal/tests.rs)
  cover wrapped and wide text, scrollback, evicted rows, partial credential
  selections, blank cells, hidden characters and byte limits.
  The [output trial](../../apps/desktop/tests/window/output.rs) exercises
  keyboard and pointer input in both renderers with a disposable shell.
  It checks the exact draft, focus, Undo, a changed live screen, a
  refreshed snapshot, a changed Find query, a chat switch and a pending
  confirmation. The tests use synthetic output.
- **Verification for 39.** The [reading trial](../../apps/desktop/tests/window/reading.rs)
  checks a 120-paragraph conversation in both renderers. It switches
  chats and projects, changes status, inserts a tool step, replaces
  selected words and tests Find and Jump to latest during updates.
  The portable trial also injects a wheel event before repaint.
  [Position tests](../../apps/desktop/src/transcript/reading.rs) cover long
  selections, duplicate lines and combining marks. The [history trial](../../apps/desktop/tests/window/history.rs)
  opens Find during a pending restore and checks the selected chat and focus.
- **Verification for 38.** The [history trial](../../apps/desktop/tests/window/history.rs)
  resumes two projects while typing in one. The [queue tests](../../apps/desktop/src/drafts/queues/tests.rs)
  check counts before consent and after opening the matching chat.
  The [navigation trial](../../apps/desktop/tests/window/navigation.rs)
  checks tab order, selection, Back and Forward, then inserts 20 lines
  above the visible row of a 400-line file and checks the row and cursor
  independently. [Project tests](../../apps/desktop/src/project/navigation.rs)
  cover missing files, history limits, Unicode, unchanged lines after
  edits, line ends, repeated braces and duplicate destinations.
  They also verify that search still
  rejects stale results.
- **Verification for 37.** The [navigation trial](../../apps/desktop/tests/window/navigation.rs)
  runs with both the portable editor and native macOS text views.
  It checks Return during a scan, cancelling by editing or moving focus,
  mouse clicks on old rows, replacement across files, Undo and page keys.
  [Picker tests](../../apps/desktop/src/picker.rs) check positions and ranking.
  [Project search tests](../../apps/desktop/src/picker/search.rs) check the
  retained buffer after Undo and the next match after an edit.
- **Verification for 36.** The [editor trial](../../apps/desktop/tests/window/editor.rs)
  checks scrolling, double-click selection, word deletion, Undo, Save All
  and draft recovery. The [native undo test](../../apps/desktop/tests/TextViewUndo.m)
  checks the disk version after switching files, typing, Undo and Redo.
  The [interaction trial](../../apps/desktop/tests/window/interaction.rs)
  deletes files during three kinds of confirmation and checks the
  workspace keeps the last copy.
- **Verification for 35.** [Terminal tests](../../apps/desktop/src/terminal/tests.rs)
  cover output during a drag, wide characters, fixed rows, full history
  and replaced text. The [interaction trial](../../apps/desktop/tests/window/interaction.rs)
  exercises small scrolls and the Linux dialog in a hidden window, tests
  cancelled file decisions and checks the drawn layout at minimum height.
- **Verification for 34.** The [editor trial](../../apps/desktop/tests/window/editor.rs)
  switches focus, undoes a bulk replacement, changes a file during a
  close decision and repeats save and discard. [Draft tests](../../apps/desktop/src/drafts/tests.rs)
  recover a failed question and a newer draft separately. The
  [macOS Quit test](../../apps/desktop/tests/Quit.m) routes system quit
  requests through a window that can refuse to close.
- **Verification for 33.** [Window trials](../../apps/desktop/tests/window/reopen.rs)
  check stale queue removal and retry while keeping a draft. The
  [history trial](../../apps/desktop/tests/window/history.rs) checks refresh,
  switching chats and declining an action during a local model check.
  [Agent tests](../../apps/desktop/src/agent/tests.rs) cover lost results after
  the visible step limit. [Recovery tests](../../apps/desktop/src/drafts/tests.rs),
  [filename tests](../../apps/desktop/src/picker/quick.rs) and
  [terminal tests](../../apps/desktop/src/terminal/tests.rs) cover the file,
  ranking and paste cases.
- **Verification.** For 29–32, [queue recovery tests](../../apps/desktop/src/drafts/queues/tests.rs)
  check restart, conflicts, expiry and deletion. [Preference tests](../../apps/desktop/src/drafts/preferences.rs)
  cover the separate settings file. [File tests](../../apps/desktop/src/project/manage.rs)
  check moves, links and changed destinations. [Model tests](../../apps/desktop/src/choice/tests.rs)
  and [agent tests](../../apps/desktop/src/agent/tests.rs) exercise the offline
  catalogue and result stream. [Terminal tests](../../apps/desktop/src/terminal/tests.rs)
  cover keys and shutdown. The window trial checks quit before a recovery
  tick, composed input on Unix and focus changes. [Archive tests](../../apps/desktop/tests/test_package.py)
  check contents and launchers, and the launch check against made-up apps
  that hang, end early, crash, say something else or leave a child behind.
  [Report tests](../../apps/desktop/src/first_window.rs) cover when the app
  reports its first window and in which words. The [Desktop workflow](../../.github/workflows/desktop.yml) runs
  the window and development package checks on desktop changes, after
  each merge and before a release.
  For 24–28, [window trials](../../apps/desktop/tests/window/resume.rs)
  start without a project, resume both kinds of shortcut, keep file focus
  during delayed history loading, reject forgotten entries and hold a
  follow-up through a scripted review. They also exercise shortcut lookup,
  Settings focus and queue selection. [Picker tests](../../apps/desktop/src/picker.rs)
  check coverage of the active keymap and exclusion of unsent words from
  Activity. [Transcript tests](../../apps/desktop/src/transcript.rs) gate the
  comparison link on a successful write and the editor trial
  checks the resulting Git view. [Recovery tests](../../apps/desktop/src/drafts/tests.rs)
  cover process loss, retention, queue exclusion and delayed writes after
  a newer save or a change of recovery mode.
  [Editor trials](../../apps/desktop/tests/window/editor.rs) exercise wrapping,
  bulk save, reopening and undoing combined edits. [Project tests](../../apps/desktop/src/project.rs)
  cover preflight failure, identical external saves and queue bounds.
  [Combination tests](../../apps/desktop/src/project/merge.rs) cover moved
  blocks, repeated lines, conflicting insertions and mixed line endings.
  The [navigation trial](../../apps/desktop/tests/window/navigation.rs) checks
  selection, Undo and Redo and a second disk change in both editors.
  [Syntax tests](../../apps/desktop/src/syntax.rs)
  check offsets in Unicode source. [AppKit tests](../../apps/desktop/tests/TextViewUndo.m)
  check that temporary styling and wrapping preserve selection and undo.
  For 23, the [restart trial](../../apps/desktop/tests/window/history.rs)
  checks a pinned name beyond page one, resetting the name, leaving
  the archive during a restore, reopening a chat and deleting the
  settings. [Storage tests](../../apps/desktop/src/drafts/tests.rs) cover
  isolation, a full list, an incomplete answer from the engine, a clock that
  moves back, conflicts, deletion and sensitive names.
  For 22, [line comparison tests](../../crates/axio-git/src/lines.rs)
  reconstruct both versions after distant edits. The
  [native review test](../../apps/desktop/tests/TextViewReview.m) checks
  source text, margin marks, line endings, search and private pasteboard
  output. The [window trial](../../apps/desktop/tests/window/reopen.rs)
  checks selection, the read-only review and undo after switching back.
  For 21, the [history trial](../../apps/desktop/tests/window/history.rs)
  browses 53 sessions by keyboard and checks stale queries, draft
  preservation, a 410-part conversation, paging through a split reply,
  finding an older question and recalling recent prompts. It also
  checks Find across styled replies, keyboard focus, cancellation and
  a new reply. [Navigation tests](../../apps/desktop/src/find/pages.rs)
  check wraparound across empty pages and new turns. The
  [history reader tests](../../apps/desktop/src/saved.rs) check a bundled
  engine export above 4 MiB, page boundaries, identity, roles and format
  changes. [Rendering tests](../../apps/desktop/src/transcript.rs) keep
  fragments inert and reject stale links.
  For 19–20, the [window trial](../../apps/desktop/tests/window/reopen.rs)
  exercises zoom, selection, undo, picker focus, layout recovery,
  long lists, nested folders, pointer activation and folder-aware file
  creation. [File tree tests](../../apps/desktop/src/project/tree.rs) check
  listing limits, folder removal, links and collapsed edits. Unix window
  runs check the actual shell grid and a delayed file creation.
  macOS runs inspect the fixture’s accessibility tree for Send, row
  position and terminal contents. [Editor tests](../../apps/desktop/tests/TextViewUndo.m)
  and [reply tests](../../apps/desktop/tests/TranscriptView.m) cover native text sizing.
  For 17, [adapter tests](../../apps/desktop/src/agent/tests.rs)
  run two scripted engine processes, check separate sessions, reject
  overlap with reviews and interrupt only one child.
  [Activity tests](../../apps/desktop/src/picker.rs) keep the selection and
  query when the list changes. For 18, [navigation tests](../../apps/desktop/src/changes.rs)
  cover stale and dirty files, Unicode line breaks and incomplete previews.
  For 15–18, the [window trial](../../apps/desktop/tests/window/reopen.rs)
  exercises Settings, simultaneous reviews, stale decisions and file
  creation, filters Activity, undoes an inserted patch, jumps to a
  changed line and checks recovery in a second process.
  [Layout tests](../../apps/desktop/src/drafts/tests.rs) cover opt-in, stale
  updates, malformed records, expiry, disk changes and linked files.
  A [Git test](../../apps/desktop/src/changes.rs) separates staging from later
  edits. [Others](../../crates/axio-git/src/changes.rs) check ignore rules and
  verify the index stays unchanged.
  For 13, the [engine tests](../../apps/cli/tests/cli/desktop.rs)
  and [adapter tests](../../apps/desktop/src/agent/tests.rs) cover decisions,
  stale files, interrupted reviews, failed commands and default denials.
  Both sides reject invisible controls in commands, diffs and paths.
  The engine tests also check a hunk of exactly 1 MiB, a longer one and
  the reason for each refusal. [Turn tests](../../apps/cli/tests/cli/runs.rs) check
  a longer change in a turn that works without asking, alone and while it
  waits, and that a stop wins over a yes
  (`a_stop_wins_over_a_yes_that_comes_with_it` and
  `a_turn_that_decides_alone_allows_nothing_once_it_is_stopped`).
  [Record tests](../../apps/desktop/src/agent/run/tests.rs) read the
  longest hunk with every byte escaped, refuse part of one in a reviewed
  turn and end a turn whose event is too long. The
  [window trial](../../apps/desktop/tests/window/agents.rs) reads a shortened
  review, cancels it and approves it with the second question. It also
  allows a command, which runs again without a question until that is taken
  back. The adapter tests repeat it with one more space, inside a longer
  command, as text of a file and against a deny rule.
  For 14, the [window trial](../../apps/desktop/tests/window/reopen.rs) checks
  selection and undo. [Saved history tests](../../apps/desktop/src/saved.rs)
  check prompt search, export and folder scope.
  Run `./apps/desktop/check.sh` on each desktop platform.
  Use `--voice-local` for the optional offline adapter. The
  [scripted agent tests](../../apps/desktop/src/agent/tests.rs),
  [editor tests](../../apps/desktop/src/project.rs) and
  [PTY tests](../../apps/desktop/src/terminal/tests.rs) cover 1–3.
  [Windows console startup tests](../../apps/desktop/src/terminal/conpty.rs)
  check that the terminal answers a split device query before delivering
  queued input and drops that input if the shell never reaches a prompt.
  On Windows the PTY tests also launch a host with redirected streams
  and check that shell input, output and errors stay in the project console.
  The [native undo test](../../apps/desktop/tests/TextViewUndo.m) checks that
  each file and draft keeps its own undo and redo across review and
  chat and file switches, and that only the focused editor changes.
  It also checks undo after prompt reuse, recall and growth as text wraps.
  For 7, the editor and native tests check tab order, dirty buffers,
  missing files, recovery limits, stale edits, Unicode replacement
  and undo. For 5 and 7, the [editor trial](../../apps/desktop/tests/window/editor.rs)
  checks selection search, concurrent typing, conflict review, a tab
  closed over a changed file and a delayed shell write on Unix.
  For 8, PTY, layout and native tests check selection,
  wrapped rows, scrollback and read-only output. For 9, picker and
  agent tests check ordering, exact chat targeting and elapsed time.
  For 10, [project search tests](../../apps/desktop/src/picker/search.rs)
  and the native undo test cover edited text, Unicode, file boundaries,
  indentation, rendering and undo. The [window trial](../../apps/desktop/tests/window/reopen.rs)
  steps through results across tabs, checks stale clicks and deleted
  files, switches projects and exercises Quick Open during a scan.
  [Picker tests](../../apps/desktop/src/picker.rs) check late matches beyond
  the display limit. For 11, [recovery tests](../../apps/desktop/src/drafts/tests.rs)
  cover reopening after process exit, conflicting edits, expiry, unsafe
  stores, late writes and project removal. For 12, run
  `./apps/desktop/check.sh --window` in a graphical session. The
  [window test](../../apps/desktop/tests/window/editor.rs) drives the Rust
  editor with a disposable project, including Back, Forward and the
  line and column control at 150% text size.
  The [symbol trial](../../apps/desktop/tests/window/symbols.rs) checks
  keyboard and mouse choices, unsaved text, Unicode selections,
  duplicate names, stale rows, Back and Undo in both editors.
  The [scanner tests](../../apps/desktop/src/symbols.rs) cover declarations,
  literals, incomplete input, Markdown headings and size limits.
  [Location tests](../../apps/desktop/src/project/navigation.rs) check the
  history limit, closed tabs and changed or missing files. The
  [native undo test](../../apps/desktop/tests/TextViewUndo.m) checks selection
  restoration and rejects invalid text boundaries. The
  [native editor test](../../apps/desktop/tests/TextViewReview.m) and
  [Rust model tests](../../apps/desktop/src/portable/model.rs) verify Unicode
  positions and out-of-range jumps. The scripted agent tests
  exercise repeated simultaneous turns and cancellation in two folders.
  [Navigation tests](../../apps/desktop/src/picker.rs) cover path matching,
  exclusions and keyboard selection for 6. The editor tests cover prompt
  matching. The native tests cover line offsets and jumping to the end.
  The [native review test](../../apps/desktop/tests/TextViewReview.m) checks
  review colours and, with the [native conversation test](../../apps/desktop/tests/TranscriptView.m),
  Unicode matching, wraparound and stable streaming selections for 5. A
  [layout test](../../apps/desktop/src/ui.rs) keeps room for the composer
  beside an open terminal as the prompt grows to eight lines.
  [Shortcut tests](../../apps/desktop/src/keys.rs) cover the key table, where
  Tab moves focus instead of being typed, region order and what ⌘W
  closes. [Colour tests](../../apps/desktop/src/theme.rs) hold each text and
  focus ring pairing to a contrast minimum.
  [Saved chat tests](../../apps/desktop/src/saved.rs) cover listing, exact
  identity, stopped turns and folder boundaries for 4. Check restart by
  reopening the same folder, loading saved chats and continuing a ready
  one. [Snapshot tests](../../apps/desktop/src/changes.rs) cover tracked
  changes separately from unsaved drafts.
  [Markdown tests](../../apps/desktop/src/markdown.rs) cover rendering,
  replies that are still arriving, hostile input, markup shown as text
  and which links may lead where, and
  [conversation tests](../../apps/desktop/src/transcript.rs) cover the blocks
  each chat shows. The [native conversation test](../../apps/desktop/tests/TranscriptView.m)
  checks that the conversation is selectable and read-only, that a
  growing reply leaves earlier text, a selection and the reading
  position alone, that the view follows new text only from the end,
  and that Tab walks links in order and Return follows one. A
  [sidebar test](../../apps/desktop/src/ui/sidebar.rs) gives chats with the
  same title distinct names for assistive technology. The agent tests
  also cover the target each tool step names and which targets link to
  project files, the cause a failed turn gives, removal of synthetic
  credentials and home folder paths from engine output, and an engine
  that can still be interrupted when the app ignores interrupts.
  [Workspace tests](../../apps/desktop/src/work.rs) cover what marks the
  changes snapshot out of date and that the setup check is typed
  without a line ending, and a PTY test that it waits for an idle
  prompt. A [window test](../../apps/desktop/src/main.rs) keeps errors until
  dismissed while confirmations clear.
- **Stage.** 14 · **Status.** Partially implemented. The in-window
  history and workspace changes are tracked in
  [#205](https://github.com/umbral-au/axio/issues/205).
  Statement 78 works on macOS and Linux. On Windows, Axio can't show
  notifications yet.
  **Docs.** [Desktop guide](../../apps/desktop/README.md)

## AUT-038 · Declared client capabilities

- **Need.** Clients must know exactly what Axio supports, rather than
  discover gaps at run time.
- **Behaviour.** During initialisation, Axio declares each capability it
  supports, such as load, fork, steering, image input and durable pending
  requests. It never claims a capability it emulates badly.
- **Scope.** RPC and the Agent Client Protocol.
- **Depends on.** AUT-012, AUT-018
- **Acceptance.**
  1. Every declared capability has a conformance test that exercises it.
  2. A method for an undeclared capability returns a not-supported error.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../target-architecture.md#commands-and-events)

## AUT-039 · Versioned protocol with experimental opt-in

- **Need.** Clients must keep working as the protocol grows.
- **Behaviour.** The protocol carries a version. Decoders ignore unknown
  fields and kinds. Experimental methods work only after the client opts
  in.
- **Scope.** The event stream, RPC and extension processes.
- **Depends on.** AUT-008
- **Acceptance.**
  1. A client built for an earlier version reads a stream with added
     fields.
  2. An experimental method called without the opt-in is refused.
- **Verification.** Unit test
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../target-architecture.md#commands-and-events)

## AUT-040 · Published protocol schema

- **Need.** Client authors need a precise, current description of the
  protocol.
- **Behaviour.** A JSON Schema for every command, event and request is
  generated from the protocol types and published with each release. The
  generator is a development-only tool.
- **Scope.** The engine's own protocol.
- **Depends on.** AUT-039
- **Acceptance.**
  1. CI fails when the protocol types change and the schema is not
     regenerated.
  2. Every event in the scripted fixtures validates against the schema.
- **Verification.** Unit test
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../target-architecture.md#commands-and-events)

## AUT-041 · Attach a second client to a running session

- **Need.** A task started in the terminal should be viewable and
  steerable from an editor while it runs.
- **Behaviour.** With the optional background service, more than one
  client attaches to the same session and sees the same events. Requests
  go to every attached client and accept only the first valid answer.
- **Scope.** Local clients on one machine. Not included: relays between
  machines.
- **Depends on.** AUT-012, AUT-039
- **Acceptance.**
  1. Two attached clients receive the same event sequence.
  2. An approval answered in one client is withdrawn in the other.
  3. Without the background service, the in-process path works unchanged.
- **Verification.** Scripted provider fixture
- **Stage.** 14 · **Status.** Planned · **Docs.** [Background service and remote clients](../target-architecture.md#background-service-and-remote-clients)

## AUT-042 · Reusable task files

- **Need.** Teams repeat the same headless tasks with different inputs.
- **Behaviour.** To be decided. A versioned task file would declare
  parameters, the prompt, the expected result shape, success checks and
  cleanup on failure, and `axio ask` would run it. Open question: does a
  task file add enough over prompt templates and shell scripts to justify
  a new format?
- **Scope.** Headless runs.
- **Depends on.** AUT-007, EXT-001
- **Acceptance.**
  1. A decision is recorded with the cases that prompt templates and
     scripts could not cover.
- **Verification.** Manual check
- **Stage.** 13 · **Status.** Research required · **Docs.** [Extensions](../target-architecture.md#extensions)

## AUT-043 · Change record for each mutating turn

- **Need.** Reviewers, pull requests and other agents should check what
  a turn did instead of trusting its summary.
- **Behaviour.** Each turn that changes files ends with a change record
  in the session log and the event stream: the hunks it changed, the
  checks it ran with their commands, exit codes and output digests, the
  tree hash the checks ran against, and each claim in its summary linked
  to that evidence. The record states what was not verified.
- **Scope.** Every turn that changes files, in every mode.
- **Depends on.** SEC-026, TOOL-014
- **Acceptance.**
  1. A scripted turn that edits two files and runs one check produces a
     record listing both files and the check with its exit code.
  2. The tree hash in the record matches the files the check ran
     against.
  3. A change made after the last check is listed as unverified.
- **Verification.** Scripted provider fixture
- **Stage.** 14 · **Status.** Planned · **Docs.** [Directions beyond the baseline](../vision.md#directions-beyond-the-baseline)

## AUT-044 · Re-run a change record's checks

- **Need.** Anyone holding a change record should be able to confirm it.
- **Behaviour.** `axio verify` takes a change record, checks that the
  working tree matches its tree hash and re-runs its checks under the
  normal permissions, reporting any difference.
- **Scope.** Records produced by AUT-043.
- **Depends on.** AUT-043
- **Acceptance.**
  1. Verifying a record on a matching tree reruns its checks and reports
     the same exit codes.
  2. Verifying on a tree that differs reports the difference and runs
     nothing until confirmed.
- **Verification.** Scripted provider fixture
- **Stage.** 14 · **Status.** Planned · **Docs.** [14 · Beyond](../roadmap.md#14--beyond)

## AUT-045 · Protocol conformance suite

- **Need.** Axio and the clients built on it must agree on the protocol.
- **Behaviour.** A replay-based conformance suite runs each protocol
  (RPC and the Agent Client Protocol) against Axio with recorded
  exchanges. It is published so client authors can run it too.
- **Scope.** Every protocol Axio serves.
- **Depends on.** AUT-012, AUT-018
- **Acceptance.**
  1. The suite runs in routine CI on three platforms.
  2. Each declared capability has at least one exchange in the suite.
  3. With every integration disabled, the standalone terminal and
     headless paths still pass their own tests.
- **Verification.** Scripted provider fixture
- **Stage.** 10 · **Status.** Planned · **Docs.** [10 · Integrations](../roadmap.md#10--integrations)

## AUT-046 · Headless and interactive runs emit the same events

- **Need.** A feature that behaves differently in scripts and in the
  terminal cannot be trusted in either.
- **Behaviour.** The terminal and headless hosts are projections of one
  event stream. A test runs the same scripted turn both ways and compares
  the events.
- **Scope.** Every scripted fixture that runs in both modes.
- **Depends on.** AUT-008
- **Acceptance.**
  1. One scripted turn with a read, a rule-approved edit and a command
     produces matching event sequences interactively and with
     `axio ask --json`, apart from timestamps.
  2. In the headless run, stdout holds only JSON Lines.
- **Verification.** Scripted provider fixture; PTY script
- **Stage.** 05 · **Status.** Planned · **Docs.** [Acceptance scenarios](../interaction.md#acceptance-scenarios)
