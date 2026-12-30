"""Refuse a program for people that was built with a switch for tests.

    python3 .github/ci/shipped.py axio
    python3 .github/ci/shipped.py axio-desktop

A package keeps what only tests may reach, such as an answer of their own to a
name lookup, behind its Cargo feature `trial`. The app's window trials have
features that end in `-trial`. Tests ask for them under `dev-dependencies`,
which Cargo leaves out of a program. In any other place the same words switch
them on for the program too, and nothing says so. This asks Cargo which
features the program gets, on every system at once.
"""
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
FOLDERS = {"axio": ROOT, "axio-desktop": ROOT / "apps/desktop"}


def switches(program, folder):
    """The packages in the program with such a feature on, and which."""
    # Without `dev` among the edges, Cargo leaves out what only tests ask for.
    tree = subprocess.run(
        ["cargo", "tree", "--locked", "--package", program, "--target", "all",
         "--edges", "normal,build", "--prefix", "none", "--format", "{p}|{f}"],
        cwd=folder, check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout
    names, found = set(), set()
    for line in tree.splitlines():
        package, features = line.removesuffix(" (*)").rsplit("|", 1)
        name = package.split()[0]
        names.add(name)
        found |= {f"{name}/{feature}" for feature in features.split(",")
                  if feature == "trial" or feature.endswith("-trial")}
    if program not in names:
        raise SystemExit(f"Cargo did not say what {program} is built from.")
    return sorted(found)


def main(args):
    if len(args) != 1 or args[0] not in FOLDERS:
        raise SystemExit(f"Use: shipped.py {' | '.join(FOLDERS)}")
    program = args[0]
    found = switches(program, FOLDERS[program])
    if found:
        raise SystemExit(f"{program} would ship with {', '.join(found)}. "
                         "Only dev-dependencies may ask for a trial feature.")
    print(f"{program} ships without a switch for tests.")


if __name__ == "__main__":
    main(sys.argv[1:])
