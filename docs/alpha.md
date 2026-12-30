# Alpha releases

[`v0.1.0-alpha.1`](https://github.com/umbral-au/axio/releases/tag/v0.1.0-alpha.1)
was published on 16 December 2026 from `581fc33`, after the rehearsal
and the release run passed on all three platforms. It is an opt-in
GitHub prerelease of unsigned archives with SHA-256 checksums
([decision 28](decisions.md#28--stage-07-acceptance-and-the-unsigned-alpha)).

[`v0.1.0-alpha.2`](https://github.com/umbral-au/axio/releases/tag/v0.1.0-alpha.2)
was published on 30 December 2026 from `8705871`. It adds Axio Desktop
for Mac, and its Mac files are signed and approved by Apple
([decision 30](decisions.md#30--the-second-alpha)). The version in Cargo
implies no release. Only the owner publishes one.

Two manual workflows build the same files with the same checks.
[Alpha rehearsal](../.github/workflows/rehearse.yml) can only read
repository contents. Each hosted runner builds and tests its unsigned
files locally, then discards them. Only the check results and build
logs are visible on GitHub, and the workflow cannot tag or publish.
[Alpha release](../.github/workflows/release.yml) repeats those builds
and checks and keeps the files as workflow artifacts for seven days.
Anyone signed in to GitHub can download those from the run until they
expire. With a tag, its final job, the only one that can write to the
repository, creates a draft prerelease without the Mac files. Without a
tag that job is skipped, so the run is a rehearsal that can only read.
It never signs, tags or publishes. The owner [signs the Mac
files](#sign-the-mac-files) on their own Mac, adds them to the draft and
publishes it by hand. GitHub holds no signing key.

## What remains for alpha.2

| Area | Evidence still needed for publication |
| --- | --- |
| Candidate | All three rehearsal jobs pass together on the chosen commit. Review the release notes, migration steps and public guides at that revision. The changelog's heading for this version still says unreleased: replace that with the date. |
| Mac files | The release run's own files, signed on the owner's Mac, approved by Apple, accepted by `scripts/sign.py ready` and opened by hand. |
| Installation | On a Mac, install the signed app and command from a browser download beside an earlier Axio, upgrade the command from alpha.1, go back and remove both. |
| Publication | The owner's approval to run the rehearsal and the release, to sign and send the Mac files to Apple, and to publish. |

See [Before publication](#before-publication) for the checks and approvals.
The [longer roadmap](roadmap.md#current-position) also includes work for
later releases.

## Rehearse on main

Either workflow can rehearse. **Alpha release** without a tag runs the
same jobs as a release up to the check of the complete set, and creates
no draft. It says what a release would still refuse, such as a changelog
heading that says unreleased, but goes on. Its files can never be signed
for a release, since `scripts/sign.py` refuses a run that created no draft.
**Alpha rehearsal** stays until such a run has replaced it once. Only that
one can measure terminal latency.

1. Check that the intended features are merged. Run **Alpha rehearsal**
   manually on main, or **Alpha release** with the tag left empty. Verify
   the workflow SHA and require all three jobs to pass, and Desktop's tests
   and window trials beside them. Each platform runs full workspace checks
   before packaging. Linux also checks formatting, privacy and CI scripts.
   In **Alpha rehearsal** you can enable `terminal_latency` for [first
   frame, idle echo and streaming
   echo](performance.md#terminal-latency-of-a-prebuilt-binary) on Linux and
   macOS. The results go to the job log. Missing a timing
   target is advisory. Failure to complete the measurement fails the job.
2. The pinned Rust toolchain builds the locked ship profile for each
   native target. Each job extracts the archive into a temporary folder
   and checks the version, full revision, help and a scripted offline
   task with isolated settings. It then moves that executable to
   `axio-alpha` (with `.exe` on Windows) beside synthetic `axio` and
   `ax` files in the temporary home. Help must show `axio-alpha`.
   Help, setup and recovery commands follow the launcher name for
   `axio-alpha`, `axio-beta` and `axio-dev`. Other names use `axio`.
   The product name in `--version` and the settings paths stay the same.
   The renamed binary runs `config get model --json` with two different
   `AXIO_DIR` folders. Each must return the model in that folder's
   `user-settings.json` with the user layer as its source. A separate
   process runs `ask --continue` with the original project and data folder.
   The check removes the renamed binary, verifies the original archive
   again and extracts a fresh copy.
   That copy must report the same revision and continue the same session.
   It must still report the original model setting. Both settings files
   must remain byte-identical, and the second folder must contain only
   its settings file. This checks settings
   selection without saving keys or testing the native credential store.
   All three prompts must appear in order in one log under `AXIO_DIR`.
   Each continuation must preserve all previous log bytes. It
   checks that the synthetic command files and legacy fixtures in
   `~/.axio`, `AXIO_HOME` and the project's `.axio` stay byte-identical.
   This checks for changes on disk only. It cannot detect reads.
   All requests use a local script.
   No provider is contacted.
3. The Mac job then builds Axio Desktop around that same executable,
   packs **Axio Alpha.app** and unpacks it again. The `axio` inside must
   match the archive's executable byte for byte and report the same
   version and revision. The job opens the unpacked app with disposable
   settings and fails unless the app reports that it
   [drew its first window](../desktop/README.md#local-development-packages)
   and keeps running for a second after that.
4. Each build job recomputes its archive digest and size after the
   smoke test and checks them against the packaging record. Both
   extracted executables must match the build output by SHA-256.
   The final JSON line of the command's packaging step records `status`
   (`unsigned-rehearsal`), `version`, `archive` and `executable`.
   Both objects include `bytes` and `sha256`. The archive also records
   its name, binary name, target, full commit and the run's number.
   These measurements describe only that run and cannot authenticate
   downloads. Confirm that every job of the run is green. If one failed
   for a reason outside the code, such as a Mac that never came, choose
   **Re-run failed jobs**: a repeat uses the same commit and keeps what
   passed. After a fix on main, start a new run.
   The runners of **Alpha rehearsal** discard the files. The release workflow,
   with or without a tag, keeps them and runs the index command, which
   requires a complete set of files ([release a draft](#release-a-draft)).

`scripts/rehearse.py` packages only the version its `CANDIDATE` names, so
a version change in Cargo alone cannot start a new release.

| Runner | Target | Contents |
| --- | --- | --- |
| macOS ARM64 | `aarch64-apple-darwin` | `axio` in tar.gz |
| macOS ARM64 | `aarch64-apple-darwin` | `Axio Alpha.app` and README.txt in zip, for macOS 15 or later |
| Linux x86-64 | `x86_64-unknown-linux-gnu` | `axio` in tar.gz |
| Windows x86-64 | `x86_64-pc-windows-msvc` | `axio.exe` in zip |

Each archive also holds LICENSE and [THIRD-PARTY-NOTICES.txt](#licences).
The app has both inside it too.

Windows interactive use remains tier 2. The archived binary runs on the
build host during rehearsal. Clean-machine compatibility, installation,
uninstallation and recovery from an interrupted update need separate
evidence. The rehearsal changes PATH only for the temporary child processes.
It tests explicit executable paths and synthetic files. A separate
archive test checks that retrying an interrupted extraction leaves the
partial folder alone and succeeds in a fresh folder. These checks cover
same-version recovery only. They do not exercise a system installer,
cross-version rollback, a real earlier executable or shell aliases.

### Older Linux systems

The Linux file must start on Ubuntu 22.04 (glibc 2.35) and Debian 12
(glibc 2.36), although GitHub builds it on a newer system. Packaging reads
which versions of glibc, OpenSSL and libgcc the packed file asks for, and
stops if one is newer than `NEWEST` in `scripts/rehearse.py` allows. A test
compares the glibc version there with
[the install guide](../README.md#install-the-alpha).

Rust's standard library names two functions that came with glibc 2.39. It
uses them only where they exist, but naming them is enough for an older
system to refuse the file. `scripts/older-linux.ld` tells the linker that
they are missing. Axio never needs them. This works only with Rust's own
linker, LLD: with GNU ld both would seem to exist, at an address where a call
crashes, and the check of the versions would not notice. A test links a small
program with the release's own command and is red then.

If packaging stops after an update of Rust or of GitHub's machine, look up
the function behind the version that it names:

- If the program uses it only where it exists, as Rust does with `weak!`,
  add it to that file.
- Otherwise the program needs it. Never add it, since a call would crash.
  Build on an older system, or raise the version in both places.

### Licences

`THIRD-PARTY-NOTICES.txt` lists the open-source software inside each
download, with its licence, a link to its source and the licence texts
word for word. `scripts/notices.py` writes it while packaging, from the
locked dependencies of that platform and from the Rust standard library
of the pinned toolchain. The app's file covers the app and the `axio`
inside it. To read one without packaging, name the program. The second
line is for the Mac app and needs a Mac:

```sh
python3 scripts/notices.py axio
python3 scripts/notices.py axio-desktop axio
```

Packaging fails if the packed file leaves out a dependency that
`cargo tree` lists. It also fails if a dependency has a licence outside
the script's approved list, publishes no licence text or does not come
from crates.io. For a project that leaves the text out of its package,
`scripts/licences` has a copy from its repository. Signing keeps the file
the release run wrote, and `scripts/sign.py ready` refuses another one.

## Before publication

Publish `v0.1.0-alpha.2` only when all of these hold:

- Every job of one release run is green on the commit the draft targets.
  The three build jobs run the rehearsal's checks. They may have passed in
  different attempts of that run.
- `scripts/sign.py ready` accepted the signed Mac files against that
  run's files and wrote the final set, and somebody has
  [opened the signed app](#open-the-signed-app). Publish only the archives,
  checksums and notes it wrote, never those of an earlier rehearsal, and
  never claim a signature based on a hash alone.
- `CHANGELOG.md` has a finished section for this exact version, with
  breaking changes first. The release workflow refuses a section whose
  heading still says unreleased.
  The release page shows that section down to **Every change**, then a
  link to the rest.
- The README, command help and migration notes match the release
  commit, including [Install the alpha](../README.md#install-the-alpha).
- Clean-machine results are recorded. For the command these are the
  release run's own build jobs: each starts on a fresh hosted runner
  and tests the extracted executable as `axio-alpha` beside synthetic
  `axio` and `ax` files, which stay byte-identical. For the Mac files,
  install the signed copies on a physical Mac from a browser download,
  upgrade from the previous alpha, go back and remove them. Follow
  [decisions 8 and 15](decisions.md). Leave earlier data alone. The
  command installs as `axio-alpha`, the app as Axio Alpha, and neither
  replaces anything but an earlier alpha.
- The [public content contract](public-docs.md) and every source in
  [the allowlist](public.json) are verified at the exact release
  commit. Run `just check`,
  `python3 -B -m unittest discover -s .github/ci` and
  `python3 -B -m unittest discover -s scripts`. Check the guide on clean
  hosts, review migration and rollback steps and confirm the release
  channel and asset inventory. Keep prereleases out of stable feeds.
- The owner explicitly approves each of these at the time: running the
  release, signing, sending the Mac files to Apple and publishing the
  draft. Never move the tag.

Keep Web promotion separate. [Web's release review](public-docs.md#release-review)
requires signature evidence for each asset it offers, so it does not
offer the unsigned archives. Give Web the release ID, exact tag, commit,
versioned release notes and verified asset list. On withdrawal remove
download offers and leave earlier installations and data untouched.
Website rollout is a separate review.

## Release a draft

1. On a branch from current main, run `python3 -B scripts/release.py join`.
   It moves the [waiting entries](../CONTRIBUTING.md#changelog-entries)
   and anything under Unreleased into this version's section of
   `CHANGELOG.md`, links each file's pull request and removes the files.
   It changes nothing if Git doesn't name a file's pull request. Read the
   section, replace "unreleased candidate" in its heading with the release
   date and merge the result. The run refuses a section without a date,
   and entries that were merged since. For those, put "unreleased
   candidate" back and repeat this step.
2. Run **Alpha release** from main with the tag `v0.1.0-alpha.2`, from
   the Actions tab or with
   `gh workflow run release.yml --ref main -f tag=v0.1.0-alpha.2`.
   Running a workflow needs write access to the repository.
3. The first job checks the request before anything is built. It
   refuses a run from any other branch or tag, a tag other than `v`
   followed by the version in Cargo, a checkout that is not the
   dispatched commit, entries left in `changelog.d`, a changelog section
   that is missing, empty, marked unreleased or without breaking changes
   first, a README that
   installs another version, and a tag or release that already exists.
   Its token can only read, so it cannot see drafts.
4. The three build jobs are the rehearsal's, step for step. Each also
   keeps its files and build records as the artifact `axio-TARGET`. A
   repeated job replaces its own artifact.
5. The next job runs only once all three and Desktop's jobs have passed.
   It downloads the run's artifacts, recomputes each file's size and
   SHA-256 against its build record, which must name the same commit and
   run, and refuses a missing, damaged or unknown file. It keeps the
   checked set as the artifact `candidate`. The final job, which only a
   run with a tag has, checks the files in the same way and repeats the
   first job's checks with write access, which also finds drafts. It then
   creates a draft prerelease that targets the full
   commit, titled "not ready", with only the Linux and Windows archives.
   Its notes start with the same warning. Without the Mac files or
   `SHA256SUMS`, publishing it by mistake cannot offer a Mac file that
   Apple has not approved.
6. [Sign the Mac files](#sign-the-mac-files) and complete the draft.
7. [Open the signed app](#open-the-signed-app) from the draft.
8. Review the draft. Its target is the run's commit and it has five
   assets. Download them, check them as [Verify a download](#verify-a-download)
   describes, and compare each Linux and Windows archive's SHA-256 with
   the last line of its build job's packaging step. Read the notes.
9. With the owner's explicit approval, publish the draft as a
   prerelease, not as the latest release. Publishing creates the tag at
   the draft's commit.

If a job fails for a reason outside the code, such as a runner that never
came or a lost connection, choose **Re-run failed jobs** on the run's page,
or `gh run rerun RUN --failed`. That is right because a repeat always uses
the run's own commit. What passed stays, with its files, and only the
failed jobs and those that wait for them run again, the final job among
them. It checks every file against this run and commit, so nothing from
elsewhere can slip in. Do it within seven days, while the files are kept.
**Re-run all jobs** works too, but builds everything again.

If the code has to change, fix it on main and start a new run. If the run
created a draft, delete it before repeating a job or running the workflow
again, since the check refuses any existing release, draft or not.
Never move or reuse a published tag.

## Sign the Mac files

The owner does this by hand on their own Mac, in a clean checkout of the
release commit. It needs:

- Python 3.11 or later. The `python3` that comes with Apple's developer
  tools is older, and `scripts/sign.py` stops with a sentence that says so.
- `gh`, signed in to GitHub.
- A Developer ID Application certificate in the keychain and a notary login
  saved with `xcrun notarytool store-credentials`. Neither these names nor
  any key belongs in the repository or on GitHub.

1. Download the checked set from the release run into a new folder
   beside the checkout, never inside it. `scripts/sign.py` refuses a
   checkout that holds anything more than the release commit. `RUN` is the
   run's number, the last part of its address on GitHub:

   ```sh
   mkdir ../axio-alpha.2 &&
     gh run download RUN --name candidate --dir ../axio-alpha.2/candidate
   ```

2. Sign the Mac files and send them to Apple. The first name is the
   certificate's, the second the saved notary login's:

   ```sh
   export AXIO_SIGNING_IDENTITY="..."
   export AXIO_NOTARY_PROFILE="..."
   python3 -B scripts/sign.py sign RUN ../axio-alpha.2/candidate ../axio-alpha.2/signed
   ```

   This first asks GitHub about the run. It goes on only if that is the
   release workflow, started by hand on main at this commit, with every job
   passed, and if each file matches the record that its build job printed in
   its log. Without an answer it refuses.

   Then it signs `axio` once and puts that same copy inside the app. Both get
   the hardened runtime and a timestamp. Only the app gets a permission, to
   use the microphone for dictation. It prints
   Apple's submission number, waits for the answer and writes `signed` only
   if Apple accepts, with the approval attached to the app.

   After a lost connection or another failure, run the same command again.
   The signed files wait in `signed-unfinished` beside `signed`, and the
   command goes on with the same submission once it has checked that nothing
   in there changed. Files that Apple turned down are never tried again:
   delete that folder first.
3. Decide whether the release is ready. The team ID has ten characters:

   ```sh
   export AXIO_SIGNING_TEAM="..."
   python3 -B scripts/sign.py ready RUN ../axio-alpha.2/candidate ../axio-alpha.2/signed ../axio-alpha.2/final
   ```

   This needs no key. It writes `final` only if all of these hold:

   - GitHub confirms the run and its files again, as for signing.
   - Every file matches its build record for this commit and run.
   - The command, the app and the `axio` inside it each have a valid
     Developer ID signature from that team and Apple's approval. The app
     carries the approval with it and passes Gatekeeper.
   - The app may use the microphone. Neither program has another permission.
   - Apart from signatures, the Mac files are the ones the release run
     built. Neither program names this Mac's home folder.
   - The signed command passes the rehearsal's offline checks again, and
     the app's copy reports the release's version and commit.
   - The changelog section is finished.

4. Complete the draft with what `final` holds:

   ```sh
   tag=v0.1.0-alpha.2
   final=../axio-alpha.2/final
   gh release upload "$tag" "$final"/axio-* "$final/SHA256SUMS" --clobber &&
     gh release edit "$tag" --title "Axio ${tag#v}" --notes-file "$final/notes.md"
   ```

Anyone can read the certificate's name in a signed file.

### Open the signed app

No check opens the signed app. The release run opens only the unsigned one,
and the hardened runtime that comes with the signature can stop a program
that ran without it. So the owner does this by hand before every release that
has Mac files:

1. Download the app and the command from the draft in a browser, which marks
   them as a visitor's download would be.
2. Install both as [Install the alpha](../README.md#install-the-alpha) says.
   Open the app from Applications. macOS may ask only whether to open an app
   from the internet, and must say that Apple checked it.
3. In the app, open a project, send a message, let the agent edit a file and
   run a command, and open the terminal. Hold the dictation key, allow the
   microphone and speak a sentence. Run `axio-alpha --version`.
4. Remove both as [the guide](../README.md#update-go-back-or-remove) says.

Publish nothing if macOS refuses a file, or if the app closes or stops
working.

## Verify a download

Each release lists the SHA-256 of every archive
in `SHA256SUMS`. A matching checksum shows that your download is the
file the release published, undamaged. It does not show who built it:
the checksums come from the same release page as the archives, so
anyone able to replace one could replace the other.

`0.1.0-alpha.1` is unsigned on every platform. From `0.1.0-alpha.2`, the
Mac files are signed and approved by Apple before they are published.
The Linux and Windows archives have only the checksum, and the Windows
build has no Authenticode signature.

Download your platform's archive and `SHA256SUMS` into one folder and
check them there. On Linux:

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

On macOS:

```sh
shasum -a 256 --check --ignore-missing SHA256SUMS
```

Each prints `OK` beside the archive and exits 0 when it matches. On
Windows, in PowerShell, this prints `True` when it matches:

```powershell
$name = "axio-0.1.0-alpha.2-x86_64-pc-windows-msvc.zip"
$expected = (Select-String -Path SHA256SUMS -SimpleMatch "  $name").Line.Split(" ")[0]
(Get-FileHash $name -Algorithm SHA256).Hash -eq $expected
```

### Check a Mac signature

From `0.1.0-alpha.2`, macOS checks the signature and Apple's approval
the first time you open a file that a browser downloaded. You can ask it
yourself. Each of these prints nothing and exits 0 when Apple has
approved the file:

```sh
codesign --verify --strict --check-notarization -R=notarized ~/.local/bin/axio-alpha
spctl --assess --type execute "/Applications/Axio Alpha.app"
```

`codesign --display --verbose=2 FILE` shows who signed it. The app
carries Apple's approval, so its check works offline. The command cannot
carry one, so macOS asks Apple online.

### The macOS quarantine flag

A browser marks what it downloads with the `com.apple.quarantine` flag,
and extracting the archive can carry the flag over to `axio`. Files
downloaded with `curl` have no flag. If macOS refuses a file from
`0.1.0-alpha.2` or later, connect to the internet and try again. If it
still refuses, leave the flag alone, delete the file and download it
again.

`0.1.0-alpha.1` is unsigned, so macOS refuses to open it while the flag
is set. Check its checksum first, then clear the flag from that one
installed file:

```sh
xattr -d com.apple.quarantine ~/.local/bin/axio-alpha
```

This switches off macOS's own check for that file, so the checksum is
the only check left, and it shows only that the file is the one the
release published, not who built it. Never clear the flag recursively
or from a file whose checksum you have not checked. `xattr -l FILE`
lists a file's flags. `xattr -d` reports `No such xattr` when the flag
is absent.

## Later releases

Windows and Linux files stay unsigned until a later release. Before the
first installer or updater:

- Obtain owner approval for the verification key distributed
  independently of the downloads
  ([DST-017](capabilities/distribution.md#dst-017--verified-updates)),
  and verify a signed manifest with it.
- Do not promote a rehearsal checksum or claim a signature based on a
  hash alone.
