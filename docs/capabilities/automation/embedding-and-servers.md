# Embedding and servers

See the [automation index](../automation.md) for the status of each capability.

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
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Packages](../../target-architecture.md#packages)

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
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Packages](../../target-architecture.md#packages)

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
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Sessions and persistence](../../target-architecture.md#sessions-and-persistence)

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
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Sessions and persistence](../../target-architecture.md#sessions-and-persistence)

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
- **Stage.** 14 · **Status.** Planned · **Docs.** [Background service and remote clients](../../target-architecture.md#background-service-and-remote-clients)

## AUT-029 · Execution observation callbacks

- **Need.** Embedders want to trace model requests and tool calls.
- **Behaviour.** Not planned now. The event stream and the opt-in local
  trace cover observation.
- **Scope.** —
- **Depends on.** AUT-024
- **Acceptance.**
  1. Reconsider with AUT-024.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Diagnostics](../../target-architecture.md#diagnostics)

## AUT-030 · Terminal interface in a web page

- **Need.** Running the terminal interface in a browser.
- **Behaviour.** Not planned. It is not a terminal-first need.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider if a concrete user need is recorded after the terminal
     workflow is a reliable daily tool.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Deliberately later](../../vision.md#deliberately-later)

## AUT-031 · Rebrandable command and paths

- **Need.** Forks may want their own command name and paths.
- **Behaviour.** Not planned. It serves forks rather than users.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider only if a maintained downstream distribution asks for
     it.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Distribution](../../target-architecture.md#distribution)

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
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Deliberately later](../../vision.md#deliberately-later)

## AUT-033 · Chat platform bridge

- **Need.** Starting sessions from chat channels.
- **Behaviour.** Not planned. Team features are deliberately later.
- **Scope.** —
- **Depends on.** —
- **Acceptance.**
  1. Reconsider with team features.
- **Verification.** Manual check
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Deliberately later](../../vision.md#deliberately-later)
