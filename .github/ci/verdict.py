"""One verdict for a group of jobs that needs them all.

GitHub counts a skipped job as passed, and whoever calls a reusable
workflow sees only one combined result. So the group names the jobs it
expects in EXPECTED and passes what became of all of them in NEEDS. Only
when each expected job ran and passed is `verdict=passed` handed out.
"""

import json
import os


def faults(needs, expected):
    """Why these results are not a pass, one line for each job."""
    if not expected:
        return ["No job was asked for."]
    found = [f"{name}: missing" for name in expected if name not in needs]
    for name, job in needs.items():
        result = job["result"]
        if result != "success" and (name in expected or result != "skipped"):
            found.append(f"{name}: {result or 'no result'}")
    return found


def stop_if(found):
    if found:
        for fault in found:
            print(f"::error::{fault}")
        raise SystemExit("Not passed. " + ", ".join(found))


def main(env):
    stop_if(faults(json.loads(env["NEEDS"]), env["EXPECTED"].split()))
    with open(env["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write("verdict=passed\n")
    print("Every expected job passed.")


if __name__ == "__main__":
    main(os.environ)
