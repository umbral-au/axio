"""Decide what a pull request can break, and so what it runs.

`classify` runs before the check jobs. It compares the pull request's
merge commit with its first parent, the base, in Git. `areas` answers
whether the added, modified and deleted files need the engine's checks,
Desktop's, Desktop's second variant, a Mac and Windows. Everything but
documentation needs Windows. For the rest, Linux checks privacy and the
CI scripts and confirms in Git that the engine did not change. Any doubt
and the label `full` run everything, also the tests on a Mac. Otherwise a
pull request only takes one for the window. A merge to main always checks
everything, and so does the daily run unless `tested.py` finds a run on
main that has checked all of the commit.

Documentation is regular Markdown that no skipped step reads.
The public guide checks run in the privacy step even on docs-only PRs.
`markdown_reads` guards against reads outside that step.
"""

import json
import os
import re
import subprocess
import sys
from pathlib import Path, PurePosixPath
from typing import NamedTuple

import sources

ROOT = Path(__file__).resolve().parents[2]


class Change(NamedTuple):
    status: str
    old_mode: str
    new_mode: str
    path: str


class Unsure(Exception):
    """A reason the change cannot be classified, so full CI runs."""


STATUS = {"A": "Added", "M": "Modified", "D": "Deleted"}
REGULAR = {"100644", "100755"}
ABSENT = "000000"
# Folders that CI, tests or builds read, matched at any depth and in any
# case. A folder whose name contains "fixture" counts too.
READ_FOLDERS = {".github", "benches", "crates", "examples", "scripts", "src", "test", "tests"}
# Axio reads these instruction files from the folder it works in.
INSTRUCTIONS = "agents.md"

# What classify answers, each with true or false.
# There are few hosted Macs, and each takes one job. So `mac` runs only the
# window trials there. The tests run on somebody's own Mac before the merge and
# on a hosted one after it, unless `mac_tests` asks for them.
ANSWERS = ("engine", "desktop", "variants", "mac", "mac_tests", "windows")
# These build, run or judge the Desktop checks.
DESKTOP = ("apps/desktop/", ".github/workflows/desktop.yml", ".github/ci/dependencies.py",
           ".github/ci/linux_packages.sh", ".github/ci/verdict.py")
# Desktop has a second variant with local voice, and a voice trial. Ordinary
# changes wait for the merge to see them. Voice code and what builds or runs
# the variant do not, and neither do unknown paths such as apps/desktop/check.sh.
# test_changes.py finds voice code that is missing. On a Mac the variant is a
# second round of the tests with the interface of the other systems. The voice
# trial runs there whenever a Mac does.
VARIANTS = (".github/ci/dependencies.py", ".github/ci/linux_packages.sh", ".github/workflows/desktop.yml",
            "apps/desktop/dictation/", "apps/desktop/src/Conversation.swift",
            "apps/desktop/src/LocalSpeech.swift", "apps/desktop/src/storage/speech.rs",
            "apps/desktop/src/local/", "apps/desktop/src/ui/turn.rs", "apps/desktop/src/voice.rs",
            "apps/desktop/src/voice/", "apps/desktop/tests/ConversationTrial.swift",
            "apps/desktop/tests/SpeechTrial.swift", "apps/desktop/tests/window/dictation.rs",
            "apps/desktop/tests/window/voice_trials.py", "apps/desktop/tests/window/voice_settings.rs")
