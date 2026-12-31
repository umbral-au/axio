# Decisions

The owner's decisions on the plan, recorded 14 December 2026. Each entry
says what was decided, what it changes and what stays open. A later
decision that changes one of these adds a new entry and marks the old
one as superseded. The [target architecture](target-architecture.md#decisions)
lists which design choices are made now and which can wait.

These decisions supersede the open requests in
[Stage 03 design][stage-03-design] and the
[dependency evaluation][dependency-evaluation], which stay in the Git
history as the evidence behind them.

[stage-03-design]: https://github.com/umbral-au/axio/blob/477dff70951852119dad6cf22292113feaac6491/docs/stage-03-design.md
[dependency-evaluation]: https://github.com/umbral-au/axio/blob/477dff70951852119dad6cf22292113feaac6491/docs/stage-03-2-dependencies.md

| # | Decision | Status | Unblocks |
| ---: | --- | --- | --- |
| 1 | [Foundation dependencies and size budget](#1--foundation-dependencies-and-size-budget) | Decided | Transport, pull request 5 |
| 2 | [First provider and live testing](#2--first-provider-and-live-testing) | Decided. [Decision 18](#18--live-check-budget) sets the cap and allows local runs only | Pull request 7 |
| 3 | [Reuse from the earlier codebase](#3--reuse-from-the-earlier-codebase) | Decided | Stages 04–06 |
| 4 | [Verification weight](#4--verification-weight) | See [decision 27](#27--pull-request-and-release-checks) | Every pull request |
| 5 | [Performance targets](#5--performance-targets) | Decided | Every stage |
| 6 | [Default approval mode](#6--default-approval-mode) | Decided. Mode names are still working names | Stages 04 and 05 |
| 7 | [Command names](#7--command-names) | Decided | Stage 03 |
| 8 | [Data location and earlier data](#8--data-location-and-earlier-data) | Decided. Variable and file names are still working names | Stage 06 |
| 9 | [Subscription sign-in](#9--subscription-sign-in) | Decided | Stage 08 |
| 10 | [Files from other tools](#10--files-from-other-tools) | Decided | Stages 07 and 10 |
| 11 | [Extension tiers](#11--extension-tiers) | Decided | Stage 10 |
| 12 | [Platform tiers](#12--platform-tiers) | Decided | Stages 05 and 07 |
| 13 | [Linux TLS backend](#13--linux-tls-backend) | Chosen by measurement | Stage 03 on Linux |
| 14 | [Repository visibility](#14--repository-visibility) | Decided. Public since 14 December 2026 | Enforced merge conditions |
| 15 | [Earlier executables](#15--earlier-executables) | Decided | Development now, Stage 12 |
| 16 | [Agent Client Protocol version](#16--agent-client-protocol-version) | Decided | Stage 10 |
| 17 | [Terminal text tables and test emulator](#17--terminal-text-tables-and-test-emulator) | Decided | Pull requests 9 and 10 |
| 18 | [Live check budget](#18--live-check-budget) | Decided. [Decision 28](#28--stage-07-acceptance-and-the-unsigned-alpha) allows Axio's own public source as input | Live runs, Stage 07 acceptance |
| 19 | [Local model servers](#19--local-model-servers) | Decided | Stage 08 local servers |
| 20 | [Implementation and acceptance](#20--implementation-and-acceptance) | Decided. [Decision 28](#28--stage-07-acceptance-and-the-unsigned-alpha) sets Stage 07's acceptance | Every stage |
| 21 | [Project settings trust](#21--project-settings-trust) | Decided | Pull request 18, Stage 09 |
| 22 | [Documentation-only pull requests](#22--documentation-only-pull-requests) | See [decision 27](#27--pull-request-and-release-checks) | Documentation pull requests |
| 23 | [Resume timing schedule](#23--resume-timing-schedule) | See [decision 27](#27--pull-request-and-release-checks) | Faster pushes to `main` |
| 24 | [Equivalent runs on main](#24--equivalent-runs-on-main) | See [decision 27](#27--pull-request-and-release-checks) | Faster pushes to `main` |
| 25 | [Content search backend](#25--content-search-backend) | Decided | Content search (TOOL-012) |
| 26 | [Re-runs after runner shortages](#26--re-runs-after-runner-shortages) | See [decision 27](#27--pull-request-and-release-checks) | macOS results without a re-run by hand |
| 27 | [Pull request and release checks](#27--pull-request-and-release-checks) | Decided. [Decision 35](#35--checks-that-match-the-change) sets what runs when | CI and release rehearsal |
| 28 | [Stage 07 acceptance and the unsigned alpha](#28--stage-07-acceptance-and-the-unsigned-alpha) | Decided | Stage 07 acceptance, `v0.1.0-alpha.1` |
| 29 | [Markdown in Axio Desktop](#29--markdown-in-axio-desktop) | Decided | Rendered replies in Axio Desktop |
| 30 | [The second alpha](#30--the-second-alpha) | Decided | `v0.1.0-alpha.2` |
| 31 | [Speech recognition in Axio Desktop](#31--speech-recognition-in-axio-desktop) | Decided | Dictation on every desktop system |
| 32 | [Pictures in Axio Desktop](#32--pictures-in-axio-desktop) | Decided | Pictures in a message |
| 33 | [Web search in Axio Desktop](#33--web-search-in-axio-desktop) | Decided | Web search for one chat |
| 34 | [Worktrees under one heading](#34--worktrees-under-one-heading) | Decided | Showing a project and its worktrees |
| 35 | [Checks that match the change](#35--checks-that-match-the-change) | Decided | Shorter waits on pull requests, Desktop checks on `main` and before a release |
| 36 | [The third alpha](#36--the-third-alpha) | Decided | `v0.1.0-alpha.3` |
| 37 | [The fourth alpha](#37--the-fourth-alpha) | Decided | `v0.1.0-alpha.4` |

## 1 · Foundation dependencies and size budget

**Decision.** These runtime dependencies are approved for Stages 03 to 06
without a further request for each crate:

- `tokio`, limited to the current-thread runtime and the `net`, `time`,
  `process`, `sync` and `io-util` features;
- `hyper` 1.x as an HTTP/1.1 client, with `http-body-util`;
- `native-tls` with `tokio-native-tls` on macOS and Windows;
- for saved API keys, the approved `security-framework` bindings on
  macOS and the Credential Manager feature of `windows-sys` on Windows;
- `serde` and `serde_json`, including derives in `axio-core` for
  protocol and storage types;
- `sha2` for change-ledger content hashes;
- `crc32c` for the session log, or an equivalent small CRC of Axio's
  own;
- one Linux TLS backend, chosen under [decision 13](#13--linux-tls-backend).

There is no DNS crate. Name lookup uses the platform resolver through
the existing `libc` and `windows-sys` bindings.

For ChatGPT sign-in, `ring` supplies secure randomness, signature
verification and authenticated encryption. `base64` encodes and decodes
OAuth and identity data. These additions are specific to [plan
access](architecture/providers.md#chatgpt-plan-access).

**Budget.** The headless agent with one provider stays at or under
3 MiB stripped, measured with a size-optimised shipping profile: opt-level
`z` or `s`, fat LTO and one codegen unit. Routine CI keeps its current
profiles. The [dependency evaluation][dependency-evaluation]
measured Hyper with native TLS and a resolver crate at 1.52 MB
size-optimised and 2.82 MB in an ordinary release. The resolver accounted
for about 1.7 MB of that. If Linux needs rustls with AWS-LC, the Linux
budget is raised and the ledger says why.

**Still needs approval.** Any crate outside this set.
[Decision 17](#17--terminal-text-tables-and-test-emulator) adds the
Unicode tables for `axio-term` and a terminal emulator for its tests.
[Decision 25](#25--content-search-backend) adds `regex-lite` for content
search. Every addition is recorded in the size ledger.

## 2 · First provider and live testing

**Decision.**

- OpenAI Responses is the first provider, because its codec exists
  ([PRV-017](capabilities/providers.md#prv-017--openai-responses)).
- Anthropic Messages is the second wire format, before Stage 07.
- A local Chat Completions-compatible model server covers protocol tests
  that need no spend.
- Live runs are manual, and routine CI never calls a live provider.
  This entry first also allowed a manually dispatched workflow with a
  repository secret; [decision 18](#18--live-check-budget) replaced it
  with local runs only.
- A monthly spending cap applies to all live runs. The owner sets the
  amount before the first one.

## 3 · Reuse from the earlier codebase

**Decision.** Port selected modules from the earlier Axio codebase with
review and re-derived tests. Do not revive its workspace. Candidates are:

- change tracking, text cleaning and search;
- the permission rule matcher and its shell differential test;
- the sandbox launchers, secret handling and private-path rules;
- the editor, Markdown, highlighting and paste handling;
- the session record reader;
- pseudo-terminal scripts and stream fixtures.

A port is reviewed like new code. Its tests describe today's behaviour,
its pull request names the module it ports, and it carries no personal
metadata.

## 4 · Verification weight

**Decision.** Verification is tiered:

- Routine CI on three platforms runs for every change.
- The size ledger and allocation counters run for every pull request
  once they exist.
- A pull request that changes only documentation runs a shorter check
  on Linux instead of both
  ([decision 22](#22--documentation-only-pull-requests)).
- A push to `main` whose tree already passed full CI on all three
  platforms reuses that run, and a nightly run verifies `main` in full
  ([decision 24](#24--equivalent-runs-on-main)).
- Performance jobs run only when a measured path changes, as the
  [tiers](performance.md#how-these-are-measured) list.
- A full hosted record is made when a stage completes.
- New performance results are rows in the
  [ledger](performance.md#ledger), not prose sections.

The rules on cancellation, cleanup and privacy apply to every change
without exception. The time from review to merge is recorded per stage
to check that this helps.

## 5 · Performance targets

**Decision.** The [targets for the agent](performance.md#targets-for-the-agent)
are adopted. They separate local, headless and interactive work and add
interactive and long-session targets. The earlier 512 KiB executable
stretch becomes a regression guard for the offline core.

## 6 · Default approval mode

**Decision.** Until containment ships, reads inside the workspace run
automatically, and edits and commands ask, with exact approvals and
session rules. Once containment works on macOS and Linux, the default
becomes contained automatic work inside the workspace, with escalation
on denial. Where containment is unavailable, Axio keeps asking.

**Still open.** The names and number of permission modes, which stay
working names until the first terminal release
([interaction open question 9](interaction.md#open-questions)).

## 7 · Command names

**Decision.**

| Use | Command |
| --- | --- |
| Interactive session | `axio` |
| One headless task | `axio ask "…"` |
| Machine-readable events | `--json` |
| The line-delimited RPC protocol | `axio rpc` |
| The Agent Client Protocol | `axio acp` |

Slash commands, keys and other flags remain working names until the
first terminal release.

## 8 · Data location and earlier data

**Decision.** Axio uses each platform's directories:

- `$XDG_CONFIG_HOME/axio`, `$XDG_DATA_HOME/axio` and
  `$XDG_CACHE_HOME/axio`, with their standard defaults, on Linux and
  macOS;
- `%APPDATA%\axio` and `%LOCALAPPDATA%\axio` on Windows.

One environment variable moves all of it into a single directory. Its
name is not `AXIO_HOME`.

Beta releases from an earlier, separate Axio codebase used `~/.axio`,
`AXIO_HOME` and project `.axio/` folders. This Axio never reads, writes
or migrates that data:

- Inside the platform directories, it uses only names earlier releases
  did not use.
- `axio doctor` notes when `~/.axio` exists and explains that this
  version does not use it.
- Project settings use a new file name inside `.axio/`. An earlier
  `.axio/settings.json` is ignored with a one-line notice.

**Cost.** Data is spread over up to three directories unless the
variable is set.

**Still open.** The variable's name and the project settings file name,
which are settled with the other working names.

## 9 · Subscription sign-in

**Decision.** API keys, cloud credentials and local servers come first.
Subscription sign-in is added only through a flow the provider documents
for third-party clients, and Axio always identifies itself as Axio. The
subscription entries in [Providers](capabilities/providers.md) stay
*Research required* until a provider documents such a flow.
[PRV-052](capabilities/providers.md#prv-052--sign-in-with-an-openai-subscription)
records the published conditions for local ChatGPT plan access.

## 10 · Files from other tools

**Decision.**

- Axio reads `AGENTS.md` and skills in the Agent Skills format natively.
- Hooks and tool-server definitions follow Axio's documented formats.
- Other tools' instruction files and skill folders can be imported only
  on explicit request ([EXT-057](capabilities/extensions.md#ext-057--import-instructions-and-skills-from-other-tools)).
- Axio never writes to other tools' files.

## 11 · Extension tiers

**Decision.** Extensions use four tiers: declarative files, hooks, tool
servers and extension processes, as set out under
[Extensions](target-architecture.md#extensions). Third-party code never
runs inside the engine. In-process scripting waits for a demonstrated
need.

## 12 · Platform tiers

**Decision.**

- **Tier 1:** every change is verified there, and a regression blocks
  merging.
- **Tier 2:** built and tested, with known gaps labelled instead of
  blocking.

macOS and Linux are tier 1 for everything. Windows is tier 1 for headless
use and tier 2 for the interactive terminal until its Stage 05 suite
passes. Containment on Windows comes later.

## 13 · Linux TLS backend

**Decision.** Choose from early prototype 5 in the
[roadmap](roadmap.md#plan), which measures new-process cost and size for
native-tls with system OpenSSL, rustls with ring and rustls with AWS-LC.
Until then, the transport keeps the backend behind one module.

## 14 · Repository visibility

**Decision.** The repository is public. The owner made it public on
14 December 2026 instead of waiting for Stage 07, so that hosted CI runs
on every platform at no cost and `main` can enforce the merge conditions
in [CONTRIBUTING](../CONTRIBUTING.md#merging).

- **Ruleset on `main`:** changes arrive through a pull request with all
  three platform checks passing, and merge by squash. Force-pushes and
  deletion are refused, and nobody bypasses the ruleset.
- **Ruleset on tags:** `v*` tags can be created, but not moved or deleted.
- **Outside contributors:** workflow runs for their pull requests wait
  for a maintainer's approval.
- **Security:** private vulnerability reporting is on, and so is secret
  scanning with push protection.

## 15 · Earlier executables

**Decision.** Earlier releases installed `axio` and `ax` into Cargo's bin
directory. Development builds must not replace them. Use `cargo run` or
the executable in `target/`, and do not run `cargo install --path apps/cli`.
Installers replace the earlier executables in Stage 12, with migration
notes.

## 16 · Agent Client Protocol version

**Decision.** Implement version 1 first. Shape Axio's events so that
version 2 needs no engine change.

## 17 · Terminal text tables and test emulator

**Decision.** `axio-term` may use `unicode-width` for display width and
`unicode-segmentation` for grapheme clusters. It may also use `vt100` as
a development-only dependency, to replay recorded output against golden
screens in tests. `vt100` never ships in an executable. Each crate is
recorded in the size ledger when it is added.

**Changes.** Roadmap pull request 9 can start, and
[interaction open question 1](interaction.md#open-questions) is settled.

**Still open.** Disputed emoji widths
([interaction open question 7](interaction.md#open-questions)).

## 18 · Live check budget

Recorded 14 December 2026.

**Decision.**

- **Cap.** Live checks against paid providers share one cap of US$10 a calendar month (UTC), across all providers.
- **How they run.**
  - A maintainer starts each check by hand, with synthetic data only.
  - Each check records what it spent.
  - The cumulative total for the month is tracked.
  - A check stops before it could take the total past the cap.
- **Local runs only.** A maintainer starts each check from their own terminal, with keys from their own environment (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`). No dispatched workflow may spend, and no API key is stored in GitHub.
- **Spending record.** A local file outside the repository, in the user's data folder. An environment variable overrides its path. Totals are per machine, and results are summarised in the docs when a stage completes. The live check and its tests never keep the record in `~/.axio` or `~/.config/axio`, which an earlier, separate Axio install uses ([decision 8](#8--data-location-and-earlier-data)), and never read, write or delete anything there.
- **CI.** Routine CI never calls a paid provider.

**Changes.** This sets the amount that [decision 2](#2--first-provider-and-live-testing) left to the owner, and replaces the manually dispatched workflow it allowed with local runs. Live runs, including the Stage 07 live run, can start once a check can estimate and record its cost. The owner settled where the record lives and that only local runs may spend on 14 December 2026. [`just live`](../CONTRIBUTING.md#live-checks) is that check: it keeps the record in `live-spending.json` in Axio's data folder, or at `AXIO_LIVE_RECORD`, and [bounds each run](architecture/operations.md#live-checks) before it starts.

**Amended 16 December 2026.** The owner chose OpenCode Go, with `deepseek-v4.1-flash`, for the Stage 07 live run. Live checks against a flat-rate subscription have no per-token price, so they are bounded in tokens and by the subscription's own usage limits, and are never charged to the cap. Before such a check starts, it reads the subscription's usage, sending the key only to that service, and refuses to start when a window is rate-limited or the rolling window is at or above a threshold, 80% by default. It records the usage before and after each run. [`just live --task first-usable`](../CONTRIBUTING.md#live-checks) is that check.

## 19 · Local model servers

Recorded 14 December 2026.

**Decision.**

- **Plain HTTP only for local servers.** Plain HTTP is allowed only for a local model server that the user configured explicitly, and only when the connection is verified to be on a loopback address. The address actually connected must be loopback; a name that only claims to be local does not count.
- **HTTPS everywhere else.** Every other endpoint requires HTTPS.
- **No cloud keys.** A cloud provider's credential is never sent to a local server, whatever its configuration.

**Changes.** [SEC-022](capabilities/security.md#sec-022--credential-transport-safety) and the local server capabilities ([PRV-018](capabilities/providers.md#prv-018--chat-completions-compatible-endpoints), [PRV-032](capabilities/providers.md#prv-032--local-llamacpp-servers)) are held to this rule. Stage 08 local servers can start.

## 20 · Implementation and acceptance

Recorded 14 December 2026.

**Decision.** A stage records two completions.

- **Implementation completion.** The planned pull requests are merged, with their fixtures passing.
- **Acceptance.** Real use meets the stage's objective.

Stage 07 keeps its requirement of two weeks of maintainer use with an issue filed for each defect. Implementation completion never stands in for it. [Decision 28](#28--stage-07-acceptance-and-the-unsigned-alpha) replaced the two weeks on 16 December 2026.

**Changes.** The [roadmap](roadmap.md) reports both for each stage.

## 21 · Project settings trust

Recorded 14 December 2026.

**Decision.**

- **Both project files.** A folder's trust decision covers what both `.axio/project-settings.json` and `.axio/local-settings.json` would apply, whether or not version control tracks them. A file inside a repository cannot be assumed to be the user's own.
- **Asked again only for real changes.** Axio asks again only when what those files would apply changes. Layout, key order and keys a project may not set do not count.
- **Headless runs fail closed.** `axio ask` never asks. It leaves a project's settings off until the user decides in an interactive session.
- **Windows parity outstanding.** Windows access control checks on the trust record, data folders and settings files are an outstanding parity item. Unix permission checks already cover them.

**Changes.** [SEC-016](capabilities/security.md#sec-016--workspace-trust-for-repository-supplied-configuration) and [CFG-010](capabilities/configuration.md#cfg-010--settings-file-permission-hardening) record this behaviour, and Stage 09 in the [roadmap](roadmap.md) lists the Windows item.

## 22 · Documentation-only pull requests

Recorded 14 December 2026.

**Decision.** A pull request that changes only documentation runs a
shorter, conservative check.

- **Classified in Git.** The workflow compares the pull request's merge commit with its base. Labels and other input play no part. Only regular Markdown files outside code and fixture folders count as documentation. The public guide tests run even on the shorter path. Any doubt, error or empty diff runs full CI.
- **Same required checks.** The three `check (…)` jobs keep their names and run on Linux. Each still checks privacy, runs the CI scripts' tests and lists in its job summary every step it skipped and why.
- **Nothing else changes.** Other pull requests, pushes to `main` and manual runs keep full CI. Every correctness gate and the owner-only approval labels stay. Dependency caching stays off, and CI uses only standard GitHub-hosted runners.

**Changes.** [Verification](../CONTRIBUTING.md#verification) describes the path, and [OPS-001](capabilities/operations.md#ops-001--cross-platform-ci) records it.

## 23 · Resume timing schedule

Recorded 14 December 2026.

**Decision.** The 1,000-turn resume timing moves out of CI's `check` job into its own workflow. It runs nightly against `main`, after a merge to `main` that can change resume time, and when started by hand.

- **Relevant changes, conservatively.** A push times the resume when it changes `axio-runtime` or a crate it links, any Cargo manifest, the lockfile, the toolchain, Cargo configuration or the timing itself. Any doubt or error times it too. A push that changes none of these says why in its summary.
- **Separate from required checks.** The timing's jobs are not named `check`, so a scheduled or manual timing cannot stand in for CI's required checks or hide a failure in them. Pull requests never time a resume.
- **Same target.** The timing still fails past 50 ms. Caching stays off, and it uses only standard GitHub-hosted runners.

**Changes.** [Verification](../CONTRIBUTING.md#verification) and [How these are measured](performance.md#how-these-are-measured) describe the schedule, and [SES-012](capabilities/sessions.md#ses-012--continue-the-latest-session) records it.

## 24 · Equivalent runs on main

Recorded 14 December 2026.

**Decision.** A run on `main` skips the build and tests only when Git and the Actions API show that the same tree, or the same tree with only documentation added, already passed full CI on all three platforms on the same runner images. Otherwise it runs full CI.

- **Full platform evidence.** Only a run of this repository's `ci.yml` counts, and only when its three `check (…)` jobs ran in full, each on its own platform's standard GitHub-hosted runner, and passed every step. It holds for the one tree those jobs checked out, on the runner images and pinned Rust release they recorded. Documentation-only checks, approval-label rejudgements, runs that reused evidence, failed runs and runners that were never acquired never count.
- **Checked independently.** Job and step results come from the Actions API, each runner image version from the header its runner writes to the job log, and each tree from the commit GitHub reports. The `gate-<os>` record supplies the tree, image and toolchain, and each fact is checked against those sources.
- **Re-run jobs.** Re-running failed jobs starts a new attempt that lists each job that passed before again, under a new job id but with the runner, start and end of the run it carries over. A `gate-<os>` record saved in an earlier attempt counts only when that attempt lists one job of the same name that passed, on the same runner with the same start and end as the job the latest attempt lists. A record from an attempt after the job's, a job run again on another runner, or any other difference runs full CI. Pull request #54's run re-ran only macOS after two runner shortages, so its Linux and Windows records come from attempt 1 and count.
- **Same tree.** A push reuses the last full run of the pull request that merged as its commit, or a full run of an earlier commit on `main` whose tree is byte-identical. A push that changes anything under `.github/` never reuses, since the evidence came from the workflow it changes.
- **Documentation on top of a verified commit.** A push whose changes since the nearest earlier commit on `main` with full platform evidence are all documentation, by [decision 22](#22--documentation-only-pull-requests)'s rules, reuses that commit's evidence. A documentation-only merge such as #55's no longer builds in full when the commit beneath it has full evidence. #55's own merge would still have, because the run of the commit beneath it was cancelled and that commit changed `.github/`. The run says it adds documentation to a fully verified commit and never counts as evidence for its own tree, so a later push compares with that commit, never with a commit that reused evidence. The search looks back at most 10 commits. One constant in `evidence.py` switches this rule off, so documentation-only merges build in full again.
- **Same image.** Each `check (…)` job still starts on its own platform and compares its runner image with the recorded one. On a match it builds and tests nothing, and Linux still checks privacy and the CI scripts. Otherwise it runs in full. Only a job on that platform can see the image it would build with, so the macOS job still waits for a runner, but holds it for well under a minute.
- **Full CI on doubt.** An API error, a missing or expired artifact, any mismatch, several pull requests for one commit or a change under `.github/` runs full CI, and manual runs always do. Every run's summary says which case applied and why.
- **Nightly verification.** A nightly run verifies `main`'s head in full unless the head already has a full run of its own, so every head that reused evidence gets one within a day. Commits that a later push replaced before the night keep only the evidence they reused, as superseded runs on `main` are already cancelled.
- **What a reusing run omits.** It uploads no `gate-<os>` artifact and writes no size or allocation summary. The run it reuses has both, for the same tree or for the tree beneath the documentation, and the nightly run measures `main`'s head.
- **Nothing else changes.** Pull requests, the required checks, every correctness gate, the owner-only approval labels, cancellation of superseded runs, read-only permissions, pinned actions and disabled caching stay as they are. CI uses only standard GitHub-hosted runners.

**Changes.** [Verification](../CONTRIBUTING.md#verification) and [How these are measured](performance.md#how-these-are-measured) describe the rules, and [OPS-001](capabilities/operations.md#ops-001--cross-platform-ci) records them.

## 25 · Content search backend

Recorded 15 December 2026.

**Decision.** Content search ([TOOL-012](capabilities/tools.md#tool-012--search-file-contents)) runs on Axio's own file walker, the one `find_files` uses, with `regex-lite` 0.1 as its regular expression engine. `regex-lite` is the only runtime crate it adds.

- **Why.** The size budget is part of what Axio is. Most searches look for a literal identifier, which the standard library finds without a regular expression engine. The walker, with its ignore rules, limits and cancellation, already exists.
- **Literal text first.** Literal text, and a regular expression made only of literal characters, is found with the standard library's substring search and never compiled. Another regular expression gives `regex-lite` only the lines that hold text every match must contain, when the pattern shows such text plainly.
- **Rejected: the `ignore`, `grep-searcher` and `grep-regex` crates.** They would add about 1.13 MB and about 15 crates.
- **Rejected: bundling `rg` or starting it.** TOOL-011 and TOOL-012 require a search that starts no child process, and [TOOL-013](capabilities/tools.md#tool-013--automatic-search-binary-provisioning) rules out fetching executables.
- **Way out.** Switch to the `ignore` and `grep` crates if a search over 100,000 files misses its budget, or if closing gaps between the walker's ignore rules and Git's proves costly.

**Changes.** [Decision 1](#1--foundation-dependencies-and-size-budget) points here for `regex-lite`. The regular expression syntax has no Unicode classes or case folding beyond ASCII, which the tool's description tells the model. The pull request that adds the tool records `regex-lite`'s size in the ledger.

## 26 · Re-runs after runner shortages

Recorded 15 December 2026.

**Decision.** When the first attempt of a CI or Resume timing run fails only because GitHub-hosted runners never acquired some of its jobs, a separate workflow re-runs those jobs once. Nothing else is re-run automatically.

- **Why.** GitHub's hosted macOS arm64 runners are short of capacity. On 14 December 2026 about half of the macOS jobs at US peak hours ended with the annotation "The job was not acquired by Runner of type hosted even after multiple attempts". Each cost a re-run by hand, and on `main`, where nobody watches, left commits without macOS results. GitHub expects capacity to recover over January and February 2027.
- **What counts as never acquired.** A job with no runner id or name, no steps and that failure annotation from GitHub. The job fields alone are not enough: a queued job that a newer run cancels also has no runner or steps, with "Canceling since a higher priority waiting request" as its annotation instead. A step can write any annotation, but a job that ran has a runner and steps.
- **Limits.** Only a run that concluded `failure` on attempt 1 is considered, so a re-run, attempt 2 or later, is never re-run again and no loop can form. Every job of that attempt that did not pass must be one that was never acquired. If any job started and failed or was cancelled, nothing is re-run. The re-run uses GitHub's re-run of failed jobs, which also re-runs the jobs that depend on them. Runs started by hand are left to whoever started them.
- **Current heads only.** CI cancels an older run in its concurrency group when a newer one starts, so re-running an older head could cancel the newer head's run. A pull request's run is re-run only while the pull request is open and its head is still the run's head. A push or nightly run is re-run only while `main`'s head is still the run's; once `main` moves, the newer head's own run is the result that counts. Resume timing has no concurrency group, and each timing is the only timing of its commit, so its runs are re-run whatever `main`'s head.
- **Permission.** The workflow's one job has `actions: write` to request the re-run and `checks: read` to read the annotation, which only the Checks API serves. It runs `.github/ci/rerun.py` from the default branch, checked out alone, with no ref from the triggering run and without saving the token. It never checks out or runs code from the run or pull request it inspects. CI and Resume timing stay read-only.
- **Hosted verification.** On the first qualifying pull request, check that the job can read the public pull request with its existing permissions and that attempt 2 starts. If the lookup fails, inspect the warning before considering a permission change. The head check and retry are separate requests. A push between them can still cause the retry to cancel the newer run.
- **Visible.** Each run's summary says what it re-ran or why it re-ran nothing. Any doubt or API error re-runs nothing and says why. The job itself never fails, since its run reports on the default branch's head commit.
- **Roll back.** Remove the workflow if it ever re-runs a job that did start, acts on attempt 2 or later, needs a broader permission or a checkout of untrusted code, or if a re-run loop appears.

**Changes.** [Verification](../CONTRIBUTING.md#verification) describes the re-run, and [OPS-001](capabilities/operations.md#ops-001--cross-platform-ci) and [OPS-002](capabilities/operations.md#ops-002--guards-on-ci-configuration) record it.

## 27 · Pull request and release checks

**Decision, 16 December 2026.** This supersedes the scheduling and
merge rules in decisions 4, 22, 23, 24 and 26. Hosted macOS runner
shortages have delayed otherwise ready changes. Require Linux and
Windows for pull requests and keep macOS visible and advisory until
runner availability improves. Aim for required checks under five
minutes. Documentation alone needs one Linux verification.

Run full CI nightly and on demand. Drop push builds, saved evidence,
automatic retries and label approvals. Report size and allocations
nightly and on demand. Revisit blocking thresholds before v1. Keep
the existing size budget and dependency approvals. Require all three
platforms in release rehearsal on the exact candidate commit.

## 28 · Stage 07 acceptance and the unsigned alpha

**Decision, 16 December 2026.**

- **Acceptance now, not after two weeks.** Stage 07 is accepted on
  evidence gathered now instead of two weeks of maintainer use:
  repeated runs of the [first-usable live check](../CONTRIBUTING.md#live-checks)
  with their pass rate recorded, a live check that gives Axio real bugs
  from its own history and judges each with the regression test its
  fix added, and the release rehearsal on the exact candidate commit.
  Acceptance is still recorded apart from implementation
  ([decision 20](#20--implementation-and-acceptance)), and defects found
  later are filed as issues.
- **Axio's own source in live checks.** A live check may use Axio's own
  public source and history as its input, as well as synthetic data.
  Every other rule of [decision 18](#18--live-check-budget) stands.
- **Unsigned alpha.** `v0.1.0-alpha.1` is published as an opt-in GitHub
  prerelease of unsigned archives with SHA-256 checksums. Signing and
  notarisation move to a later release. Checksums show that a download
  matches what was published, not who built it, and the release notes
  say so. Tagging and publication still need the owner's explicit
  approval at the time, and the alpha never replaces an earlier `axio`
  or `ax` ([decisions 8 and 15](#8--data-location-and-earlier-data)).

**Changes.** This amends decisions 18 and 20 as above. The
[alpha checklist](alpha.md) and the [roadmap](roadmap.md) follow it.
[Decision 30](#30--the-second-alpha) sets what the next alpha signs.

## 29 · Markdown in Axio Desktop

Recorded 17 December 2026.

**Decision.** Axio Desktop reads Markdown in a reply with
`pulldown-cmark`, so the conversation can show headings, emphasis,
lists, quotes, links, tables and fenced code.

- **Pinned and small.** The `desktop` workspace pins `pulldown-cmark`
  to exactly 0.13.4 with default features off, which leaves out its
  command-line tool and its HTML renderer. It adds two crates to the
  lockfile, `pulldown-cmark` and `unicase`. Its other dependencies,
  `bitflags` and `memchr`, were already there.
- **Parser only.** The app uses the parser's events and draws the text
  itself. HTML in a reply is never interpreted and is shown as the text
  it is. A link leads only to a file inside the project or, after the
  user confirms the address, to a web page.
- **Scope.** The approval covers Axio Desktop. The CLI and its crates
  do not use `pulldown-cmark`.

**Changes.** [AUT-037](capabilities/desktop/README.md#aut-037--native-desktop-application)
lists the tests that cover rendering and links.

## 30 · The second alpha

Recorded 24 December 2026.

**Decision.** `v0.1.0-alpha.2` adds Axio Desktop for Mac to the
command-line archives of [decision 28](#28--stage-07-acceptance-and-the-unsigned-alpha).

- **Signed Mac files.** The Mac command and app are signed with a
  Developer ID and approved by Apple before they are published. The
  owner signs by hand on their own Mac, from the files the release run
  built and tested. GitHub holds no signing key, and no hosted job signs.
- **Checksums elsewhere.** The Linux and Windows archives stay unsigned,
  with SHA-256 checksums. Axio Desktop for Linux and Windows is still
  built from source.
- **No update key yet.** The separate verification key of
  [DST-017](capabilities/distribution.md#dst-017--verified-updates)
  waits for the first installer or updater.
- **Beside earlier releases.** The app is named Axio Alpha and has its
  own bundle identity, so it never replaces an earlier Axio app
  ([decisions 8 and 15](#8--data-location-and-earlier-data)). It needs
  Apple silicon and macOS 15 or later. It has no voice controls, so it
  never asks for the microphone.
- **Licences.** Every download carries the licences of the open-source
  software inside it, written from the locked dependencies. A licence
  outside the approved list in `scripts/notices.py` stops the release
  until the owner approves it. The list has permissive licences and the
  Mozilla Public License 2.0, which asks only for a notice and a link to
  the source of the unchanged library.
- **Approval.** Running the release, signing, sending files to Apple and
  publishing each still need the owner's explicit approval at the time.

**Changes.** The [alpha guide](alpha.md) describes the steps.
[DST-018](capabilities/distribution.md#dst-018--signed-and-notarised-macos-builds)
now covers signing by hand as well as in a release job.

## 31 · Speech recognition in Axio Desktop

Recorded 29 December 2026.

**Decision.** Axio Desktop recognises dictated speech on the device with
`transcribe-cpp` and records with `cpal`. It needs no account, service or
separately installed library.

- **Pinned.** The `desktop` workspace pins `transcribe-cpp` to exactly
  0.6.0 and `cpal` to exactly 0.18.2, with the packages they bring along.
  The engine is built from the source in its package and linked into the
  app, for the processor only. It downloads nothing during a build.
- **CMake to build.** Machines that build Axio Desktop need CMake, and on
  Linux the ALSA development package. The app itself needs neither.
- **One model.** `parakeet-tdt-0.6b-v2-Q4_K_M.gguf` at a fixed revision,
  475,491,840 bytes, with its SHA-256 checksum in the source. Axio
  downloads it only after the user asks for it and checks it before use.
  Axio credits NVIDIA in the app and in packages, as CC BY 4.0 asks.
- **Scope.** The approval covers Axio Desktop. The CLI links neither
  package. Another engine, version line or model is a new decision.

- **Microphone in the signed app.** `apps/desktop/Release.entitlements` lets the
  app record, which the hardened runtime otherwise refuses. The `axio`
  inside gets no permission. macOS still asks the user first.

**Changes.** Axio Desktop needs macOS 14.2 or later when built from source,
because `cpal` uses sound functions that came with it. The download keeps
the macOS 15 of [decision 30](#30--the-second-alpha).
[AUT-034](capabilities/desktop/voice.md#aut-034--hands-free-voice-mode) lists
the tests.

## 32 · Pictures in Axio Desktop

Recorded 29 December 2026.

**Decision.** Axio Desktop reads the pictures that a user adds to a
message with `image` 0.25, and writes the file that goes to the provider
itself.

- **Already there.** GPUI brings the same version of `image` along, so
  the lockfile gains no package. `apps/desktop/Cargo.toml` names it with
  default features off and six formats: PNG, JPEG, WebP, GIF, BMP and
  TIFF. The last two are what some apps copy. GPUI turns on more readers,
  and Desktop refuses their formats before it opens a file.
- **Untrusted input.** A file is read within limits for its bytes, pixels
  and memory, away from the window. A reader that fails or panics refuses
  the picture and nothing else.
- **Kept with the chat.** Sent pictures stay in the data folder until the
  chat is [deleted](architecture/sessions.md#deletion), like file contents kept for
  undo.
- **Scope.** The approval covers Axio Desktop. The CLI and its crates
  check a picture without decoding it and gain no package.
- **ChatGPT plan.** Approved 29 December 2026. A plan's model gets
  pictures when OpenAI documents them for the API model with the same ID.
  OpenAI's pages on plan use list picture input as supported and name no
  separate charge for it. Models of OpenCode Go and of a user's own
  endpoint stay without pictures.

**Changes.** [TOOL-003](capabilities/tools.md#tool-003--image-normalisation-for-models),
[RUN-019](capabilities/runtime.md#run-019--image-budget-per-request) and
[RUN-021](capabilities/runtime.md#run-021--images-and-text-only-models)
list what is built.

## 33 · Web search in Axio Desktop

Recorded 29 December 2026.

**Decision.** A chat in Axio Desktop can let the model use its provider's
own web search. The owner approved this on 29 December 2026. It changes
the earlier choice to send no tool that a provider runs.

- **Off by default.** The user switches it on for one chat, after Axio
  says where the words go, what a search costs and what a page could try.
  No setting or project file can switch it on, and a new chat starts
  without it.
- **Never without the user.** A chat that works without asking does not
  search. Changing a chat to that switches its search off and says so. The
  engine refuses a turn that asks for both. While search is on, Axio asks
  before every command, also one the user allowed in that chat.
- **At most 5.** One message from the user leads to at most 5 searches. The
  provider bills them, at $0.01 each on 29 December 2026, and Axio adds
  them to its estimate.
- **OpenAI and Anthropic only.** With an API key of the provider itself, or
  with a ChatGPT plan as below. OpenCode Go and a user's own endpoints get
  no search. `axio` in a terminal has none yet: a headless run acts on
  rules and not on answers, which is close to working without asking.
- **Shown.** The chat shows all the words of every search and links the
  pages it found.
- **ChatGPT plan.** Approved 30 December 2026, with the same limits. A plan's
  model may search when OpenAI's documentation lists web search for the API
  model with the same ID, and only OpenAI's index, not live pages. Axio
  says that searches use up the plan. The plan's requests take no limit on
  searches, so Axio counts them and can stop a sixth one within a reply only
  after it has started. The dialog says so.

**Risk that stays.** The model writes the words, so they can hold something
from the chat or the project, and a page could try to make it search for
such a thing. Axio tells the model to keep keys, private names and code out
of them, but only the shown words let the user check. A page's text also
reaches the model without passing through Axio, so Axio cannot filter it.
What the model does next still follows the chat's rules.

**Changes.** [TOOL-024](capabilities/tools.md#tool-024--search-the-web)
lists what is built. A search tool of Axio's own, with blocked domains
under the network policy, stays planned there.

## 34 · Worktrees under one heading

Recorded 30 December 2026.

**Decision.** Axio Desktop lists a project and its open Git worktrees under
one heading.

- **A project of its own.** A linked worktree stays an open project with its
  own files, terminals, drafts and rights. What the user agreed to in one
  folder does not go along to another.
- **Display only.** The grouping is read from Git's records each time and
  never saved. No folder is opened because of it, and Git isn't started
  for it.
- **Closed together.** Closing the project closes its worktrees after one
  question, or none of them. Folders and branches stay on disk.

**Risk that stays.** Git's records are files that a program can change. Axio
follows only those that point both ways and shows anything unusual as a
project of its own.

**Changes.** Item 72 in [automation](capabilities/automation.md) lists what
is built.

## 35 · Checks that match the change

Recorded 30 December 2026.

**Decision.** A pull request runs what its change can break, side by
side. Everything else runs after the merge, while nobody waits. A release
needs everything green on exactly its commit. This replaces what
[decision 27](#27--pull-request-and-release-checks) says about when checks
run and about macOS and Windows. The checks on Linux and Windows stay
required, a skipped one counts as passed, and `gate` has been required with them since 30 December 2026.

- **Why.** Pull requests waited up to 25 minutes, mostly for work that
  their change could not affect or that ran one after the other. Meanwhile
  Desktop's tests ran on pull requests only, so neither `main` nor a
  release had them.
- **One Desktop workflow.** Pull requests, `main`, the daily run, the
  rehearsal and the release call the same file. It fails unless every
  requested job ran and passed, because its caller sees one combined
  result and would miss a job that was skipped inside.
- **After a merge and daily.** The engine and Desktop run on all three
  systems, on GitHub's own machines. The Mac waits in queues of its own. A
  run that has started is never cancelled, and a newer commit replaces one
  that still waits.
- **No commit tested twice by the daily run.** Changed 30 December 2026. It
  leaves out a commit for which one run on `main` has every job green, the
  Mac's too. A job that was cancelled, skipped or is missing counts as not
  tested, and without a clear answer from GitHub everything runs. On a day
  without a merge a new machine image is therefore first met by the next
  change or a run by hand.
- **The engine or Desktop.** An engine change runs the engine's checks and
  a Desktop change runs Desktop's. A file that both read runs both. A test
  compares the list of those files with the paths in the code. The two
  required checks still report when they have nothing to build.
- **One variant.** Ordinary pull requests test the Desktop variant that
  ships. The second one, with local voice, and the voice trial run for
  voice code, for what builds it, for any path on no list and after the
  merge. On Linux and Windows its tests have a job of their own beside the
  others. A test finds voice code that is missing from the list.
- **No test twice on Linux and Windows.** Changed 30 December 2026. The job
  with local voice ran all of the app's tests, and most had just run beside
  it. It now runs those that local voice adds or changes, 121 of 1,117 on
  Linux and 115 of 970 on Windows. That includes tests that only look at
  something local voice changes, such as the keymap. A test reads the code
  and fails if one of them would be left out. It follows a call one step, not
  through other functions of the app.
- **One round on the Mac.** Changed 30 December 2026. The Mac ran all
  Desktop tests twice, the second time with the interface of Linux and
  Windows, which test it themselves. That took 2.8 of 10.9 minutes. The
  second round runs after a merge, daily, with the label `full`, and in the
  release and its rehearsal. It stays complete, since no other run has all
  tests with local voice. By hand `./apps/desktop/check.sh` still runs both
  rounds. The window trials, the voice trial and the launch check run
  whenever a Mac does.
- **One gate.** The job `gate` reports on every pull request. GitHub counts
  a skipped job as passed, so the gate compares each job with what
  classification asked for. It is red if a job on Linux or Windows failed,
  was cancelled, is missing or was wrongly skipped, and without a clear
  classification. A Mac can be hard to get, so the gate names its checks
  and does not wait for them. Whoever merges a change that needs a Mac
  makes sure first that its engine and app tests passed on a Mac at the same
  commit. A release needs all of them.
- **The Mac before a merge.** Only where a Mac may do something in its own
  way: sign-in and keys, processes, the release, manifests and lockfiles,
  files with code for the Mac, and any path on no list. Tests do not count.
  Approvals, deleting and ordinary workflows wait for the run after the
  merge. That asks for a Mac in 43 of 60 merges instead of 52, and in 14 of
  the newest 26 instead of 20. Since 20 December it would have let no fault
  of the app through, only one trial that failed by its own timing. The
  label `full` adds the Mac's checks at once and everything from the next push
  on. No label removes a check.
- **One hosted Mac for a pull request.** Changed 31 December 2026. Three jobs
  of each pull request and of `main` waited for the same few Macs, and the
  window trials, which a person can't run beside their work, came last. So a
  pull request runs only these there. Somebody runs its tests on their own Mac
  at the same commit and says so in the pull request, and `main` runs them
  again after the merge. The label `full` and any doubt about the change
  still run everything.
- **Chosen tests by hand.** Finding an unsteady test took a full round for
  each attempt. A person can start a few tests by name on Windows or Linux
  and repeat them. No other workflow starts or reads that run, and its job
  shares no name with a check, so it can never stand in for one.
- **No workflow for the rehearsal alone.** Changed 30 December 2026. It had
  the same steps as the release workflow, which without a tag is a rehearsal
  and also checks the complete set. Its only step of its own, the measurement
  of terminal latency, moved to the performance reports.
- **Dependencies built once.** On Linux and Windows the run after a merge
  saves the outside packages that it built for Desktop, and pull requests
  start from them. Axio's own packages are taken out before saving and
  again before use. The tests and the window trials have entries of their
  own. The name of an entry holds the system, its compilers and libraries,
  the Rust version and the build settings, then the lockfiles, then the
  manifests. Everything up to the lockfiles must match, because Cargo does
  not notice another compiler. A pull request that changed only lockfiles
  or manifests starts from the newest entry that matches so far, since
  Cargo builds a package again when its version, features or profile
  changed. The number of the machine image is not in the name, so a new
  image with the same compilers and libraries keeps the entry. A fault in the
  cache makes a job slower, never red. A pull request saves nothing. The
  run after a merge, the daily run, the rehearsal and the release build
  everything new.
- **Windows before a merge.** Approved 30 December 2026. Every change that
  is not documentation: an engine change runs the engine's checks there, a
  Desktop change Desktop's, and a file that both read runs both. For a few
  hours a narrower rule, like the one for the Mac, let ordinary changes
  wait for the run after the merge. Desktop's checks on Windows are jobs of
  their own, so that its verdict sees one that was asked for and did not
  run.
- **Risk that stays.** A fault that only a Mac shows can reach `main` with
  an ordinary change, such as another timing, path or text size in shared
  code. The run after the merge finds it, and repairing `main`
  comes before other work. Whoever merges reads that run. A red Mac or
  Windows there stops merges of Desktop changes until it is repaired. A
  release cannot be drafted with it.
  The same holds for a fault that only the second variant shows, and for an
  engine change that breaks Desktop's window trials, which run the engine
  as a program.

**Changes.** [Verification](../CONTRIBUTING.md#verification) lists what
runs when, and [OPS-001](capabilities/operations.md#ops-001--cross-platform-ci)
records it.

## 36 · The third alpha

Recorded 30 December 2026.

**Decision.** `v0.1.0-alpha.3` has the same downloads as
[decision 30](#30--the-second-alpha): the command for macOS, Linux and
Windows, and Axio Desktop for Mac. Signing, checksums, licences and the
place beside earlier releases stay as that decision says.

- **A fault as the reason to update.** In the app of `0.1.0-alpha.2` an
  action that was allowed just before **Stop** could still run. The release
  page says so in plain words, right after the breaking changes.
- **A microphone for dictation.** The app now asks for the microphone, but
  only once somebody chooses to dictate
  ([decision 31](#31--speech-recognition-in-axio-desktop)). The `axio` inside
  it gets no permission. Spoken replies and voice conversations stay in
  builds from source.
- **Older Linux systems.** The command needs glibc 2.35 or later, so it runs
  on Ubuntu 22.04 and Debian 12.
- **No rehearsal of its own.** The release run starts on the last merge's
  commit. Its jobs make the rehearsal's checks, so every one of them, also
  Desktop's, is green on exactly that commit before anything is signed. A
  rehearsal before that is a choice.
- **Approval.** Running the release, signing, sending files to Apple and
  publishing each need the owner's explicit approval, as before.

**Changes.** The [alpha guide](alpha.md) describes the steps, and the
[changelog](../CHANGELOG.md) lists what is new.

## 37 · The fourth alpha

Recorded 31 December 2026.

**Decision.** `v0.1.0-alpha.4` has the same downloads as
[decision 36](#36--the-third-alpha): the command for macOS, Linux and
Windows, and Axio Desktop for Mac. Signing, checksums, licences, the oldest
Linux systems and the place beside earlier releases stay as they were.

- **Faults as the reason to update.** In the app of `0.1.0-alpha.3` a key or
  a click could do something nobody meant, such as run a line in the
  terminal, pick from a list that had just opened or answer a question. The
  release page says so first, in plain words.
- **Return sends.** In the message box Return now sends, and ⇧Return makes a
  new line. The release page says so near the top and names the setting that
  brings the old way back.
- **Other coding agents stay switched off.** This version has inner parts
  for turns of Codex and Claude Code, but nobody can choose one for a chat
  yet. The release page says that and promises nothing.
- **No rehearsal of its own.** As with the third alpha, the release run's
  jobs make the rehearsal's checks on exactly the commit that is released.
  All of them must be green before anything is signed.
- **Approval.** Running the release, signing, sending files to Apple and
  publishing each need the owner's explicit approval, as before.

**Changes.** The [alpha guide](alpha.md) describes the steps, and the
[changelog](../CHANGELOG.md) lists what is new.
