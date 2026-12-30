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

## Automation by topic

| Topic | Identifiers |
| --- | --- |
| [Headless runs and CI](automation/headless.md) | AUT-001 to AUT-011, AUT-035, AUT-036, AUT-042 to AUT-044, AUT-046 |
| [Protocols and clients](automation/protocols.md) | AUT-012 to AUT-023, AUT-038 to AUT-041, AUT-045 |
| [Embedding and servers](automation/embedding-and-servers.md) | AUT-024 to AUT-033 |

## AUT-034 · Hands-free voice mode

See [voice input and spoken replies](desktop/voice.md#aut-034--hands-free-voice-mode).

## AUT-037 · Native desktop application

See [Desktop acceptance, verification and status](desktop/README.md#aut-037--native-desktop-application).
