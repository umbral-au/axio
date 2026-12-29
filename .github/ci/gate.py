"""The one check that a pull request needs, whatever it changes.

It runs even if nothing else did and compares what became of each job
with what `changes.py` asked for. GitHub counts a skipped job as passed.
Here a job may be skipped only if classify answered that the change does
not need it. Without a clear answer the gate is red.
"""

import json
import os

import verdict

# Each job in ci.yml, and the answers that must all be yes for it to run.
JOBS = {
    "linux": (),
    "windows": ("engine",),
    "macos": ("engine", "mac"),
    "desktop": ("desktop",),
    "desktop-mac": ("desktop", "mac"),
}
ANSWERS = ("engine", "desktop", "mac")
# These call desktop.yml, which hands out a verdict of its own.
CALLS = ("desktop", "desktop-mac")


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
    expected = [job for job, wanted in JOBS.items()
                if all(answers.get(name) != "false" for name in wanted)]
    jobs = {name: job for name, job in needs.items() if name != "classify"}
    found += verdict.faults(jobs, expected)
    found += [f"{name}: no verdict" for name in CALLS
              if jobs.get(name, {}).get("result") == "success"
              and jobs[name]["outputs"].get("verdict") != "passed"]
    return found


def main(env):
    needs = json.loads(env["NEEDS"])
    verdict.stop_if(faults(needs, env["GITHUB_EVENT_NAME"]))
    for name, job in needs.items():
        print(f"{name}: {'not needed' if job['result'] == 'skipped' else 'passed'}")


if __name__ == "__main__":
    main(os.environ)
