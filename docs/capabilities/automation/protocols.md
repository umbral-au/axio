# Protocols and clients

See the [automation index](../automation.md) for the status of each capability.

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../../target-architecture.md#commands-and-events)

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../../target-architecture.md#commands-and-events)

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [Extensions](../../target-architecture.md#extensions)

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [Ownership and cancellation](../../target-architecture.md#ownership-and-cancellation)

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
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Packages](../../target-architecture.md#packages)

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
- **Stage.** 14 · **Status.** Deferred · **Docs.** [Background service and remote clients](../../target-architecture.md#background-service-and-remote-clients)

## AUT-018 · Agent Client Protocol server

- **Need.** Editors that speak the Agent Client Protocol should be able
  to use Axio.
- **Behaviour.** Axio serves the Agent Client Protocol over stdio as an
  adapter over its own events. It implements version 1 first: initialise,
  authentication, session create and load, prompts with streamed updates,
  cancellation, commands and setup errors. Later protocol versions and
  session list, resume, fork and close follow as the protocol defines
  them. Axio's events are shaped so that version 2 needs no engine
  change ([decision 16](../../decisions.md#16--agent-client-protocol-version)).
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
- **Stage.** 10 · **Status.** Planned · **Docs.** [10 · Integrations](../../roadmap.md#10--integrations)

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
- **Stage.** 10 · **Status.** Research required · **Docs.** [Commands and events](../../target-architecture.md#commands-and-events)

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [Extensions](../../target-architecture.md#extensions)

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [Review and permission](../../interaction.md#review-and-permission)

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../../target-architecture.md#commands-and-events)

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
- **Stage.** 13 · **Status.** Planned · **Docs.** [Tools](../../target-architecture.md#tools)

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../../target-architecture.md#commands-and-events)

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../../target-architecture.md#commands-and-events)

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [Commands and events](../../target-architecture.md#commands-and-events)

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
- **Stage.** 14 · **Status.** Planned · **Docs.** [Background service and remote clients](../../target-architecture.md#background-service-and-remote-clients)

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
- **Stage.** 10 · **Status.** Planned · **Docs.** [10 · Integrations](../../roadmap.md#10--integrations)
