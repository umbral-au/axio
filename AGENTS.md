# Axio

Read [CONTRIBUTING.md](CONTRIBUTING.md) before editing. This standalone
Rust workspace contains the `axio` CLI in `apps/cli` and the engine, runtime,
terminal renderer and provider codecs under `crates/`. Desktop in
`apps/desktop` is a workspace of its own. See
[architecture](docs/architecture.md) for ownership and interruption
limits. CLI tests are in `apps/cli/tests/cli.rs`.

- Keep changes focused. Check Git status first and preserve unrelated work.
- For fast feedback, run `just check` (`scripts/check.sh`). It runs CI's
  formatting, lint and test commands for the whole workspace with the
  pinned toolchain and names the commit it checks. It refuses a build
  folder outside the checkout, since a shared one can test another
  checkout's code, and fails if `HEAD` moves during the run. Run
  `cargo clean` once a checkout's work is handed off. GitHub Actions
  remains authoritative for cross-platform verification and merging, so
  inspect its results for the exact commit. Keep benchmarks and release
  builds on hosted runners.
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
- A PR runs only what it can break: the engine, Desktop or both, on
  Linux and Windows. A Mac runs there only for sign-in, keys, processes,
  the release, manifests and files with code for it, and Desktop's local
  voice and voice trial only for voice code.
  [The lists](.github/ci/changes.py) and the label `full` ask for them.
  The job `gate` must be green. It does not wait for the Mac, whose
  checks somebody reads before merging a change that needs them.
  Everything runs after the merge: if it is red on `main`, fix that
  before other work, so whoever merges reads that run. A red Mac or
  Windows there stops merges of Desktop changes until it is repaired.
  After several merges in a row nobody merges until the newest commit is
  green on all three systems. Rehearsal and release need the engine and Desktop
  on all three platforms. Performance reports run nightly and on demand.
- The orchestrator reviews and integrates related changes on one branch,
  runs `just check` on the combined result and owns the PR and final
  handoff. Share the PR link when open. Use one PR per outcome, even
  when several agents contribute.
- Use a [pull request](CONTRIBUTING.md#pull-requests) for changes to
  `main`. Never push directly to `main`. Commit, push, open a PR, merge,
  tag or publish only with the owner's authorization.
