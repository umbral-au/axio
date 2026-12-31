"""Run python3 -B .github/ci/references.py after moving source files.

Check all literal repository paths in prose together. Links and headings
are checked on every pull request by test_references.py.
"""
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
TRACKED = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT, text=True)
FILES = {Path(p) for p in TRACKED.split("\0") if p and (ROOT / p).is_file()}
PATHS = FILES | {parent for path in FILES for parent in path.parents}
DESKTOP = Path("apps/desktop")  # The app's sources. Its saved data below keeps its names wherever they go.
# Where Desktop keeps what it saves. Installed versions look for exactly these names.
SAVED = (("chats", "chats.json"), ("dictionary", "words.json"), ("drafts", "drafts.json"),
         ("model", "last.json"), ("notifications", "choice.json"), ("preferences", "settings.json"),
         ("queues", "queues.json"), ("queues", "agent-queues.json"),
         ("recent", "projects.json"), ("speech", "model"),
         ("worktrees", "setup.json"), ("worktrees", "unfinished.json"))


def documents():
    # Ignore fenced examples, keeping line numbers for diagnostics.
    fence = re.compile(r"(?ms)^ *(`{3,}|~{3,})[^\n]*\n.*?^ *\1 *$")
    for path in sorted(FILES):
        if path.suffix == ".md":
            text = (ROOT / path).read_text(encoding="utf-8")
            yield path, fence.sub(lambda m: "\n" * m[0].count("\n"), text)


def missing_paths(path, text, paths):
    if path == Path("docs/decisions.md"):  # Historical paths.
        return
    # Skip patterns, commands, line numbers and bare filenames. Desktop's
    # editor examples use src/ in the reader's project, and the target
    # architecture names proposed crates alongside the existing ones.
    literal = re.compile(r"`(?:\./)?((?:src|crates|apps|desktop|scripts|tests|docs|\.github)/[\w./-]*)`")
    for number, line in enumerate(text.splitlines(), 1):
        for name in literal.findall(line):
            target = Path(name)
            if name.startswith("desktop/") and name.split("/")[1] in dict(SAVED):
                continue
            if target.is_relative_to(DESKTOP / "target"):
                continue
            if name.startswith("src/") and path.is_relative_to(DESKTOP):
                continue
            if path == Path("docs/target-architecture.md") and target.parent == Path("crates"):
                continue
            if name.startswith("src/") and path.parts[0] == "crates":
                target = Path(*path.parts[:2]) / target
            if target not in paths:
                yield f"{path}:{number}: Update the missing path {name}."


if __name__ == "__main__":
    errors = [error for path, text in documents() for error in missing_paths(path, text, PATHS)]
    if errors:
        sys.exit("\n".join(errors))
