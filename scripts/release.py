"""Join a release's changelog, check its dispatch and write its notes. Never tags,
signs or publishes."""
import argparse
import os
from pathlib import Path
import re
import subprocess

from rehearse import REPOSITORY, ROOT, VERSION, check_revision

# A link target with neither a scheme nor a leading `#` is a repository path.
RELATIVE_LINK = re.compile(r"\]\((?![a-zA-Z][a-zA-Z0-9+.-]*:|#)([^)\s]+)\)")
# Everything below this heading stays in the changelog, behind a link.
DETAILS = "\n### Every change\n"
# A change waits for the release in a file such as changelog.d/added-find-a-chat.md.
WAITING = "changelog.d"
# The parts of a version's section, in their order.
PARTS = ["Breaking", "Added", "Changed", "Removed", "Fixed"]
NAME = re.compile(rf"({'|'.join(PARTS).lower()})(-[a-z0-9]+)+\.md")
# A list item whose further lines are indented, so it cannot end its section.
ENTRY = re.compile(r"- \S.*(\n(  .*)?)*")
HEADING = re.compile(r"(?m)^ *(- )?#{1,6}( |$)|^ +(=+|--+) *$")
# Heads the draft until scripts/sign.py writes the final notes.
PENDING = """> **Not ready to publish.** The Mac files are missing. They still need a
> signature and Apple's approval.

"""
NOTICE = """
### Verify downloads

{mac}The Linux and Windows archives are unsigned. `SHA256SUMS` shows that a
download matches what this release published, not who built it.
[Verify a download]({base}/docs/alpha.md#verify-a-download) gives the
commands for each platform.
"""
MAC = """The Mac files are signed with a Developer ID and approved by Apple.
"""


def check_tag(tag):
    if tag != f"v{VERSION}":
        raise ValueError(f"The tag must be v{VERSION}, from apps/cli/Cargo.toml, not {tag!r}.")


def check_readme(text, version):
    """Every install step at the release commit must install this release."""
    named = set(re.findall(r'(?m)^ *(\$?)version ?= ?"?([^"\s]+)"?$', text))
    if named != {("", version), ("$", version)}:
        raise ValueError(f"README.md does not install {version}. Update every install step.")


def split(changelog, version):
    """The changelog's sections and the index of the version's own."""
    sections = re.split(r"(?m)^(?=## )", changelog)
    found = [index for index, section in enumerate(sections)
             if re.match(rf"## {re.escape(version)}(?: |\n|$)", section)]
    if not found:
        raise ValueError(f"CHANGELOG.md has no section for {version}. Add one first.")
    if len(found) > 1:
        raise ValueError(f"CHANGELOG.md has more than one section for {version}.")
    return sections, found[0]


def notes(changelog, version, base, ready=False):
    """The version's changelog section, with repository links pinned to
    `base`, and how to verify downloads. Only a `ready` release says that
    its Mac files are signed. Any other says that it must not be published."""
    sections, own = split(changelog, version)
    heading, _, body = sections[own].partition("\n")
    if "unreleased" in heading.lower():
        raise ValueError(f"CHANGELOG.md still marks {version} as unreleased: {heading!r}.")
    body = body.strip()
    if not body:
        raise ValueError(f"CHANGELOG.md's section for {version} is empty.")
    if "Breaking" in re.findall(r"(?m)^### (.+)$", body)[1:]:
        raise ValueError(f"CHANGELOG.md must list Breaking changes first in {version}.")
    page, details, _ = body.partition(DETAILS)
    if details:
        body = f"{page}{DETAILS}\nThe [changelog](CHANGELOG.md) lists every change.\n"
    body = RELATIVE_LINK.sub(lambda link: f"]({base}/{link[1]})", body)
    return ("" if ready else PENDING) + body + "\n" + NOTICE.format(
        base=base, mac=MAC if ready else "")


def waiting(folder):
    """The part and text of each entry in `folder`, by path. One bad file refuses all."""
    entries, wrong = {}, []
    for path in sorted(folder.iterdir()) if folder.exists() else []:
        name = NAME.fullmatch(path.name)
        if not name or path.is_symlink() or not path.is_file():
            wrong.append("must be a file named like added-find-a-chat.md, starting with "
                         f"{', '.join(PARTS[:-1]).lower()} or {PARTS[-1].lower()}")
        else:
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            entries[path] = name[1].capitalize(), text
            if not ENTRY.fullmatch(text) or HEADING.search(text) or "\ufffd" in text:
                wrong.append("must hold one entry: `- `, then the text, with two spaces before "
                             "each further line and no heading")
            elif f"{REPOSITORY}/pull/" in text:
                wrong.append("must not link a pull request, since the release adds the link")
            else:
                continue
        wrong[-1] = f"{WAITING}/{path.name} {wrong[-1]}."
    if wrong:
        raise ValueError("\n".join(wrong))
    return entries


def git(root, *args):
    return subprocess.run(["git", *args], cwd=root, check=True, stdout=subprocess.PIPE,
                          text=True, encoding="utf-8").stdout.strip()


def link(root, path):
    """The pull request whose squash commit added this file."""
    subject = git(root, "log", "-1", "--diff-filter=A", "--no-renames", "--format=%s", "--",
                  f"{WAITING}/{path.name}")
    number = re.search(r"\(#(\d+)\)$", subject)
    if not number:
        raise ValueError(f"{WAITING}/{path.name} has no pull request. The commit that added it "
                         f"must end in its number, like (#123), but says {subject!r}.")
    return int(number[1])


