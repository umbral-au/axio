"""Keep source files from growing past a length that one person can read.

`long_files.txt` lists the files that were longer when the limit came, each with
its length. A listed file may only get shorter, and then its number follows:

    python3 -B .github/ci/lengths.py

This lowers numbers and takes files off, but never raises or adds one. If a long
file moved, or the list has a merge conflict, write it from the files as they are.
A number that went up needs its reason in the pull request:

    python3 -B .github/ci/lengths.py --anew
"""

import subprocess
import sys
from pathlib import Path

from changes import is_test

ROOT = Path(__file__).resolve().parents[2]
LIST = Path(__file__).with_name("long_files.txt")
LIMIT = 1000
ENDINGS = ("*.rs", "*.swift", "*.m", "*.h", "*.py", "*.sh")


def lengths():
    """The number of lines in each source file. Tests may be as long as they need."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *ENDINGS],
        cwd=ROOT, check=True, capture_output=True).stdout.decode()
    # A file that was moved or deleted stays in Git's list until that is staged.
    return {path: len((ROOT / path).read_bytes().splitlines()) for path in listed.split("\0")
            if path and not is_test(path) and (ROOT / path).is_file()}


def read(text):
    return {path: int(length) for length, path in (line.split(" ", 1) for line in text.splitlines())}


def written(listed):
    return "".join(f"{length} {path}\n" for path, length in sorted(listed.items()))


def anew(found):
    return {path: length for path, length in found.items() if length > LIMIT}


def lowered(found, listed):
    return {path: min(length, listed[path]) for path, length in anew(found).items() if path in listed}


def faults(found, listed):
    """What is wrong, in a sentence for each file."""
    wrong = []
    for path, length in sorted(found.items()):
        most = max(listed.get(path, 0), LIMIT)
        if length > most:
            wrong.append(f"{path} has {length} lines and may have {most}. Move a part that stands "
                         "alone, or its tests, into a file of its own.")
    if lowered(found, listed) != listed:
        wrong.append("A listed file got shorter or is gone. Run `python3 -B .github/ci/lengths.py`.")
    return wrong


def main(arguments):
    if arguments not in ([], ["--anew"]):
        raise SystemExit("Usage: python3 -B .github/ci/lengths.py [--anew]")
    found = lengths()
    listed = anew(found) if arguments else lowered(found, read(LIST.read_text(encoding="utf-8")))
    LIST.write_text(written(listed), encoding="utf-8", newline="\n")
    if wrong := faults(found, listed):
        raise SystemExit("\n".join(wrong))


if __name__ == "__main__":
    main(sys.argv[1:])
