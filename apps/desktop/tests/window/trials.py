"""Drive the app and its engine in a real window, for `check.sh --window`.

Add trials/name.py with a run(ctx) function. Use underscores for hyphens.
Each trial checks its own completion messages and remaining files.
"""
from importlib import import_module
import os
from pathlib import Path
import sys
import traceback

from trials import Scratch


def discover():
    modules = []
    for path in sorted(Path(__file__).with_suffix("").glob("[!_]*.py")):
        module = import_module(f"trials.{path.stem}")
        if getattr(module, "UNIX_ONLY", False) and os.name != "posix":
            continue
        if getattr(module, "LINUX_ONLY", False) and sys.platform != "linux":
            continue
        modules.append((getattr(module, "ORDER", sys.maxsize), path.stem.replace("_", "-"), module.run))
    # Keep the order of the existing full run and list new trials by name.
    trials = {}
    for _, name, run in sorted(modules, key=lambda row: row[:2]):
        if name in trials:
            sys.exit(f"Duplicate window trial `{name}`.")
        trials[name] = run
    if not trials:
        sys.exit("No window trials found.")
    return trials


TRIALS = discover()
# Each failure can take minutes until it times out, and the job on GitHub has a limit.
MOST = 3


def chosen(names):
    """The trials with these names, or all of them, in the order of a full run."""
    for name in names:
        if name not in TRIALS:
            sys.exit(f"There is no trial `{name}` on this system. Choose from: {', '.join(TRIALS)}.")
    return [name for name in TRIALS if not names or name in names]


def drive(names, ctx):
    """Goes on after a failure, so that one run shows what else is broken."""
    failed = []
    for place, name in enumerate(names, 1):
        try:
            TRIALS[name](ctx)
        # An interruption is neither, so it still ends the run at once.
        except (Exception, SystemExit):
            traceback.print_exc()
            failed.append(name)
            if len(failed) == MOST:
                break
    if not failed:
        return
    said = f"Failed: {', '.join(failed)}."
    if len(failed) > 1:
        said += f" The trials share folders, so what failed after {failed[0]} can be a result of that."
    if names[place:]:
        said += f" Not started after {MOST} failures: {', '.join(names[place:])}."
    sys.exit(said)


if __name__ == "__main__":
    if sys.argv[1] == "--list":
        print("\n".join(chosen(sys.argv[2:])))
        sys.exit()
    names = chosen(sys.argv[2:])
    drive(names, Scratch(Path(sys.argv[1]).resolve()))
