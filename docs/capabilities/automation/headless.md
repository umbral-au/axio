# Headless runs and CI

See the [automation index](../automation.md) for the status of each capability.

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
  stdin reader. · **Docs.** [Headless tasks](../../architecture/cli.md#headless-tasks)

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
  · **Docs.** [Interruption](../../architecture/engine.md#interruption)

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
- **Stage.** 13 · **Status.** Deferred · **Docs.** [Commands and events](../../target-architecture.md#commands-and-events)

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
- **Stage.** 08 · **Status.** Planned · **Docs.** [The prompt editor](../../interaction.md#the-prompt-editor)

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
  [Configuration](../../target-architecture.md#configuration),
  [Headless tasks](../../architecture/cli.md#headless-tasks)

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
  [Launch and first run](../../interaction.md#launch-and-first-run),
  [Headless tasks](../../architecture/cli.md#headless-tasks)

## AUT-007 · Structured JSON result

- **Need.** Scripts need the outcome of a run in a form they can parse.
- **Behaviour.** With `--json`, the last line of the stream is a result
  object with the final text, model, provider, session id, step count,
  usage, tool calls, refusals and any interruption details. The result
  separates `turn_outcome` from the process `outcome` and reports
  `cleanup` and `strict`. `items` says how many items the turn had, so a
  reader notices when it lacks one. See the CLI test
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
  **Docs.** [Event stream](../../architecture/cli.md#event-stream)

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
  [Event stream](../../architecture/cli.md#event-stream)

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
- **Stage.** 13 · **Status.** Planned · **Docs.** [Diagnostics](../../target-architecture.md#diagnostics)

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
  (`unsupported_input_fails_without_echoing_it`). · **Docs.** [The prompt editor](../../interaction.md#the-prompt-editor)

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
  (`no_arguments_open_a_session_only_when_stdin_and_stdout_are_terminals`). · **Docs.** [Launch and first run](../../interaction.md#launch-and-first-run)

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
- **Stage.** 13 · **Status.** Planned · **Docs.** [Permissions and containment](../../target-architecture.md#permissions-and-containment)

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
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Surfaces](../../interaction.md#surfaces)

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
- **Stage.** 13 · **Status.** Research required · **Docs.** [Extensions](../../target-architecture.md#extensions)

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
- **Stage.** 14 · **Status.** Planned · **Docs.** [Directions beyond the baseline](../../vision.md#directions-beyond-the-baseline)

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
- **Stage.** 14 · **Status.** Planned · **Docs.** [14 · Beyond](../../roadmap.md#14--beyond)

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
- **Stage.** 05 · **Status.** Planned · **Docs.** [Acceptance scenarios](../../interaction.md#acceptance-scenarios)
