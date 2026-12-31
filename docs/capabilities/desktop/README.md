# AUT-037 · Native desktop application

- **Need.** Ask about a project, review agent actions and edit in one window.
- **Behaviour.** Keep conversations, unsaved edits and up to four terminal
  tabs per project. Confirm before sending. Use the CLI's session store
  and show whether a turn completed, stopped or failed, what each tool
  step acted on and why a turn failed.
- **Scope.** Local macOS, Windows and Linux source builds and development
  archives. Packaging for distribution is separate. Windows and Linux share the
  [Rust text surfaces](../../../apps/desktop/src/portable/mod.rs) and
  [editing tests](../../../apps/desktop/src/portable/model.rs). Native gates exercise
  [terminal integration](../../../apps/desktop/src/terminal/session/tests.rs), recovery and
  the matching engine. Windows uses a per-tab pseudoconsole and DPAPI.
  Native platform checks and interactive accessibility testing remain
  necessary before release.
- **Depends on.** AUT-007, AUT-008
- **Acceptance.**

| Topic | Points |
| --- | --- |
| [Agent turns and approvals](agent-turns.md) | 1, 13, 51, 52, 66, 67 |
| [Activity and chat state](activity.md) | 9, 17, 49, 73, 77 |
| [Chats and prompts](chats.md) | 4, 14, 21, 23, 38, 39, 42, 43, 59, 70 |
| [Follow-up queues](queues.md) | 26, 33, 63 |
| [Changes and commits](changes.md) | 18, 22, 28, 48, 55, 56, 58, 60, 61, 69 |
| [Pull requests](pull-requests.md) | 74 |
| [Worktrees and branch comparisons](worktrees.md) | 47, 53, 54, 64, 72, 75, 76 |
| [Files and tabs](files.md) | 2, 7, 16, 20, 30 |
| [Editing and navigation](editor.md) | 12, 25, 34, 36, 45 |
| [Search and replace](search.md) | 5, 6, 10, 37, 44, 46 |
| [Settings, accounts and shortcuts](settings.md) | 19, 27, 31, 62, 68, 71 |
| [Terminal tabs and shells](terminal.md) | 3, 8, 32, 35, 40, 41, 50, 57 |
| [Projects and recovery](recovery.md) | 11, 15, 24, 29, 65 |
| [Notifications](notifications.md) | 78 |
| [Names and movement](names-and-movement.md) | Without a number |

See also the [shared verification for points 1 to 32](verification.md).

- **Stage.** 14 · **Status.** Partially implemented. The in-window
  history and workspace changes are tracked in
  [#205](https://github.com/umbral-au/axio/issues/205).
  Statement 78 works on macOS and Linux. On Windows, Axio can't show
  notifications yet.
  **Docs.** [Desktop guide](../../../apps/desktop/README.md)
