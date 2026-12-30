"""Check a release dispatch and write its notes. Never tags, signs or publishes."""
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
        raise ValueError(f"The tag must be v{VERSION}, from Cargo.toml, not {tag!r}.")


def check_readme(text, version):
    """Every install step at the release commit must install this release."""
    named = set(re.findall(r'(?m)^ *(\$?)version ?= ?"?([^"\s]+)"?$', text))
    if named != {("", version), ("$", version)}:
        raise ValueError(f"README.md does not install {version}. Update every install step.")


def notes(changelog, version, base, ready=False):
    """The version's changelog section, with repository links pinned to
    `base`, and how to verify downloads. Only a `ready` release says that
    its Mac files are signed. Any other says that it must not be published."""
    sections = [section for section in re.split(r"(?m)^## ", changelog)[1:]
                if re.match(rf"{re.escape(version)}(?: |\n|$)", section)]
    if not sections:
        raise ValueError(f"CHANGELOG.md has no section for {version}. Add one first.")
    if len(sections) > 1:
        raise ValueError(f"CHANGELOG.md has more than one section for {version}.")
    heading, _, body = sections[0].partition("\n")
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
    """Check the dispatch from GitHub's environment, then write the notes."""
    if env.get("GITHUB_REF") != "refs/heads/main":
        raise ValueError("Dispatch the release from main.")
    sha = env["GITHUB_SHA"]
    check_revision(sha)
    head = subprocess.run(["git", "rev-parse", "HEAD"], check=True, stdout=subprocess.PIPE,
                          text=True).stdout.strip()
    if head != sha:
        raise ValueError("The checkout is not the dispatched commit.")
    tag = env["TAG"]
    check_tag(tag)
    repository = env["GITHUB_REPOSITORY"]
    server = env.get("GITHUB_SERVER_URL", "https://github.com")
    text = notes(changelog.read_text(encoding="utf-8"), VERSION,
                 f"{server}/{repository}/blob/{sha}")
    check_readme(readme.read_text(encoding="utf-8"), VERSION)
    check_unused(tag, repository)
    if out:
        out.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["check"])
    parser.add_argument("--notes", type=Path, help="write the release notes to this file")
    args = parser.parse_args()
    try:
        check(os.environ, ROOT / "CHANGELOG.md", ROOT / "README.md", args.notes)
    except ValueError as error:
        raise SystemExit(f"Release refused. {error}")
    print(f"Ready to release v{VERSION} from {os.environ['GITHUB_SHA']}.")
