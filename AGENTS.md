# Axio

Read [CONTRIBUTING.md](CONTRIBUTING.md) before editing. This standalone
Rust workspace contains the `axio` CLI in `apps/cli`, interactive sessions in
`apps/tui` and the engine, runtime, terminal renderer and provider codecs
under `crates/`. Desktop in `apps/desktop` is a workspace of its own. See
[architecture](docs/architecture.md) for ownership and interruption
limits. CLI tests are in `apps/cli/tests/cli.rs`.

## Where things live

| Path | What lives there | Read |
| --- | --- | --- |
| `apps/cli/src/` | Arguments, headless tasks and output | [CLI](docs/architecture/cli.md) |
| `apps/tui/src/` | Interactive sessions in the terminal | [Interactive session](docs/architecture/cli.md#interactive-session) |
| `crates/` | Engine, runtime, terminal, providers and agent drivers | [Packages](docs/architecture.md#packages-in-this-checkout) |
| `apps/desktop/src/` | Desktop window, with a folder for each area | [What each folder owns](docs/architecture.md#desktop) |
| `apps/desktop/dictation/` | Local speech recognition | [Dictation and voice](docs/architecture/desktop/voice.md) |
| `apps/cli/tests/cli.rs`, `apps/cli/tests/cli/` | Command tests | [Verification](docs/architecture/operations.md#verification) |
| `apps/desktop/tests/tables/` | The commands, rows, keys and lists a person sees | [Add a list](docs/architecture/desktop/window.md#add-a-list) |
| `apps/desktop/tests/window/` | Window trials | [Check the build](apps/desktop/docs/building.md#check-the-build) |
| `docs/architecture/`, `apps/desktop/docs/` | Internals and user guides | [Architecture](docs/architecture.md), [Desktop guide](apps/desktop/README.md#desktop-guide) |
| `docs/capabilities/` | Behaviour, status and evidence | [Capabilities](docs/capabilities/README.md) |
| `changelog.d/` | One file per user-visible change | [Changelog entries](CONTRIBUTING.md#changelog-entries) |
| `scripts/`, `.github/ci/` | Development, release and CI checks | [Local checks](CONTRIBUTING.md#local-checks), [CI](CONTRIBUTING.md#verification) |

## Where a new feature goes

1. Write the failing test in the affected area, then change the code there.
2. Put window trial steps and checks in `apps/desktop/tests/window/`.
3. Update the topic guide and capability evidence. Give a new [Desktop capability](docs/capabilities/README.md#identifiers) its own file.
4. For a user-visible change, add one file in `changelog.d/`.

## Working on a change

- Keep changes focused. Check Git status first and preserve unrelated work.
- For fast feedback, run `just check` (`scripts/check.sh`). Run
  `cargo clean` once a checkout's work is handed off. GitHub Actions
  remains authoritative for cross-platform verification and merging, so
  inspect its results for the exact commit. Keep benchmarks and release
  builds on hosted runners.
- For Desktop, run `./apps/desktop/fetch.sh && ./apps/desktop/check.sh`.
  Window trials open windows. Do not run them on a computer someone is
  using. See [local checks](CONTRIBUTING.md#local-checks) for window
  trials, voice and packaging.
- Check CI scripts with `python3 -B -m unittest discover -s .github/ci`.
- Use synthetic inputs and clean up resources on every exit path. Keep
  personal identifiers and machine paths out of files and commit metadata.
- Get approval before adding runtime dependencies outside the
  [approved set](docs/decisions.md#1--foundation-dependencies-and-size-budget)
  or calling live providers.
- Plan against the [capability specification](docs/capabilities/README.md)
  and [target architecture](docs/target-architecture.md). A change to a
  capability's behaviour updates its status and evidence in the same PR.
- Describe Axio in its own terms. Do not compare Axio with other coding
  agents or cite them as design references in the repository. Open
  protocols and formats that Axio implements, agents that Axio can run,
  and development tools the project uses, are fine to name.

## Orchestration and pull requests

- For solo work, reuse the assigned worktree or start a branch from
  current `main`. Own the change through verification and handoff.
- For coordinated work, the orchestrator assigns each agent a scope,
  base revision and expected checks. Give concurrent writers separate
  worktrees. Sequence overlapping edits and keep reviews read-only.
- Each agent hands back its branch and commit or pending diff, check
  results, blockers and next step. Keep worktrees available until the
  handoff is complete and the work is recoverable.
- CI runs on every push to an open PR, and runners can queue for
  minutes. Finish the [changelog entry](CONTRIBUTING.md#changelog-entries),
  a file of its own in `changelog.d` without a PR number, and other
  predictable follow-up edits before the PR opens, so CI runs once per PR.
- Before handing back, merge current `origin/main` if
  `git merge-base --is-ancestor origin/main HEAD` fails, never rebase or
  force-push, and run `just check` again. Where the Windows target is
  installed, also run
  `cargo clippy --locked --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings`.
  A branch that conflicts with `main` gets no CI run.
- Agents push their finished branch, which starts no CI, and do not
  open the PR. The lead or owner reviews the branch and opens it.
- Follow the [verification](CONTRIBUTING.md#verification) and
  [merge checks](CONTRIBUTING.md#merging) before and after merging.
- The orchestrator reviews and integrates related changes on one branch,
  runs `just check` on the combined result and owns the PR and final
  handoff. Share the PR link when open. Use one PR per outcome, even
  when several agents contribute.
- Use a [pull request](CONTRIBUTING.md#pull-requests) for changes to
  `main`. Never push directly to `main`. Commit, push, open a PR, merge,
  tag or publish only with the owner's authorization.
