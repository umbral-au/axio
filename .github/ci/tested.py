"""Whether a run on `main` has already tested this commit completely.

The daily run asks GitHub this first and leaves out such a commit. Completely
means that one run has every job below and each passed, also the three on a
Mac and, except after a merge, the gate. A job that was cancelled, skipped or
is missing tested nothing. Without a clear answer everything runs.
"""

import json
import os
import subprocess

# The jobs that run after a merge. A test compares them with the workflows.
JOBS = (
    "check (ubuntu-latest)", "check (windows-latest)", "check (macos-latest)",
    "desktop / tests (ubuntu-latest)", "desktop / tests (windows-latest)",
    "desktop / window (ubuntu-latest)", "desktop / window (windows-latest)",
    "desktop / voice (ubuntu-latest)", "desktop / voice (windows-latest)", "desktop / verdict",
    "desktop-mac / tests (macos-latest)", "desktop-mac / window (macos-latest)", "desktop-mac / verdict",
)


def ask(path):
    done = subprocess.run(["gh", "api", path], check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          text=True, encoding="utf-8", timeout=60)
    return json.loads(done.stdout)


def complete(jobs, event):
    """Whether each expected job passed, and no other one did anything but pass or be skipped."""
    # The gate leaves out only the run after a merge.
    expected = JOBS if event == "push" else (*JOBS, "gate")
    passed = {job["name"] for job in jobs if job["conclusion"] == "success"}
    return passed.issuperset(expected) and all(
        job["conclusion"] == "success" or job["conclusion"] == "skipped" and job["name"] not in expected
        for job in jobs)


def earlier(repository, sha):
    """The address of a run on `main` that tested this commit completely, or None."""
    runs = ask(f"repos/{repository}/actions/workflows/ci.yml/runs?branch=main&head_sha={sha}&per_page=100")
    for run in runs["workflow_runs"]:
        # A pull request's branch can have this name too, and tests another tree.
        if (run["head_sha"], run["head_branch"], run["status"], run["conclusion"]) != (
                sha, "main", "completed", "success") or run["event"] not in ("push", "schedule", "workflow_dispatch"):
            continue
        # A repeated run lists the jobs that passed before again.
        found = ask(f"repos/{repository}/actions/runs/{run['id']}/attempts/{run['run_attempt']}/jobs?per_page=100")
        if found["total_count"] != len(found["jobs"]):
            raise ValueError(f"GitHub did not list every job of run {run['id']}.")
        if complete(found["jobs"], run["event"]):
            return run["html_url"]
    return None


def main(env):
    try:
        run = earlier(env["GITHUB_REPOSITORY"], env["GITHUB_SHA"])
    except Exception as error:
        reason = " ".join(f"{error} {getattr(error, 'stderr', None) or ''}".split())
        print(f"::warning title=Everything runs::GitHub did not say whether this commit was tested. {reason}")
        return
    if not run:
        print("No run on main has tested this commit completely, so everything runs.")
        return
    summary = f"### Tested already\n\n[A run on main]({run}) passed every check of this commit, so this one runs none.\n"
    print(summary)
    with open(env["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as file:
        file.write(summary)
    with open(env["GITHUB_OUTPUT"], "a", encoding="utf-8") as file:
        file.write("tested=true\n")


if __name__ == "__main__":
    main(os.environ)