# These need a Mac before the merge whatever changes in them, except tests: each
# system does them in its own way, or the release depends on them. A path covers
# everything that starts with it. test_sources.py finds files that delete,
# overwrite, start or end something and holds those that a Mac can check later.
RISKY = {
    "turn controls and review actions": (
        "apps/desktop/src/ui/buttons.rs", "apps/desktop/src/ui/turn.rs",
        # Their checks say what waits while somebody speaks.
        "apps/desktop/src/changes/commands.rs", "apps/desktop/src/prompt.rs", "apps/desktop/src/prompt/send_key.rs", "apps/desktop/src/turns.rs",
        "apps/desktop/src/voice/",
    ),
    "sign-in and keys": (
        "crates/axio-protocol/src/provider.rs",
        "crates/axio-protocol/src/words.rs",
        "crates/axio-protocol/src/token.rs",
        "crates/axio-providers/src/credentials", "crates/axio-providers/src/provider/chatgpt/",
        "apps/desktop/src/settings/api_key.rs", "apps/desktop/src/settings/sign_in.rs", "apps/cli/src/auth", "apps/tui/src/key_entry", "crates/axio-key-entry/src/", "crates/axio-engine/src/redact",
        "crates/axio-engine/src/saved.rs",
    ),
    "starting and stopping processes": (
        "crates/axio-protocol/src/tool.rs",
        "crates/axio-runtime/src/background/", "crates/axio-io/src/cancel.rs",
        "crates/axio-io/src/process/", "crates/axio-runtime/src/shell/",
        "apps/desktop/src/worktrees/repository/setup/group.rs", "apps/desktop/src/local/output.rs",
        "apps/desktop/src/shell", "apps/desktop/src/terminal",
        "apps/tui/src/external.rs", "apps/cli/src/interrupt",
    ),
    "moving to the Trash": ("apps/desktop/src/worktrees/repository/trash.rs",),
    "the release": (
        ".github/workflows/release.yml", "apps/desktop/build.rs",
        "apps/desktop/build.sh", "apps/desktop/check.sh", "apps/desktop/fetch.sh", "apps/desktop/package",
        "scripts/mac_app.py", "scripts/notices.py", "scripts/rehearse.py", "scripts/release.py",
        "scripts/sign.py",
    ),
}
# Files that are all about the Mac, and what marks code for it in other files. Git
# reads the second by line. Tests do not count. The rows of Settings hold the
# controls of local voice, which people have on a Mac.
MAC_FILES = (r"\.(entitlements|h|m|plist|swift)$"
             r"|^apps/desktop/src/settings/list\.rs$")
MAC_CODE = (r'target_os *= *"macos"|target_vendor *= *"apple"|axio_app(kit|le_voice)'
            r'|extern "C" \{')
# These choose what gets built, so they need a Mac too.
MANIFESTS = {"Cargo.lock", "Cargo.toml"}
# Everything else, such as a manifest, a lockfile or a new folder, is unknown.
KNOWN = (".github/", "AGENTS.md", "crates/", "apps/desktop/Nocturne/", "apps/desktop/dictation/src/",
         "apps/desktop/dictation/tests/", "apps/desktop/src/", "apps/desktop/tests/", "docs/", "scripts/",
         "apps/cli/src/", "apps/cli/tests/", "apps/tui/src/")
# The label that asks for every check. No label can ask for fewer.
FULL = "full"

# Lists longer than this end with a count, to keep the summary small.
LISTED = 300

MARKDOWN = re.compile(r"\.md\b", re.IGNORECASE)
INCLUDE = re.compile(r"\b(include(?:_str|_bytes)?)\s*!\s*[(\[{]")
# The classifier and the tests that give it file names name Markdown files
# without reading them.
CLASSIFIER = {".github/ci/changes.py", ".github/ci/test_changes.py"}
# Only a release reads the changelog and README through these scripts. Their
# tests use synthetic files, so a documentation-only change cannot break
# them.
RELEASE_NOTES = {"scripts/release.py", "scripts/test_release.py",
                 "scripts/sign.py", "scripts/test_sign.py"}
# These tests and their shared reader run in the privacy step, including on documentation changes.
GUIDE_TESTS = {".github/ci/test_public_docs.py", ".github/ci/test_install.py",
               ".github/ci/test_references.py", ".github/ci/references.py"}
# This writes Markdown of its own into a scratch folder and reads only that.
MADE_UP = {"apps/desktop/tests/window/trials/reopen.py"}