def add(section, part, text):
    """The section with `text` at the end of a part. A new part goes in the order of
    PARTS, and all but Breaking go below the release page if there is one."""
    pieces = re.split(r"(?m)^(?=####? )", section.rstrip() + "\n\n")
    names = [piece.partition("\n")[0].lstrip("# ") for piece in pieces]
    page = part != "Breaking" and DETAILS in section
    if part not in names:
        before = PARTS[:PARTS.index(part)] + ["Every change"] * page
        at = max((index for index, name in enumerate(names) if name in before), default=0) + 1
        pieces.insert(at, f"###{'#' * page} {part}\n")
        names.insert(at, part)
        text = "\n" + text
    at = names.index(part)
    pieces[at] = f"{pieces[at].rstrip()}\n{text}\n\n"
    return "".join(pieces)


def join(root):
    """Move every waiting entry, and what is under Unreleased, into the version's section."""
    changelog = root / "CHANGELOG.md"
    sections, own = split(changelog.read_text(encoding="utf-8"), VERSION)
    if "unreleased" not in sections[own].partition("\n")[0].lower():
        raise ValueError(f"CHANGELOG.md's section for {VERSION} has a date. If it is not "
                         "published yet, mark it as unreleased again first.")
    if git(root, "status", "--porcelain", "--", WAITING):
        raise ValueError(f"Commit or remove your changes in {WAITING} first.")
    if git(root, "rev-parse", "--is-shallow-repository") == "true":
        raise ValueError("Finding the pull requests needs the whole history. "
                         "Run `git fetch --unshallow` first.")
    entries = waiting(root / WAITING)
    numbers = {path: link(root, path) for path in entries}
    for index, section in enumerate(sections):
        if section.startswith("## Unreleased\n"):
            head, *pieces = re.split(r"(?m)^### ", section)
            parts = [piece.partition("\n")[::2] for piece in pieces]
            if head.strip() != "## Unreleased" or not {part for part, _ in parts} <= set(PARTS):
                raise ValueError("CHANGELOG.md has more than entries under Unreleased. "
                                 "Move the rest by hand.")
            for part, text in parts:
                if text.strip():
                    sections[own] = add(sections[own], part, text.strip())
            sections[index] = ""
    for path in sorted(entries, key=lambda path: (numbers[path], path.name)):
        part, text = entries[path]
        url = f"https://github.com/{REPOSITORY}/pull/{numbers[path]}"
        sections[own] = add(sections[own], part,
                            f"{text.removesuffix('.')}\n  ([#{numbers[path]}]({url})).")
    changelog.write_text("".join(sections).rstrip() + "\n", encoding="utf-8", newline="\n")
    for path in entries:
        path.unlink()
    if entries:
        (root / WAITING).rmdir()
    return len(entries)


def gh_api(*args):
    return subprocess.run(["gh", "api", *args], check=True, stdout=subprocess.PIPE,
                          text=True).stdout.split()


def check_unused(tag, repository):
    """Refuse a tag that exists, or a release of it. Drafts count where the
    token can see them, which needs write access."""
    refs = gh_api(f"repos/{repository}/git/matching-refs/tags/{tag}", "--jq", ".[].ref")
    if f"refs/tags/{tag}" in refs:
        raise ValueError(f"The tag {tag} already exists. A release never moves a tag.")
    if tag in gh_api("--paginate", f"repos/{repository}/releases", "--jq", ".[].tag_name"):
        raise ValueError(f"A release for {tag} already exists, perhaps as a draft. "
                         "Review it, and delete a failed draft before dispatching again.")


def check(env, changelog, readme, out=None):
    """Check the dispatch from GitHub's environment, then write the notes.

    Without a tag it is a rehearsal. That needs only the right branch and
    commit, and says what a release would still refuse."""
    if env.get("GITHUB_REF") != "refs/heads/main":
        raise ValueError("Dispatch the release from main.")
    sha = env["GITHUB_SHA"]
    check_revision(sha)
    head = subprocess.run(["git", "rev-parse", "HEAD"], check=True, stdout=subprocess.PIPE,
                          text=True).stdout.strip()
    if head != sha:
        raise ValueError("The checkout is not the dispatched commit.")
    tag = env["TAG"]
    if tag:
        check_tag(tag)
    repository = env["GITHUB_REPOSITORY"]
    server = env.get("GITHUB_SERVER_URL", "https://github.com")
    folder = changelog.parent / WAITING
    try:
        if left := sorted(path.name for path in folder.iterdir()) if folder.exists() else []:
            raise ValueError(f"{WAITING} still holds {', '.join(left)}. "
                             "Run `scripts/release.py join` and merge the result.")
        text = notes(changelog.read_text(encoding="utf-8"), VERSION,
                     f"{server}/{repository}/blob/{sha}")
        check_readme(readme.read_text(encoding="utf-8"), VERSION)
        check_unused(f"v{VERSION}", repository)
    except ValueError as reason:
        if tag:
            raise
        print(f"::notice title=A release would be refused::{reason}")
        return
    if out:
        out.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["join", "check"])
    parser.add_argument("--notes", type=Path, help="write the release notes to this file")
    args = parser.parse_args()
    try:
        if args.action == "join":
            print(f"Joined {join(ROOT)} files into the section for {VERSION}. Read it.")
        else:
            check(os.environ, ROOT / "CHANGELOG.md", ROOT / "README.md", args.notes)
            doing = "Ready to release" if os.environ["TAG"] else "Rehearsing"
            print(f"{doing} v{VERSION} from {os.environ['GITHUB_SHA']}.")
    except ValueError as error:
        refused = "Nothing changed" if args.action == "join" else "Release refused"
        raise SystemExit(f"{refused}. {error}")
