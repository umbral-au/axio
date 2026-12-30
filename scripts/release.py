"""Check a release dispatch and write its notes. Never tags, signs or publishes."""
import argparse
import os
from pathlib import Path
import re
import subprocess

from rehearse import ROOT, VERSION, check_revision

# A link target with neither a scheme nor a leading `#` is a repository path.
RELATIVE_LINK = re.compile(r"\]\((?![a-zA-Z][a-zA-Z0-9+.-]*:|#)([^)\s]+)\)")
# Everything below this heading stays in the changelog, behind a link.
DETAILS = "\n### Every change\n"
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
    try:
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
    parser.add_argument("action", choices=["check"])
    parser.add_argument("--notes", type=Path, help="write the release notes to this file")
    args = parser.parse_args()
    try:
        check(os.environ, ROOT / "CHANGELOG.md", ROOT / "README.md", args.notes)
    except ValueError as error:
        raise SystemExit(f"Release refused. {error}")
    doing = "Ready to release" if os.environ["TAG"] else "Rehearsing"
    print(f"{doing} v{VERSION} from {os.environ['GITHUB_SHA']}.")
