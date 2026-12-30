# Orchestration

Delegating work to other agents: subagents, their authority and
budgets, isolated workspaces, parallel and background work, and the
reports they return. Subagents are sessions on the same runtime, as set
out under [Orchestration](../target-architecture.md#orchestration) in the
target architecture. How several agents appear in one terminal is in
[Several agents in one terminal](../interaction.md#several-agents-in-one-terminal).
ORC-029 is about coding agents that are not Axio's own.

| ID | Capability | Core | Stage | Status |
| --- | --- | :---: | --- | --- |
| ORC-001 | Delegate to named subagents |  | 11 | Planned |
| ORC-002 | Delegation that does not block |  | 11 | Planned |
| ORC-003 | Run subagents in parallel |  | 11 | Planned |
| ORC-004 | Steer, stop and close subagents |  | 11 | Planned |
| ORC-005 | Subagent questions and approvals go to the user through the parent |  | 11 | Planned |
| ORC-006 | Limits on subagent count and depth |  | 11 | Planned |
| ORC-007 | Per-subagent model and reasoning |  | 11 | Planned |
| ORC-008 | Subagent roles with scoped authority |  | 11 | Planned |
| ORC-009 | Subagent context modes |  | 11 | Research required |
| ORC-010 | Subagent authority never exceeds the parent's |  | 11 | Planned |
| ORC-011 | Subagent tool-server calls through the parent |  | 11 | Planned |
| ORC-012 | Subagent progress and usage |  | 11 | Planned |
| ORC-013 | Subagent recovery on resume |  | 11 | Planned |
| ORC-014 | Process-isolated agent workers |  | 14 | Deferred |
| ORC-015 | Several conversations in one terminal |  | 14 | Deferred |
| ORC-016 | Attention routing across agents |  | 11 | Planned |
| ORC-017 | Task graph with child tasks |  | 14 | Deferred |
| ORC-018 | Scripted multi-agent workflows |  | 14 | Deferred |
| ORC-019 | Scheduled and background routines |  | 14 | Deferred |
| ORC-020 | Remote control from another device |  | 14 | Deferred |
| ORC-021 | Isolated workspace per task |  | 11 | Planned |
| ORC-022 | Structured delegation reports |  | 11 | Planned |
| ORC-023 | Budgets for each delegated agent |  | 11 | Planned |
| ORC-024 | Subagents visible to protocol clients |  | 11 | Planned |
| ORC-025 | Independent review before completion |  | 14 | Planned |
| ORC-026 | Budget forecast and admission before fan-out |  | 14 | Research required |
| ORC-027 | Change-aware parallel work |  | 14 | Research required |
| ORC-028 | Assisted merge of parallel results |  | 14 | Research required |
| ORC-029 | Other agents |  | 14 | Partially implemented |

## ORC-001 · Delegate to named subagents

- **Need.** Some tasks split into parts that are easier to do with a
  fresh, focused context.
- **Behaviour.** The main agent delegates a task to a named subagent. Each
  subagent is a session with its own conversation, scope and transcript,
  linked to its parent and stored with it. The parent can send it further
  messages by name.
- **Scope.** Subagents on the same runtime as the parent.
- **Depends on.** RUN-001, SES-001, ORC-010
- **Acceptance.**
  1. A delegated task produces a child session linked to its parent in
     the session log.
  2. A second message to the same name continues that subagent's
     conversation.
  3. The subagent's transcript is readable from the parent's detail view.
  4. Closing the parent session closes every subagent scope.
- **Verification.** Unit test; scripted provider fixture
- **Stage.** 11 · **Status.** Planned · **Docs.** [Orchestration](../target-architecture.md#orchestration)

## ORC-002 · Delegation that does not block

- **Need.** The parent should keep working while a subagent runs.
- **Behaviour.** Delegating returns at once. The subagent's report
  arrives as a message to the parent when it finishes, and optionally on
  failure only or after each of its turns.
- **Scope.** Reports to the parent. The user sees progress through
  ORC-012.
- **Depends on.** ORC-001, ORC-022
- **Acceptance.**
  1. The parent's next step starts while the subagent is still working.
  2. The report reaches the parent exactly once when the subagent ends.
  3. With failure-only reporting, a successful subagent sends no report
     message.
- **Verification.** Scripted provider fixture
- **Stage.** 11 · **Status.** Planned · **Docs.** [Orchestration](../target-architecture.md#orchestration)

## ORC-003 · Run subagents in parallel

- **Need.** Independent parts of a task finish sooner in parallel.
- **Behaviour.** Several subagents run at once up to a concurrency limit.
  Each shows as one live row, and one Ctrl+C stops the model, every tool
  and every delegated agent.
- **Scope.** Before delegated work starts, Axio shows how many agents will
  run, where each writes and its limits.
- **Depends on.** ORC-001, ORC-021, ORC-023
- **Acceptance.**
  1. With a limit of two, a third subagent waits until one finishes.
  2. One Ctrl+C stops every running subagent, and no child process
     remains after 3 seconds.
  3. At most four rows show; the rest fold into one count.
- **Verification.** Scripted provider fixture; PTY script
- **Stage.** 11 · **Status.** Planned · **Docs.** [Several agents in one terminal](../interaction.md#several-agents-in-one-terminal)

## ORC-004 · Steer, stop and close subagents

- **Need.** The user and the parent must be able to correct or end a
  subagent's work.
- **Behaviour.** `/agents` lists every agent to read, steer or stop. The
  parent can message a working subagent, stop its turn (dropping its
  queued messages) or close it for good.
- **Scope.** Terminal, headless and protocol hosts.
- **Depends on.** ORC-001, RUN-022, RUN-026
- **Acceptance.**
  1. A steer to a subagent reaches it after its running tool call.
  2. Stopping a subagent's turn ends that turn only; its siblings keep
     working.
  3. A closed subagent accepts no further messages.
- **Verification.** Scripted provider fixture; PTY script
- **Stage.** 11 · **Status.** Planned · **Docs.** [Several agents in one terminal](../interaction.md#several-agents-in-one-terminal)

## ORC-005 · Subagent questions and approvals go to the user through the parent

- **Need.** A subagent must not prompt the user behind the parent's back
  or hang waiting for an answer no one sees.
- **Behaviour.** Subagents never prompt directly. Their approvals and
  questions join one queue in arrival order, each naming its agent and
  workspace. Answering one never answers another. Without a host that
  can answer, the request is refused.
- **Scope.** Every request from every agent in the tree.
- **Depends on.** ORC-001, SEC-001
- **Acceptance.**
  1. Two agents requesting approval within 10 ms produce two prompts,
     one at a time, each naming its agent.
  2. Answering the first prompt leaves the second pending.
  3. In a headless run, a subagent's approval request is refused and
     reported in the parent's result.
- **Verification.** Unit test; PTY script
- **Stage.** 11 · **Status.** Planned · **Docs.** [Several agents in one terminal](../interaction.md#several-agents-in-one-terminal)

## ORC-006 · Limits on subagent count and depth

- **Need.** Delegation must not grow without bound.
- **Behaviour.** Caps bound the number of open subagents, the nesting
  depth and the size of a report returned to the parent. A delegation
  above a cap is refused with the reason.
- **Scope.** The whole agent tree.
- **Depends on.** ORC-001
- **Acceptance.**
  1. With a depth limit of one, a subagent's attempt to delegate is
     refused.
  2. A report over the size cap is truncated with a handle to the full
     report.
  3. Opening more subagents than the cap is refused.
- **Verification.** Unit test; scripted provider fixture
- **Stage.** 11 · **Status.** Planned · **Docs.** [Orchestration](../target-architecture.md#orchestration)

## ORC-007 · Per-subagent model and reasoning

- **Need.** Simple subtasks can use a cheaper or faster model.
- **Behaviour.** Each subagent can use its own model and reasoning level,
  chosen by the parent from an allowed list or inherited. The choice
  never falls back silently to another model or provider.
- **Scope.** Models available to the parent session.
- **Depends on.** ORC-001, PRV-001
- **Acceptance.**
  1. A subagent started with a named model sends its requests to that
     model.
  2. A model outside the allowed list is refused.
  3. Without a choice, the subagent inherits the parent's model and
     reasoning level.
- **Verification.** Scripted provider fixture
- **Stage.** 11 · **Status.** Planned · **Docs.** [Providers and models](../target-architecture.md#providers-and-models)

## ORC-008 · Subagent roles with scoped authority

- **Need.** Common kinds of delegated work, such as review or test
  runs, need a repeatable setup.
- **Behaviour.** Agent definitions are declarative files that set a
  subagent's tools, tool servers, permission mode, model and instructions.
  They are fixed when the subagent starts and load from user folders,
  installed bundles or trusted project folders.
- **Scope.** A definition can only narrow the parent's authority.
- **Depends on.** ORC-001, ORC-010, EXT-055, SEC-016
- **Acceptance.**
  1. A role that lists two tools gives its subagent only those tools.
  2. A role from an untrusted project folder is not loaded.
  3. A role that asks for a looser mode than the parent's runs with the
     parent's mode and reports the difference.
- **Verification.** Unit test; scripted provider fixture
- **Stage.** 11 · **Status.** Planned · **Docs.** [Extensions](../target-architecture.md#extensions)

## ORC-009 · Subagent context modes

- **Need.** A subagent may need only a brief, the project's instructions,
  or the parent's whole conversation.
- **Behaviour.** To be decided. A subagent starts with a brief plus the
  project's instructions. Open question: is a copy of the parent's
  conversation worth its token cost, or does a written brief do as well
  on measured tasks?
- **Scope.** The starting context of a subagent.
- **Depends on.** ORC-001, CTX-005
- **Acceptance.**
  1. A subagent started with a brief receives the brief and the
     instruction files, and no earlier parent messages.
  2. A measurement on a fixed task set compares the modes for success
     and tokens.
- **Verification.** Scripted provider fixture; live run
- **Stage.** 11 · **Status.** Research required · **Docs.** [Orchestration](../target-architecture.md#orchestration)

## ORC-010 · Subagent authority never exceeds the parent's

- **Need.** Delegation must not become a way around the user's
  permissions.
- **Behaviour.** A subagent's containment, approval policy and rules are
  never looser than its parent's. Session-scoped approvals given to the
  parent do not pass down unless the user says so.
- **Scope.** Every level of the agent tree.
- **Depends on.** ORC-001, SEC-004, SEC-013
- **Acceptance.**
  1. A parent in read-only mode cannot start a subagent that edits
     files.
  2. A deny rule in the parent applies to every subagent.
  3. A subagent that asks for network access its parent lacks gets an
     approval request, not the access.
- **Verification.** Unit test
- **Stage.** 11 · **Status.** Planned · **Docs.** [Orchestration](../target-architecture.md#orchestration)

## ORC-011 · Subagent tool-server calls through the parent

- **Need.** Each subagent starting its own tool servers would multiply
  processes and bypass trust decisions.
- **Behaviour.** Subagents start no tool servers. They use the
  connections already open on the shared runtime, limited to the servers
  their role grants. Calls to other servers are refused.
- **Scope.** Model Context Protocol servers and extension processes.
- **Depends on.** ORC-001, EXT-008
- **Acceptance.**
  1. Starting three subagents starts no additional tool-server process.
  2. A call to a server the role does not grant is refused with the
     reason.
- **Verification.** Unit test; scripted provider fixture
- **Stage.** 11 · **Status.** Planned · **Docs.** [Extensions](../target-architecture.md#extensions)

## ORC-012 · Subagent progress and usage

- **Need.** The user must see what each agent is doing and what it
  costs.
- **Behaviour.** Each delegated agent is one live row with task, state,
  current step, time and spend. States are `working`, `needs you`,
  `done`, `failed` and `stopped`. Spend shows per agent and in total, in
  the terminal and in headless and protocol results.
- **Scope.** Every agent in the tree.
- **Depends on.** ORC-001, RUN-040
- **Acceptance.**
  1. A running subagent's row shows its state, step, time and spend.
  2. The total spend equals the sum of each agent's spend.
  3. A headless result lists each subagent with its steps, tool calls and
     usage.
- **Verification.** Unit test; scripted provider fixture; PTY script
- **Stage.** 11 · **Status.** Planned · **Docs.** [Several agents in one terminal](../interaction.md#several-agents-in-one-terminal)

## ORC-013 · Subagent recovery on resume

- **Need.** Delegated work should not be lost or repeated when a session
  is resumed.
- **Behaviour.** On resume, reports owed to the parent are delivered.
  Subagents that were working are listed as interrupted and can be
  continued with one command. A subagent tool call with no recorded
  result is reported as possibly partly run and is never rerun
  automatically.
- **Scope.** Subagents of the resumed session.
- **Depends on.** ORC-001, RUN-029, RUN-030
- **Acceptance.**
  1. A report completed before a kill reaches the parent after resume.
  2. An interrupted subagent is listed and continues on request.
  3. A subagent tool that increments a counter and was killed mid-call
     leaves the counter at 1 after resume.
- **Verification.** Unit test; PTY script
- **Stage.** 11 · **Status.** Planned · **Docs.** [Sessions and persistence](../target-architecture.md#sessions-and-persistence)

## ORC-014 · Process-isolated agent workers

- **Need.** A fault in one agent should not end the others.
- **Behaviour.** Not planned now. Subagents are sessions on the shared
  runtime, and third-party code already runs outside the engine.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider if a subagent fault takes down its parent in practice, or
     if the background service needs one worker per session.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Orchestration](../target-architecture.md#orchestration)

## ORC-015 · Several conversations in one terminal

- **Need.** Some users want to switch between separate conversations
  without leaving the terminal.
- **Behaviour.** Not planned now. One terminal hosts one conversation;
  delegated agents show as rows within it.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider after Stage 11 if users report juggling several Axio
     terminals for one task.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Several agents in one terminal](../interaction.md#several-agents-in-one-terminal)

## ORC-016 · Attention routing across agents

- **Need.** A request from an agent the user is not watching must not
  wait unnoticed.
- **Behaviour.** The status line counts the requests waiting for the
  user across every agent, such as `2 need you`. No agent waits
  uncounted.
- **Scope.** Every agent in the session.
- **Depends on.** ORC-005
- **Acceptance.**
  1. Two pending requests from different agents show `2 need you`.
  2. The count falls as each is answered.
  3. The count stays visible at the narrowest supported width.
- **Verification.** Unit test; PTY script
- **Stage.** 11 · **Status.** Planned · **Docs.** [Showing work](../interaction.md#showing-work)

## ORC-017 · Task graph with child tasks

- **Need.** Large work breaks into tasks that wait on each other.
- **Behaviour.** Not planned now. The subagent tree with reports covers
  the first needs.
- **Scope.** —
- **Depends on.** ORC-001
- **Acceptance.**
  1. Reconsider when scheduled or background work (ORC-019) is planned.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Orchestration](../target-architecture.md#orchestration)

## ORC-018 · Scripted multi-agent workflows

- **Need.** Repeated patterns such as fan-out and review could be
  scripted.
- **Behaviour.** Not planned now. In-process scripting waits for a
  demonstrated need, and shell scripts can already drive `axio ask`.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider when headless runs are stable and users show workflows
     that shell scripts cannot express.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Extensions](../target-architecture.md#extensions)

## ORC-019 · Scheduled and background routines

- **Need.** Some work should run on a schedule or a trigger.
- **Behaviour.** Not planned now. It needs the optional background
  service, and nothing runs in the background by default.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider when the background service ships.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Background service and remote clients](../target-architecture.md#background-service-and-remote-clients)

## ORC-020 · Remote control from another device

- **Need.** Following or steering a session away from the computer.
- **Behaviour.** Not planned now. Mobile and remote clients are
  deliberately later.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider when the terminal workflow is a reliable daily tool and a
     concrete user need is recorded.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Deliberately later](../vision.md#deliberately-later)

## ORC-021 · Isolated workspace per task

- **Need.** Agents writing to the same folder at once overwrite each
  other's work.
- **Behaviour.** Each delegated task gets an isolation mode: the shared
  workspace read-only, a git worktree, or a copy-on-write copy where the
  file system supports it. Writing agents use their own workspace and
  return diffs for review. Paths are canonical, so an agent never assumes
  its working directory is the main checkout.
- **Scope.** Isolation is chosen per task before it starts.
- **Depends on.** ORC-001, ORC-010
- **Acceptance.**
  1. A read-only subagent's attempt to write in the shared workspace is
     refused.
  2. A worktree subagent's edits leave the main checkout's bytes
     unchanged until the user accepts its diff.
  3. On a file system with copy-on-write support, a copy of a large
     repository is created without copying file contents.
  4. A workspace Axio created is removed when its task is closed and its
     changes are accepted or discarded.
- **Verification.** Unit test; scripted provider fixture; hosted
  benchmark
- **Stage.** 11 · **Status.** Planned · **Docs.** [Orchestration](../target-architecture.md#orchestration)

## ORC-022 · Structured delegation reports

- **Need.** The parent and the user need to know exactly what a subagent
  did, not only what it says it did.
- **Behaviour.** A subagent ends with a structured report: its diff, the
  checks it ran with their results, its usage and any unresolved
  questions.
- **Scope.** Every subagent, successful or not.
- **Depends on.** ORC-001
- **Acceptance.**
  1. A report lists every file the subagent changed with its diff.
  2. A check the subagent ran appears with its command and exit status.
  3. A failed subagent's report says what failed and what was left
     undone.
- **Verification.** Scripted provider fixture
- **Stage.** 11 · **Status.** Planned · **Docs.** [Orchestration](../target-architecture.md#orchestration)

## ORC-023 · Budgets for each delegated agent

- **Need.** Delegated work must not spend without limit.
- **Behaviour.** Each subagent has a budget for steps, tokens, money and
  wall time. An agent at its limit starts no new step and asks the user.
  The limits show before delegated work starts.
- **Scope.** Each subagent. A child's budget is part of its parent's.
- **Depends on.** ORC-001, RUN-040
- **Acceptance.**
  1. A subagent at its step limit starts no further step and raises a
     request to the user.
  2. A child's spend counts toward its parent's budget.
  3. The pre-start summary lists each agent's limits.
- **Verification.** Unit test; scripted provider fixture
- **Stage.** 11 · **Status.** Planned · **Docs.** [Several agents in one terminal](../interaction.md#several-agents-in-one-terminal)

## ORC-024 · Subagents visible to protocol clients

- **Need.** Editors and other clients must show delegated work, not only
  the terminal.
- **Behaviour.** Subagents appear in the event stream as sessions with
  ids, a parent link and lifecycle events. Protocol clients can list,
  wait for and close them.
- **Scope.** The engine's own protocol. Agent Client Protocol support
  depends on the protocol.
- **Depends on.** ORC-001, AUT-012
- **Acceptance.**
  1. Starting a subagent emits an event with its id and parent id.
  2. A client can wait for a subagent and receives its report.
  3. Closing a subagent from a client emits its closed event.
- **Verification.** Scripted provider fixture
- **Stage.** 11 · **Status.** Planned · **Docs.** [Commands and events](../target-architecture.md#commands-and-events)

## ORC-025 · Independent review before completion

- **Need.** An agent that marks its own work done may be wrong.
- **Behaviour.** For long or delegated tasks, completion can require an
  independent review: a separate agent with read-only access checks the
  change record and the evidence before the task is reported done.
- **Scope.** Opt-in per task or role.
- **Depends on.** ORC-021, ORC-022, AUT-043
- **Acceptance.**
  1. With review on, a task is not reported done until the reviewer's
     result is recorded.
  2. The reviewer cannot write to any workspace.
  3. A reviewer that finds a claim without evidence returns it to the
     working agent with the reason.
- **Verification.** Scripted provider fixture
- **Stage.** 14 · **Status.** Planned · **Docs.** [Directions beyond the baseline](../vision.md#directions-beyond-the-baseline)

## ORC-026 · Budget forecast and admission before fan-out

- **Need.** The user should know what delegated work will cost before it
  starts.
- **Behaviour.** To be decided. One budget would cover tokens, cost, time,
  agent count and tool calls across the agent tree. Before delegating,
  Axio would forecast the cost and refuse work that cannot fit. Open
  question: can forecasts be accurate enough to be useful from past
  sessions alone?
- **Scope.** The whole agent tree.
- **Depends on.** ORC-023
- **Acceptance.**
  1. A measurement compares forecasts with actual spend over a fixed
     task set.
  2. A delegation forecast above the remaining budget is refused before
     any request.
- **Verification.** Scripted provider fixture; live run
- **Stage.** 14 · **Status.** Research required · **Docs.** [Directions beyond the baseline](../vision.md#directions-beyond-the-baseline)

## ORC-027 · Change-aware parallel work

- **Need.** Isolated agents do not see interference until their results
  are merged.
- **Behaviour.** To be decided. Before fan-out, Axio would predict which
  tasks touch the same symbols and order them. During a turn, it would
  tell an agent when code it relied on was changed by a sibling. Open
  question: is symbol-level prediction accurate enough to reduce merge
  conflicts on real repositories?
- **Scope.** Agents in isolated workspaces of one repository.
- **Depends on.** ORC-021, TOOL-043
- **Acceptance.**
  1. A sibling's change to a function another agent read produces a
     notice for that agent.
  2. A measurement reports merge conflicts with and without ordering.
- **Verification.** Scripted provider fixture; hosted benchmark
- **Stage.** 14 · **Status.** Research required · **Docs.** [14 · Beyond](../roadmap.md#14--beyond)

## ORC-028 · Assisted merge of parallel results

- **Need.** Results from parallel agents must be combined into one
  change.
- **Behaviour.** To be decided. Axio would propose a combined diff from
  several agents' results and flag conflicting hunks for the user. Open
  question: how much can be merged safely beyond what git already
  merges?
- **Scope.** Results from isolated workspaces.
- **Depends on.** ORC-021, ORC-022
- **Acceptance.**
  1. Non-overlapping results combine into one diff that the user reviews
     before anything is written.
  2. Conflicting hunks are shown side by side and never merged silently.
- **Verification.** Unit test
- **Stage.** 14 · **Status.** Research required · **Docs.** [Directions beyond the baseline](../vision.md#directions-beyond-the-baseline)

## ORC-029 · Other agents

- **Need.** People have other coding agents that they use and pay for.
  They want to work with them beside Axio's own, in the same window and
  with the same say over what happens to their files.
- **Behaviour.** Axio Desktop runs a turn of Claude Code or Codex, a
  separate program that the user installed and signed in to. The user sees
  its replies, steps, plan and limits, answers its questions, adds a word
  while it works where the agent can take one, and stops it. The chat is
  kept with Axio's own and belongs to that agent for good. If a turn fails,
  it names the cause and the one thing to do next.
- **Scope.** Turns that Desktop starts. Sign-in and settings stay with the
  agent's program. Not included: undoing what another agent changed, its
  tokens in Axio's totals, and running it from a terminal.
- **Depends on.** AUT-037
- **Acceptance.**
  1. Desktop can ask which agents can run here, and what is missing for one
     that cannot. Listing and sending skip the project, enclosing
     repositories and their linked checkouts, including links through
     them. Opening home itself still permits the person's own programs. For
     a launcher of Volta, asdf or mise, Axio starts the program that it
     stands for in the home folder, and refuses it if none can be found. The
     same holds for the Node of an agent that npm installed. One that Volta
     installed and that needs Node is refused, as Axio does not ask with
     which Node it was installed. All of them inherit the filtered search
     path. A dialogue starts only after a successful version check, with the
     files that were checked. The turn's record names them.
  2. A turn's record holds the agent's replies, steps, plan, questions and
     limits, and ends with a result. Codex warnings appear as plain notices
     beside the answer. A failed turn names its cause and the next step.
  3. Nothing is allowed because nobody answered, and an approval counts
     once, for exactly the text that was shown. Once the turn was asked to
     stop, no approval, answer or added word is passed on. A read-only turn
     declines every request, and an agent that could still run a command
     gets none. Claude Code is asked to omit project settings and disable
     hooks. Managed policy can still run hooks. Read only also disables
     shell commands in custom skills and omits built-in Git instructions.
     One that works without asking ends when no window follows it and the
     user had not let it work on. A second try of an action always waits for
     the user, also there.
  4. No `AXIO_*` variable reaches the agent, and no known credential in
     what it says reaches the record or the session log.
  5. However a turn ends, nothing that the agent was seen to start keeps
     running, also what has a process group of its own. When Axio is killed
     at any step, this holds for the agent and its group. On macOS and
     Linux, Desktop then says that a command of the agent may still be
     running.
  6. After a crash the session log tells whether a message or an action got
     through or that nobody knows, and Axio repeats neither by itself. The
     next turn goes on with the agent's own conversation.
  7. No other command goes on with such a chat, and an Axio that does not
     know of such chats changes nothing in them.
  8. Any program that speaks the Agent Client Protocol can be added by its
     command.
  9. Desktop starts these turns, shows them and answers their questions.
- **Verification.** Command test with a made-up agent; unit test; fault
  injection
- **Stage.** 14 · **Status.** Partially implemented: statements 1 to 7.
  Evidence, in `apps/cli/tests/cli/agent/`: 1 `list.rs` and `listed.rs`,
  including `nothing_that_the_project_brings_along_is_asked`,
  `listing_filters_the_path_for_both_version_and_sign_in`,
  `a_worktree_also_skips_the_main_checkouts_programs`,
  `nested_repositories_skip_the_outer_repositorys_programs_too`,
  `main_and_linked_checkouts_skip_each_others_programs`,
  `worktrees_of_a_bare_repository_skip_each_others_programs`,
  `a_separate_git_directory_lists_its_linked_checkouts_too`,
  `listing_at_home_finds_the_same_program_as_a_turn`,
  `a_repository_at_home_does_not_hide_an_installed_agent`,
  `a_worktree_of_the_home_repository_can_use_the_persons_programs`,
  `a_version_comes_from_the_agents_own_line_on_standard_output`,
  `a_version_on_standard_error_cannot_start_a_turn`,
  `a_failed_version_command_cannot_start_a_dialogue` and
  `the_middle_of_a_link_chain_must_stay_outside_the_project`, `checkouts.rs`
  for the layouts of a repository and `launchers.rs` for launchers, with
  made-up managers only; 2 `turn.rs` with the record
  of a whole turn in `apps/cli/tests/fixtures/agent-record.jsonl`,
  `a_codex_warning_reaches_the_turn_as_a_notice_only`,
  `axio_reports_the_omitted_warnings_in_its_own_notice`,
  `settings_warnings_are_quoted_once_without_configuration_details`,
  `an_agent_that_ends_before_it_got_the_message_is_told_as_such` and
  `a_reason_of_the_agent_is_passed_on`; 3 `questions.rs`, `alone.rs`,
  `only_read_only_turns_override_the_git_instructions_setting`,
  `a_turn_that_may_only_read_declines_every_request_unseen`,
  `a_yes_after_a_stop_that_nothing_noticed_yet_is_not_passed_on`,
  `a_turn_that_decides_alone_passes_on_no_yes_once_it_is_stopped`,
  `a_second_try_waits_for_a_person_after_the_window_left` and, in the
  window, `a_second_try_always_waits_for_the_user`;
  4 `turn.rs`, `a_cut_warning_drops_the_entire_last_word_before_filtering` and
  `a_crash_of_the_agent_is_told_and_its_secrets_are_not`; 5 `ends.rs`, with
  `a_crash_of_the_turn_leaves_nothing_running`, and in Desktop
  `a_turn_that_ends_without_its_own_report_says_what_may_still_run` and
  `an_engine_ended_by_force_says_what_another_agent_may_have_left`; 6 `kept.rs`; 7
  `apps/cli/tests/cli/agent.rs`. All but `list.rs` run on Windows too, without the
  tests there that name what only Unix has. No turn with a real agent is
  recorded. Of statement 9, Desktop shows a turn and what came of it, also
  one that it finds when it starts, and keeps the agent's plan above the
  message box while it works: `apps/desktop/src/agent/other/tests.rs`.
  See `a_codex_warning_is_plain_text_beside_the_answer` in
  `apps/desktop/src/agent/other/tests/notices.rs` for notices. The same file
  checks that retries leave room for Axio's notices and that a read-only
  Claude Code turn names managed hooks.
  It also shows what such an agent asks to do, and hands it a yes, a no or a
  note. The user can also answer questions with choices and their own
  words or decline to answer. See `apps/desktop/tests/window/other_agents.rs`
  and `apps/desktop/src/agent/questions.rs`. Once a question is answered or
  gone, `apps/desktop/tests/window/keyboard.rs` checks that the next key
  changes neither the draft nor an open file and runs nothing in the
  terminal. A question still waits after a restart. See
  `a_turn_of_another_agent_comes_back_with_its_question_and_can_be_stopped`
  and `a_message_that_did_not_arrive_while_closing_is_labelled_on_restart`
  in `apps/desktop/src/meanwhile.rs`. Only the window trial offers the
  list from statement 1. See `apps/desktop/tests/window/agent_choice.rs`
  for sign-in with an editable command and using the list during a slow
  check, `apps/desktop/src/models/agents/tests.rs` for the launcher's
  time to answer and its advice when it cannot find the program,
  `apps/desktop/src/models/agents/list/tests.rs` for selection during a
  refresh, and `apps/desktop/src/storage/last_choice.rs` for the saved
  choice. The trial checks that cancelling the first question or
  changing the plan before answering keeps the draft. See
  `apps/desktop/src/models/agents/tests.rs` for permissions, the program,
  account, default model, parent folders and new worktree checks, `apps/desktop/src/work/turn.rs` for
  matching the chosen agent at launch and `apps/desktop/src/agent/start/tests.rs`
  for delivery and recovery. See `apps/desktop/src/closing.rs` for what
  each agent may do when the window closes. In
  `apps/desktop/tests/window/agents.rs`, `failed_close` checks that a
  message comes back once if saving the choice fails, a newer draft
  stays in place and the queue stays paused. One notice covers two
  messages returned together. The regular window still offers no
  new turn of another agent, so statement 9 remains open
  along with statement 8.
  **Docs.** [Turns of other agents](../architecture/other-agents.md#turns-of-other-agents)
