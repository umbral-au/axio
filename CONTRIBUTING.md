# Contributing to Axio

We welcome contributions. Outside contributors work from a fork and
follow the same review process. A maintainer approves the workflow runs
for their pull requests before CI starts.

## Choosing a change

- Open a focused PR directly for a documentation correction or a small,
  reproducible bug fix. Include the steps that demonstrate the problem.
- For a larger fix, new command, feature, runtime dependency or change to
  a default, open an issue first. Wait for a maintainer to agree on the
  scope before building it.
- For a sensitive issue, follow the [private reporting guide](SECURITY.md).

## Pull requests

Start a short-lived branch from current `main` and open a PR against
`main`. Keep each PR focused on one outcome, including its tests and
documentation. Split unrelated changes into separate PRs. Open a draft
only when you want early feedback, since CI runs on every push to it.

Use a Conventional Commit title such as `fix(cli): explain unsupported arguments`.
Keep it within 72 characters and use a lowercase imperative subject
without a trailing period. The title becomes the squash commit subject.

If users can notice the change, add a [changelog entry](#changelog-entries).

Every push to an open PR runs again what the PR
[can break](#verification), and a runner can take minutes to start. Finish the work before the PR opens, so CI runs
once per PR:

- Write the changelog entry and make the other follow-up edits you can
  predict, such as links and documentation, before opening the PR.
- Before handing back or opening, merge current `origin/main` into the
  branch if it is behind, then run `just check` again. Check with
  `git merge-base --is-ancestor origin/main HEAD`, since
  `git log origin/main..HEAD` hides an old base. Merge rather than
  rebase or force-push. A branch that conflicts with `main` gets no CI
  run at all.
- Where the `x86_64-pc-windows-msvc` target is installed, also lint for
  Windows, since Windows-only lints otherwise fail only on its runner:
  `cargo clippy --locked --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings`.
  A Linux lint from macOS fails on `openssl-sys`, so leave that to CI.
- Pushing a branch starts no CI. An agent pushes its finished branch
  and hands it back. The lead or owner reviews it and opens the PR.

Use the [PR template](.github/pull_request_template.md) to explain what
changed and why. Give a reviewer a way to reproduce the result. List the
checks you ran, their results and any gaps. Flag compatibility risks or
required migration steps. Request review when the diff is ready and
local checks pass.

### Changelog entries

Write each entry in a new file in `changelog.d`, not in
[CHANGELOG.md](CHANGELOG.md). Start its name with `breaking-`, `added-`,
`changed-`, `removed-` or `fixed-`, then say what changed in lowercase
words, such as `changelog.d/added-find-a-chat.md`:

```markdown
- [Find a chat](apps/desktop/docs/chats.md#return-to-a-chat) by any word in it, also in
  chats you archived.
```

That is the entry as it will stand in the changelog, so links start at
the root of the repository. One file holds one entry, without a heading
or a link to its pull request. The [release](docs/alpha.md#release-a-draft)
adds that link from Git and removes the file. To change an entry that is
still waiting, edit its file and keep its name. CI checks the files on
every pull request:
`python3 -B -m unittest discover -s .github/ci -p test_public_docs.py`.

## Development setup

You need Git. The [GitHub CLI](https://cli.github.com), signed in with
`gh auth login`, shows pull requests and their checks. Local checks need
[rustup](https://rustup.rs) with the toolchain pinned in
[rust-toolchain.toml](rust-toolchain.toml), including rustfmt and clippy.

[just](https://just.systems) is optional. The [Justfile](Justfile) holds
shortcuts, tested with just 1.59. Each recipe prints the command it
runs, so you can run it directly. The `check`, `build` and `live`
recipes build Axio. Only `live` calls paid providers.
`doctor` hides account details. `review` masks standard Git email fields.
Check commit subjects and trailers for personal details before sharing.

| Command | Shows | Exit status |
| --- | --- | --- |
| `just` | The available recipes | 0 |
| `just doctor` | Tool versions, GitHub sign-in and whether the commit email is a no-reply address | 1 only without Git |
| `just status` | This checkout, its branch and local changes | Git's |
| `just review [base]` | Commits, names, trailers and files changed since the branch split from the base (default `main`) | Git's |
| `just worktrees` | Every worktree of the repository | Git's |
| `just check` | The commit, then formatting, lint and tests for the whole workspace, stopping at the first failure | The failing command's, or 1 for a build folder outside the checkout or a moved `HEAD` |
| `just build` | A locked release build for [local evaluation](README.md#try-it-on-real-work), stamped with the commit and a `-modified` suffix if tracked files differ from HEAD | Cargo's |
| `just pr` | `gh pr view` and `gh pr checks` for the branch, in the terminal | gh's |
| `just docs [term]` | The Markdown files, or lines that mention a term | 1 without a match |
| `just live [options]` | A [live check](#live-checks) of the paid providers within the monthly spending cap, or of Stage 07 on OpenCode Go with `--task first-usable` or `--task past-fixes`; `--dry-run` starts nothing | 0 when every run passed |

Run the CLI with `cargo run` or from `target/`. Do not run
`cargo install --path apps/cli`, which would replace an `axio` or `ax` installed
by an earlier release
([decision 15](docs/decisions.md#15--earlier-executables)).

### Worktrees

Use the worktree your tool created for the task. If you need to create
one manually, start from the latest remote branch.

```sh
git fetch origin
git worktree add --no-track -b fix-help ../axio-fix-help origin/main
```

A new worktree needs no setup. It builds into its own ignored `target`
folder; do not share one build folder between checkouts (see
[local checks](#local-checks)). Let the tool that created it handle
cleanup. Once its work is handed off or its pull request merges, run
`cargo clean` in the worktree and in its `apps/desktop` folder: each
checkout's build output can take gigabytes, and as ignored local files
it can stop the tool from removing the worktree. For a manual worktree,
follow the [merge checks](#merging) and confirm no one is using it and no
local work remains, including ignored files, before running
`git worktree remove ../axio-fix-help`.

### Local checks

The [desktop app](apps/desktop/README.md) has its own Rust workspace. For app
changes, run `./apps/desktop/fetch.sh` and then `./apps/desktop/check.sh` in Bash
in addition to the root checks. Use `./apps/desktop/check.sh --voice-local`
for local speech changes. For Rust editor changes, also run
`./apps/desktop/check.sh --window` in a graphical session. The
[desktop checks](apps/desktop/docs/building.md#check-the-build) describe how to run
that test on a virtual X server. The [Linux audio checks](apps/desktop/docs/voice.md#windows-and-linux-local-voice-trial)
use generated speech and a dummy output driver. Run the voice controls
trial with `./apps/desktop/check.sh --voice-window`. All of them build in the
ignored `apps/desktop/target`, keep it for the next run and refuse a build
folder outside the checkout, as described below. The
[dictation crate](apps/desktop/dictation/src/lib.rs) has tests with made-up
sound. No check downloads the speech model. For packaging changes run
`python3 -B -m unittest discover -s apps/desktop/tests` and
`./apps/desktop/package.sh --check-launch`. With `AXIO_KEEP_GOING=1`,
`check.sh` runs the remaining checks after one fails and still fails at
the end. On GitHub the [Desktop workflow](.github/workflows/desktop.yml)
runs the tests beside the window trials and packaging, in two jobs for
each system. An ordinary pull request tests the variant that ships, on
Linux and Windows. [Voice code](#verification) and every run after a
merge add local voice there, in a third job, and the voice window trial.
Changes that need a Mac add its window trials, with the AppKit text views.
Every run after a merge adds its tests too. `./apps/desktop/check.sh
--shipped` leaves out a second round of the tests with the interface of Linux
and Windows. Without the option the command runs both rounds.
Each system runs the editor in a real window and opens a development
package. Linux uses Xvfb. Packages stay on the runner and are never
attached to the release.
CLI builds on all platforms remain independent of GPUI.

A new or updated dependency may stop the tests or `./apps/desktop/check.sh`
with a message about its licence. If the package leaves the text out, copy
it from the project's repository as the message says. If the licence is
not approved, ask before changing the list in
[`scripts/notices.py`](docs/alpha.md#licences).

Dependabot proposes updates once a week, for the engine and for Desktop
in pull requests of their own. An update can bring packages that were not
there before. Look for new names in the lockfile and get approval for
them as for any other new package. Dependabot waits until a version is a
week old, except for security updates, but may miss one that another
package brings along. So look up the dates of all new versions, and merge
once each is at least a week old.

`just check` runs the formatting, lint and test commands from CI in
order, with the pinned toolchain, and stops at the first failure:

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --no-fail-fast --locked --workspace
```

It exits with the failing command's status. It never rewrites files or
installs a toolchain; run `cargo fmt --all` yourself to apply formatting.
It uses at most four build jobs and test threads.

Before building, it asks `cargo metadata` where Cargo will build, which
accounts for `CARGO_TARGET_DIR`, `CARGO_BUILD_TARGET_DIR`,
`CARGO_BUILD_BUILD_DIR` and every Cargo configuration file. It stops if
that folder is outside the checkout, even through a symbolic link:
Cargo judges freshness by file times, so in a folder shared with
another checkout, this checkout's older sources can look fresh against
the other's outputs, and the tests would run the other checkout's code.
Each worktree therefore keeps its own build cache in its ignored
`target` folder. The script prints the commit it checks and whether
tracked files have uncommitted changes, and fails if `HEAD` moves
during the run. At the end it prints the build folder's size as a
reminder to run `cargo clean` once the work is handed off.

The script runs on macOS and Linux. It compares POSIX paths, so under
Git Bash on Windows it refuses every build folder; on Windows, run the
three commands above directly from the checkout.

Local checks are fast feedback on one platform. GitHub Actions remains
authoritative: it runs on Linux, macOS and Windows, checks privacy and
catches leftover temporary files. CI runs for each pull request
revision, after each merge to `main` and daily, and `just pr` shows the
latest checks. Uncommitted work has no hosted result. [Merging](#merging) lists
what must pass.

### T3 Code

[t3.json](t3.json) starts new T3 Code threads in their own worktree and
declares six actions for these recipes. In the thread details
panel, open the project actions menu. Under **From t3.json**, select
each action you want to import. Actions run in the thread's checkout
and use `just -f Justfile` to avoid picking up a parent directory's
justfile. None runs automatically.

Imported actions are copies, so later changes to `t3.json` do not
update them. The menu offers an entry only while no imported action
shares its name or command. To update an action, delete the old copy
in its editor, then import the entry again.

## Before pushing

Review `git diff --cached` and the author and committer shown by
`git log -1 --format=fuller`. Use your GitHub username and
[GitHub no-reply address](https://docs.github.com/en/account-and-profile/how-tos/email-preferences/setting-your-commit-email-address).
Inspect any trailers and the final squash message too. Hosted checks
run after a push, so they cannot prevent the first disclosure.

Use synthetic examples. Keep credentials, local paths, real sessions,
personal data, build output and generated caches out of commits. CI
checks commit metadata and tracked files for machine-local addresses
and common home paths. It also flags tracked files matching the root
`.gitignore`. These checks cover only those patterns.

## Verification

GitHub Actions checks formatting, lint and tests on hosted runners and
is authoritative for merging. Lint and test commands must include
`--workspace` so the engine’s tests run alongside the root CLI tests.
Run [local checks](#local-checks) for fast feedback before pushing.
Keep benchmarks and release builds on hosted runners. The CI workflow
reads repository contents and requires no provider credentials.
The repository variable `MAC_RUNNER` can name another Mac for pull
requests from this repository's own branches. If it is empty, and for
forks and all other runs, the Mac job uses `macos-latest`.

Behaviour changes are test-driven. Write the regression test first, run
it against the unchanged code and see it fail, then make it pass. Show
that evidence under "How to verify" in the PR description: the test's
name, the command and the failing result before the fix. The regression
test stays in the final change. CI then runs once, on the finished
change, so a PR needs no failing draft run.

Linux checks repository privacy and the CI scripts on every PR.
[Classification](.github/ci/changes.py) decides what else a PR needs:

| Change | Runs |
| --- | --- |
| Documentation only | Nothing else |
| The engine: anything outside `apps/desktop/` | The engine's checks on Linux and Windows |
| Desktop: its sources, tests and sample | Desktop on Linux and Windows, in the variant that ships |
| An engine file that Desktop compiles or reads | Both |
| Sign-in and keys, starting and stopping processes, the release, a manifest or lockfile, a file with code for the Mac | For Desktop, the window trials on a Mac too. [Run the tests on your own](#checks-on-a-mac) |
| Desktop's voice code, or the workflow and scripts that build it | Desktop also in its second variant, with local voice and the voice trial |
| A path on none of its lists, a doubt, or a push with the label `full` | Everything |

The engine's checks are formatting on Linux, Clippy, workspace tests and
offline script tests, and that the program [ships](.github/ci/shipped.py)
without a feature for tests. Their [script](.github/ci/verify.py) checks
temporary files and goes on after a failed check, so one run shows every
fault. If the engine did not change, `check (ubuntu-latest)` says so in
its summary. `check (windows-latest)` is skipped then, which GitHub counts
as passed.

The job `gate` reports on every PR. It is red unless each job on Linux
and Windows, in the engine and in Desktop, that classification asked for ran and passed, and also if
classification itself failed. Read `gate` first: it names every job at
fault. It does not wait for a Mac. If the change needs one, a notice names
the check to read and the scripts to run before the merge.

### Checks on a Mac

Every change that is not documentation is checked on Windows before the
merge. A change needs a Mac before the merge only where that system may do
something in its own way: sign-in and keys, processes, the release,
manifests and lockfiles, and files with code for it. Tests do not count.
Everything else runs on a Mac after the merge, also approvals and deleting.

There are few hosted Macs, so a pull request takes one only for the window
trials. Run `./scripts/check.sh` for the engine and `./apps/desktop/check.sh`
for Desktop on a Mac of your own, on the exact commit, and say so in the pull
request. They run again on `main`. If you have no Mac, expect a difference in
shared code, such as timing, paths or the size of a window, or change a
workflow's job on the Mac, add the label `full`.

The classifier itself finds the engine files that Desktop reads, before and
after the change, so no list names them. Two tests keep the other lists
complete. [One](.github/ci/test_sources.py) fails
when code that deletes, overwrites, renames, starts or ends something is
on no list. Add the file to `RISKY` if a Mac does it in its own way, to the
test's `SAME_ON_A_MAC` if not, or to its `EXCEPTIONS` with the reason why it
is not risky. [The other](.github/ci/test_changes.py) fails when code
for local voice is in a file that no list names.

With local voice, Linux and Windows run only the tests that it adds or
changes. All others run beside them without it, and with it on the Mac after
the merge. [A test](.github/ci/test_voice_tests.py) fails when it would leave
out one that names the feature, or a function or constant that the feature
changes. Put such a test in a module `voice`, or name it in `voice_tests` in
[check.sh](apps/desktop/check.sh). If the test can't tell the difference, add
the function to `UNSEEN` in [voice_tests.py](.github/ci/voice_tests.py) with
the reason.

Source files have [at most 1,000 lines](.github/ci/test_lengths.py). Tests may
have more. The files that were longer before are in
[a list](.github/ci/long_files.txt) with their length, which only goes down.
If you make one shorter, run `python3 -B .github/ci/lengths.py` and commit the
list. If a long file moves or the list has a merge conflict, add `--anew`.

A label only adds checks. `full` starts all of the Mac's at once, since
Linux and Windows run on every change to code anyway. It doesn't bring back
what a change did not need there: Windows for documentation, the engine for a
Desktop change and the other way round, or the variant with local voice. The
next push does, for which the label asks for everything, or the merge.

Every merge to `main` and the daily run check everything: the engine and
Desktop on Linux, Windows and macOS. The daily run leaves out a commit that
one run on `main` has [tested completely](.github/ci/tested.py): every job
passed, also the three on the Mac, and none was cancelled or skipped. If
GitHub gives no clear answer, everything runs, and by hand it always does.
A run that has started finishes. A
newer commit replaces one that still waits, which GitHub shows as
cancelled. The Mac jobs wait on their own. A failure on `main` comes
before other work.

After several merges in a row, merge nothing until the newest commit
passes a complete run on Linux, Windows and the Mac.
Until that run is green, `main` does not count as good, and no alpha is
published from it. For an alpha, the [release run](docs/alpha.md#release-a-draft)
on the last merge's commit is that run, since it checks the same.

On Linux and Windows a Desktop pull request starts from the outside
packages that such a run built, if the machine's compilers and system
libraries, the Rust version and the build settings are the same. If only
lockfiles, manifests or the scripts' calls to Cargo changed since, it
takes the newest such set and Cargo builds what is new. If there is
none, it builds everything itself and takes longer. Its log says which
of the three it was and what changed. A new machine image with the same
compilers and libraries changes nothing.
[dependencies.py](.github/ci/dependencies.py) names what counts and takes
out Axio's own packages. Only the run after a merge saves them, once for
each name, and releases never use them.

Classification compares the PR merge commit against its first parent.
Only regular Markdown outside code, test, build and fixture folders
counts as documentation, and instruction files (`AGENTS.md`) never do.
When the engine did not change, Linux rechecks the diff and lists the
files. Any doubt or empty diff runs everything. Update the [public sources](docs/public-docs.md)
when supported behaviour changes.

Everything can also be started by hand. [Performance reports](.github/workflows/resume.yml)
run separately, nightly or by hand. Review size and
allocation growth and record measurements in the [ledger](docs/performance.md#ledger).
See [decision 35](docs/decisions.md#35--checks-that-match-the-change).

### Try chosen tests

To hunt a fault that only Windows or Linux shows, or to see whether a
repaired test holds, start [Try chosen tests](.github/workflows/try.yml)
on your pushed branch. It builds only what the tests need and repeats
them up to 20 times. You need write access to the repository.

```sh
gh workflow run try.yml --ref my-branch -f system=Windows -f part=desktop \
  -f names="drafts::queues saved" -f times=10
```

| Part | Names |
| --- | --- |
| `engine` | The workspace's tests, by all or part of a name as in Cargo |
| `desktop` | The same for the app and its dictation crate, in the variant that ships |
| `window` | [Window trials](apps/desktop/tests/window/trials.py), by whole names. A wrong one lists the right ones |

It stops at the first red round. With `-f go_on=true` it runs them all.
The summary lists what ran, each round and how long everything took. A
name that matches no test is red. It has no Mac and no local voice.

Such a run is no check of a change. `gate` never counts it, and a merge
still needs its own green run. The chosen tests also run without the
others beside them, so a fault that needs a busy computer may stay hidden.

Live provider runs are [live checks](#live-checks): a maintainer starts
them by hand from their own terminal, within the owner's monthly
spending cap. Routine CI never calls a paid provider.

Tests own their temporary files, listeners and child processes. Clean
them up on success, failure and early return. Use a private temporary
directory per fixture and wait for child processes to exit. CI also
checks that the test run leaves its temporary directory empty.

## Live checks

A live check runs Axio against real providers on a small synthetic
task ([decision 18](docs/decisions.md#18--live-check-budget)), or on
bugs from Axio's own public history
([decision 28](docs/decisions.md#28--stage-07-acceptance-and-the-unsigned-alpha)).
Only a
maintainer starts one, by hand, from their own terminal, with keys from
their own environment. No workflow runs it, GitHub holds no provider
key, and routine CI never calls a provider.

The edit task, the default, changes one word in one file with each paid
provider, OpenAI and Anthropic. These runs share one cap of US$10 a
calendar month (UTC) across all providers.

```sh
just live --dry-run
just live
just live --provider openai --openai-model gpt-5.4-mini
```

The first prints the worst case and the month's budget and spends nothing.
The second runs every provider.

`just live` builds `axio` from the checkout with `cargo build --locked`,
stamped with the commit as `just build` stamps its build, then runs
[`scripts/live.py`](scripts/live.py), which needs only
Python 3. Each run takes its key from its own provider's variable,
`OPENAI_API_KEY` or `ANTHROPIC_API_KEY`, and receives no other key. The
default models are the cheapest suitable ones in the catalogue,
`gpt-5.4-nano` and `claude-haiku-5-5`. A model whose catalogue entry
lacks prices or a context window is refused, since its cost is unknown.

Before anything starts, the check prints the most each run could cost,
what the month has spent and what is left. It refuses to start when the
worst case is more than what is left. A run stops once its requests
cost its allowance, US$0.05 unless `--allowance` sets another. Replies,
automatic compaction's summary requests included, count at their
estimated cost. A request Axio sent again after a failure that may have
been billed, and a summary request that failed, count at a request's
worst case.
[Live checks](docs/architecture/operations.md#live-checks) explains the bound.

The first-usable task is the [Stage 07](docs/roadmap.md#07--first-usable)
task on OpenCode Go with `deepseek-v4.1-flash`. Axio finds and fixes a
planted bug in an invented Python project, is stopped while its tests
run, and continues the session. The check then judges the result
itself: the tests pass in its own run, only the source file the fix
needs has changed, and nothing outside the project has. It needs
`OPENCODE_GO_API_KEY`, which no other run receives, and `python3` on
`PATH`, or `python` on Windows.

```sh
just live --task first-usable --dry-run
just live --task first-usable
```

OpenCode Go is a subscription, so these runs are not charged to the cap.
They are bounded in tokens instead. Axio compacts each request's context
below 128,000 tokens and asks for at most 32,768 output tokens, and the
run stops once its requests use 500,000 tokens, unless
`--token-allowance` sets another figure. The dry run
prints the worst case: 982,304 tokens with the defaults. Before
starting, the check reads the subscription's usage from OpenCode Go,
sending the key only there, and prints the rolling 5-hour, weekly and
monthly percentages. It refuses to start when a window is rate-limited
or the rolling window is at or above 80%, or `--usage-threshold`. It
reads the usage again afterwards and records both.

The past-fixes task gives Axio real bugs from its own history, on the
same model and with the same key, usage checks and token bound, or on
OpenAI or Anthropic within the cap with `--provider`.
[`scripts/past_fixes.json`](scripts/past_fixes.json) names fixes merged
to `main`. Each entry has a bug report that describes what a user saw,
not the fix, the regression tests the fix added, its test files and
the one test command the model may run. The test files are every
command test under `apps/cli/tests/` the fix changed, so none still expects the
old behaviour, but not unit tests in `apps/cli/src/`, which would show the new
code. For each fix, the check exports the fix's parent with
`git archive` into a temporary folder, so the project has no `.git` and
no later history, adds only the fix's test files, and builds the tests
before Axio starts. Axio may edit and create files and run that
command, nothing else, and the prompt asks it to change only Rust
source, adding a file if the fix needs one. The check then runs the
regression tests itself. A fix passes when they pass, its test files
are still the fix's versions byte for byte, only Rust files outside the
tests have changed or been added and nothing outside the project has.
Otherwise it fails and names each reason. A fix that does not pass
keeps Axio's events and its last lines on stderr, keys redacted, in
`live-transcripts` beside the record, readable only by you, so you can
see what Axio did. The task runs on Linux and macOS, and needs `git`, `cargo` and a checkout with `main`'s history.

```sh
just live --task past-fixes --dry-run
just live --task past-fixes
just live --task past-fixes --fix launcher-name
just live --task past-fixes --verify-tasks
just live --task past-fixes --provider anthropic --anthropic-model claude-haiku-5-5
just live --task past-fixes --provider openai --openai-model gpt-6-luna
```

`--dry-run` prints each fix's token bound and starts nothing. Without
`--fix`, which you can repeat, every fix in the table runs.
`--verify-tasks` checks the table without a model.

The builds use your own toolchain and crate cache, offline, through
`CARGO_HOME` and `RUSTUP_HOME`, while `HOME`, Axio's folders and the
build output stay in the run's folder, which is removed however the
run ends, short of the check being killed. A build stops after 20
minutes, a test run after 15 and Axio's run after 30. Each fix has its own token allowance in the table, sized from
the code it needs to read, and `--token-allowance` replaces all of
them. The dry run prints each fix's worst case, its allowance plus two
requests, and the total. The usage check runs before the first fix and
after each one, and the check stops before the next fix when a window
is rate-limited or the rolling window reaches the threshold.

With `--provider anthropic`, the fixes run on Anthropic, on
`claude-haiku-5-5` unless `--anthropic-model` names another, and with
`--provider openai` on OpenAI, on `gpt-5.4-nano` unless
`--openai-model` names another, so a fix that fails on every model
points at Axio rather than the model. These runs are charged to the
US$10 cap like the edit task's, take only that provider's key and read
no OpenCode Go usage. Each fix stops once
its requests cost US$1.00, unless `--allowance` sets another figure.
Axio compacts each request below 128,000 tokens, as on OpenCode Go, so
a request costs at most that input and 32,768 output tokens at the
model's dearest rates, long-context prices included: US$0.1620 for
`claude-haiku-5-5`, where its million-token window would allow
US$0.71. Each fix costs at most its allowance and two requests,
US$1.33 by default and US$5.30 for all four. The dry run prints each
fix's bound, the total and the month's spending, and the check refuses
to start when the total is more than the month has left.

`--verify-tasks` runs no model and needs no key. For each fix it builds
the parent with the fix's tests and the fix itself, each in its own
temporary folder, and checks that the regression tests fail at the
parent and pass at the fix, that the test command leaves the project
unchanged and that the report names no identifier or file the fix
changed. Run it
after editing the table. CI does not run it, since it builds Axio twice
for each fix.

The spending record is `live-spending.json` in Axio's data folder:
`$XDG_DATA_HOME/axio`, or `~/.local/share/axio`, on Linux and macOS, and
`%LOCALAPPDATA%\axio` on Windows. `AXIO_LIVE_RECORD` names another
file. Totals are per machine. Each run is recorded at its worst case
before it starts and settled at its estimated cost when it ends, so a
check that crashes leaves its run counted at the worst case. Each run
also records its task, outcome and reason, its turns, replies, tool
calls and tokens, and the commit `axio --version` reports. A
first-usable run is marked as covered by the subscription, with no
dollar cost, and records its usage before and after. The past-fixes
task records each fix the same way, with the fix's name, commit,
regression test results and changed paths, then a summary entry with
how many of them passed. On Anthropic each fix is recorded at its cost,
as an edit run is, and the summary adds nothing to the month. When a
stage completes, summarise its live runs in the docs. The check refuses
a record in `~/.axio` or `~/.config/axio`, which an earlier, separate
Axio install uses, and points Axio's own folders at a temporary folder
for each run, so neither it nor its tests touch anything there.

The check's own tests run offline in CI with
`python -B .github/ci/side_by_side.py scripts`. It gives each test class
a process of its own and runs up to four at once, so classes must not
share a port, folder or file. They drive a fake `axio`,
and the built one against loopback servers, with synthetic keys and a
temporary record. The past-fixes tests use a tiny invented Rust project
in a temporary Git repository instead of Axio's source.

## Merging

Maintainers may merge their own routine changes. A maintainer reviews
outside contributions before merging. Get a second review for changes
to authentication, data access, workflow permissions or publishing.

1. Check the final diff and resolve blocking feedback. Confirm the branch
   still integrates with the current base.
2. Verify that `gate` passed on the latest PR revision. Investigate
   failures on any platform. `gate` does not wait for a Mac. When it says
   that the change needs one, read the engine's and the app's tests there
   yourself, or the same checks run on another Mac at the same commit, and
   say so in the pull request. The window trials on the Mac may come after
   the merge. Rerun interrupted required jobs manually.
3. Squash with the reviewed title. Confirm the resulting tree on
   `main` before removing the temporary branch.
4. Read the run after the merge, also on the Mac, which many changes meet
   there for the first time. If it is red, repair `main` or
   take the change back before merging more into that area. A red Mac or
   Windows on `main` stops merges of Desktop changes until it is repaired.

The `main` ruleset requires a pull request, squash merging, `gate` and
the engine's checks on Linux and Windows, of which a skipped one counts
as passed. It refuses force pushes and
deletion. Both rehearsal and release require the engine and Desktop to
pass on all three platforms on the candidate revision.
Merging does not publish a release.
