"""The one check that a pull request needs, whatever it changes.

It runs even if nothing else did and compares what became of each job
with what `changes.py` asked for. GitHub counts a skipped job as passed.
Here a job may be skipped only if classify answered that the change does
not need it. Without a clear answer the gate is red.

It judges Linux, and Windows where the change needs it. A Mac can be hard
to get, so the gate only says which of its checks somebody has to read
before the merge, and which to run on a Mac of their own because this run
leaves them out.
"""

import json
import os

import verdict
from changes import ANSWERS

# Each job in ci.yml that the gate waits for, and the answers that together ask
# for it. The verdict of Desktop's own jobs says whether those on Windows ran.
JOBS = {"linux": (), "windows": ("engine", "windows"), "desktop": ("desktop",)}
# The tests on a Mac that belong to each answer, and the script that runs them
# on somebody's own.
MACS = {"engine": "check (macos-latest)", "desktop": "desktop-mac / tests (macos-latest)"}
BY_HAND = {"engine": "scripts/check.sh", "desktop": "apps/desktop/check.sh"}
WINDOW = "desktop-mac / window (macos-latest)"


def faults(needs, event):
    """Why this run is not a pass, one line for each reason."""
    classify = needs.get("classify", {})
    answers = {}
    found = []
    # Nothing is classified after a merge, daily and by hand. Everything runs.
    if event == "pull_request":
        if classify.get("result") == "success":
            answers = classify["outputs"]
            found = [f"classify: no answer about {name}" for name in ANSWERS
                     if answers.get(name) not in ("true", "false")]
        else:
            found = [f"classify: {classify.get('result') or 'missing'}"]
    expected = [job for job, asks in JOBS.items()
                if all(answers.get(answer) != "false" for answer in asks)]
    # `tested` only asks whether the daily run has anything to do.
    jobs = {name: job for name, job in needs.items() if name not in ("classify", "tested")}
    found += verdict.faults(jobs, expected)
    # It calls desktop.yml, which hands out a verdict of its own.
    desktop = jobs.get("desktop", {})
    if desktop.get("result") == "success" and desktop["outputs"].get("verdict") != "passed":
        found.append("desktop: no verdict")
    return found


def mac_notice(answers):
    """What somebody has to read or run before the merge."""
    asked = [name for name in MACS if answers.get(name) == "true"]
    read = [WINDOW] if "desktop" in asked else []
    if answers.get("mac_tests") != "false":
        read += [MACS[name] for name in asked]
        return (f"The gate does not wait for it. Before the merge, read {' and '.join(read)}, "
                "or the same checks run on another Mac at the same commit.")
    run = " and ".join(f"./{BY_HAND[name]}" for name in asked)
    return (f"Its tests on a Mac run after the merge, not here. Before it, run {run} on a Mac at "
            "this commit and say so in the pull request, or add the label `full`."
            + "".join(f" Read {check} too. The gate does not wait for it." for check in read))


def main(env):
    needs = json.loads(env["NEEDS"])
    answers = needs.get("classify", {}).get("outputs", {})
    if answers.get("mac") == "true":
        print(f"::notice title=This change needs a Mac::{mac_notice(answers)}")
    verdict.stop_if(faults(needs, env["GITHUB_EVENT_NAME"]))
    for name, job in needs.items():
        if name == "tested":
            continue
        print(f"{name}: {'after the merge' if job['result'] == 'skipped' else 'passed'}")


if __name__ == "__main__":
    main(os.environ)