def parse(raw):
    """Read `git diff-tree -r -z` output. A rename or copy lists both paths."""
    fields = raw.decode("utf-8", "surrogateescape").split("\0")
    if fields[-1] == "":
        fields.pop()
    found = []
    position = 0
    while position < len(fields):
        meta = fields[position]
        parts = meta[1:].split(" ") if meta.startswith(":") else []
        if len(parts) != 5:
            raise ValueError(f"Unexpected diff entry {meta!r}.")
        old_mode, new_mode, _, _, status = parts
        count = 2 if status[:1] in "RC" else 1
        paths = fields[position + 1:position + 1 + count]
        if len(paths) != count or not all(paths):
            raise ValueError(f"Diff entry {meta!r} lacks its path.")
        found += [Change(status, old_mode, new_mode, path) for path in paths]
        position += 1 + count
    return found


def refusal(change):
    """Why this change is not documentation, or None if it is."""
    path = PurePosixPath(change.path)
    if change.status not in STATUS:
        return f"`{change.path}` has the change type `{change.status}`."
    modes = {change.old_mode, change.new_mode} - {ABSENT}
    if not modes or not modes <= REGULAR:
        return f"`{change.path}` is not a regular file."
    if path.suffix != ".md":
        return f"`{change.path}` is not a Markdown file."
    for folder in path.parts[:-1]:
        if folder.lower() in READ_FOLDERS or "fixture" in folder.lower():
            return f"`{change.path}` is under `{folder}/`, which CI, tests or builds read."
    if path.name.lower() == INSTRUCTIONS:
        return f"`{change.path}` is an instruction file that Axio reads."
    return None


def needs_full_ci(changes):
    """Why these changes need full CI, or None when all are documentation."""
    if not changes:
        return "No files changed."
    for change in changes:
        reason = refusal(change)
        if reason:
            return reason
    return None


def is_test(path):
    source = PurePosixPath(path)
    return source.name == "tests.rs" or source.name.startswith("test_") or "tests" in source.parts


def areas(changes, code, shared, labels):
    """Why these changes need each of ANSWERS. None is no need.

    `code` is what mac_code finds and `shared` what read_by_desktop finds.
    """
    needed = dict.fromkeys(ANSWERS)

    def need(name, reason):
        needed[name] = needed[name] or reason

    def need_all(reason):
        for name in needed:
            need(name, reason)

    if FULL in labels:
        need_all(f"The label `{FULL}` asks for every check.")
    if not changes:
        need_all("No files changed.")
    for change in changes:
        path = change.path
        if refusal(change) is None:
            continue  # Nothing reads documentation.
        need("windows", f"`{path}` is more than documentation.")
        if not path.startswith("apps/desktop/"):
            need("engine", f"`{path}` is part of the engine or its checks.")
        if path.startswith(DESKTOP):
            need("desktop", f"`{path}` is part of Desktop or its checks.")
        # A crate that Desktop depends on ends with a slash and covers all in it.
        if path in shared or path.startswith(tuple(name for name in shared if name[-1] == "/")):
            need("desktop", f"Desktop reads `{path}`.")
        if path.startswith(VARIANTS):
            need("variants", f"`{path}` has or builds voice code.")
        for area, starts in RISKY.items():
            if path.startswith(starts) and not is_test(path):
                need("mac", f"`{path}` belongs to {area}.")
        if re.search(MAC_FILES, path) or path in code:
            need("mac", f"`{path}` can work differently on the Mac.")
        if PurePosixPath(path).name in MANIFESTS:
            need("mac", f"`{path}` chooses what gets built.")
        if not path.startswith(KNOWN):
            need_all(f"`{path}` can affect anything.")
    return needed


def git(cwd, *args):
    return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True).stdout


def merge_base(env, cwd):
    """The base: the first parent of the pull request's merge commit."""
    if env.get("GITHUB_EVENT_NAME") != "pull_request":
        raise Unsure("Only a pull request can leave out checks.")
    event = json.loads(Path(env["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    head = event["pull_request"]["head"]["sha"]
    commits = git(cwd, "rev-list", "--parents", "-n", "1", "HEAD").decode().split()
    # A shallow checkout of one commit shows no parents.
    if commits[0] != env.get("GITHUB_SHA") or len(commits) != 3 or commits[2] != head:
        raise Unsure("The checkout is not the pull request's merge commit with both parents.")
    return commits[1]


def changed(base, cwd):
    """Every file the merge changes against the base. A rename is a deletion and an addition."""
    return parse(git(cwd, "diff-tree", "-r", "-z", "--no-renames", base, "HEAD"))


def mac_code(base, cwd):
    """The Rust, Python and TOML files with code for the Mac, before or after the change."""
    found = set()
    for commit in (base, "HEAD"):
        run = subprocess.run(["git", "grep", "-lzE", "-e", MAC_CODE, commit, "--",
                              "*.rs", "*.py", "*.toml"], cwd=cwd, capture_output=True)
        # Git reports 1 when no file matches.
        if run.returncode > 1:
            run.check_returncode()
        listed = run.stdout.decode("utf-8", "surrogateescape").split("\0")
        found |= {name.removeprefix(f"{commit}:") for name in listed if name}
    return {path for path in found if not is_test(path)}


def read_by_desktop(base, cwd):
    """The engine's files and crates that Desktop reads, before or after the change.

    The window trials also run the engine as a program, so what only they would
    notice shows after the merge.
    """
    found = set()
    for commit in (base, "HEAD"):
        listed = git(cwd, "ls-tree", "-r", "-z", "--name-only", commit)
        run = subprocess.run(["git", "grep", "-Iz", "--no-color", "-F", "-e", "../", commit, "--",
                              ":!*.md"], cwd=cwd, capture_output=True)
        # Git reports 1 when no file matches.
        if run.returncode > 1:
            run.check_returncode()
        files = {}
        for line in run.stdout.decode("utf-8", "surrogateescape").split("\n"):
            name, _, text = line.partition("\0")
            name = name.removeprefix(f"{commit}:")
            files[name] = files.get(name, "") + text + "\n"
        found |= sources.outside(
            "apps/desktop", files, set(listed.decode("utf-8", "surrogateescape").split("\0")))
    return found


def balanced(text, start):
    """The text from the bracket at `start` to its match."""
    depth = 0
    for index in range(start, min(len(text), start + 2000)):
        if text[index] in "([{":
            depth += 1
        elif text[index] in ")]}":
            depth -= 1
            if depth == 0:
                return text[start:index + 1]
    return text[start:start + 2000]


def statement(text, index):
    """The statement around `index`, roughly: from the last `;` or brace to the next."""
    start = max(text.rfind(mark, 0, index) for mark in ";{}") + 1
    ends = [end for end in (text.find(mark, index) for mark in ";}") if end != -1]
    return text[start:min(ends, default=len(text))]


def markdown_reads(path, text):
    """Ways a Rust or Python source reads a Markdown file."""
    found = []
    if path.endswith(".rs"):
        for match in INCLUDE.finditer(text):
            if MARKDOWN.search(balanced(text, match.end() - 1)):
                found.append(f"{path} includes Markdown with `{match.group(1)}!`.")
        for match in re.finditer(r"CARGO_MANIFEST_DIR", text):
            if MARKDOWN.search(statement(text, match.start())):
                found.append(f"{path} reads Markdown from its package.")
        if "CARGO_PKG_README" in text:
            found.append(f"{path} reads `CARGO_PKG_README`, which names a Markdown file.")
        if PurePosixPath(path).name == "build.rs" and MARKDOWN.search(text):
            found.append(f"{path} is a build script that names Markdown.")
    elif (path.endswith(".py") and path not in CLASSIFIER | RELEASE_NOTES | GUIDE_TESTS | MADE_UP
          and MARKDOWN.search(text)):
        found.append(f"{path} names a Markdown file.")
    return found


def append(env, name, text):
    if name in env:
        with open(env[name], "a", encoding="utf-8") as output:
            output.write(text)


def classify(env, cwd=ROOT):
    """Tell the check jobs what this pull request needs. Never fails."""
    try:
        base = merge_base(env, cwd)
        event = json.loads(Path(env["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
        labels = [label["name"] for label in event["pull_request"]["labels"]]
        needed = areas(changed(base, cwd), mac_code(base, cwd), read_by_desktop(base, cwd), labels)
    except Exception as error:
        reason = str(error)
        if not isinstance(error, Unsure):
            reason = f"Could not classify the change: {error}"
            print(f"::warning::{reason}")
        needed = dict.fromkeys(ANSWERS, reason)
    if not any(needed.values()):
        summary = (
            "### Documentation-only change\n\nEvery changed file is documentation, so Linux "
            "will check privacy and the CI scripts.\n"
        )
    else:
        later = " Its tests on a hosted one wait for the merge." if needed["mac"] and not needed["mac_tests"] else ""
        summary = (
            "### What this change needs\n\n"
            f"- **Engine:** {needed['engine'] or 'not needed.'}\n"
            f"- **Desktop:** {needed['desktop'] or 'not needed.'}\n"
            f"- **Its second variant and voice trial:** {needed['variants'] or 'not needed.'}\n"
            f"- **Mac:** {needed['mac'] or 'after the merge.'}{later}\n"
            f"- **Windows:** {needed['windows']}\n\n"
            "Everything runs after the merge.\n"
        )
    print(summary)
    append(env, "GITHUB_STEP_SUMMARY", summary)
    append(env, "GITHUB_OUTPUT", "".join(
        f"{name}={'true' if wanted else 'false'}\n" for name, wanted in needed.items()))


def cell(path):
    """A path as a table cell."""
    text = path.replace("\n", " ").replace("|", "\\|")
    return f"`` {text} ``" if "`" in text else f"`{text}`"


def render(env, base, changes):
    outcome = env.get("PRIVACY") or "not run"
    if needs_full_ci(changes) is None:
        kind, reason = "Documentation", "on this documentation change"
    else:
        kind, reason = "Desktop", "of the engine, which did not change"
    lines = [
        f"### {kind}-only change · check (ubuntu-latest)", "",
        f"Privacy and CI script tests ran on Linux ({outcome}). "
        f"Skipped formatting, lint and workspace tests {reason}. "
        "Everything runs on all three platforms after the merge.", "",
    ]
    lines += [f"Changed files, compared with the base `{base[:12]}`:", "",
              "| Change | File |", "| --- | --- |"]
    lines += [f"| {STATUS[c.status]} | {cell(c.path)} |" for c in changes[:LISTED]]
    if len(changes) > LISTED:
        lines.append(f"| … | {len(changes) - LISTED} more |")
    return "\n".join(lines) + "\n"


def report(env, cwd=ROOT):
    """Say what the check job skipped, since the engine did not change. Fails on any doubt."""
    try:
        base = merge_base(env, cwd)
        changes = changed(base, cwd)
        reason = areas(changes, (), (), ())["engine"]
    except Exception as error:
        base, reason = None, f"Could not confirm that the engine did not change: {error}"
    if reason is not None:
        append(env, "GITHUB_STEP_SUMMARY", (
            f"### The engine needs its checks\n\n{reason} This job skipped the build "
            "and tests, so it fails. Re-run the workflow to run full CI.\n"
        ))
        print(f"::error::{reason}")
        raise SystemExit(reason)
    summary = render(env, base, changes)
    print(summary)
    append(env, "GITHUB_STEP_SUMMARY", summary)
    if env.get("PRIVACY") != "success":
        message = "The privacy check and CI script tests did not pass."
        print(f"::error::{message}")
        raise SystemExit(message)
    print("::notice title=The engine did not change::Privacy and CI script tests passed.")


def main(argv=None):
    # The Windows console code page would mangle the summary in the job log.
    sys.stdout.reconfigure(encoding="utf-8")
    command = (argv if argv is not None else sys.argv[1:]) or [""]
    if command[0] == "classify":
        classify(os.environ)
    elif command[0] == "report":
        report(os.environ)
    else:
        raise SystemExit("Usage: changes.py classify|report")


if __name__ == "__main__":
    main()
