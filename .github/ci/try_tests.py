"""Run chosen tests again and again on this system, for try.yml.

A person names them when they start that workflow by hand. `check` refuses
a request before anything is built. `build` builds only what the tests need
and fails if a name matches none of them. `run` repeats them and `report`
says what ran. A name works as in Cargo: every test that contains it runs.
A window trial goes by its whole name.
"""

import json
import os
import re
import subprocess
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path

from changes import LISTED, append, cell

ROOT = Path(__file__).resolve().parents[2]
DESKTOP = ROOT / "apps/desktop"
WINDOW = DESKTOP / "tests/window/trials.py"
PARTS = ("engine", "desktop", "window")
MOST = 20
# The same calls as in the checks. `--tests` leaves out the examples in the
# documentation, which would be compiled again in every round.
TESTS = {
    "engine": ["cargo", "test", "--no-fail-fast", "--locked", "--workspace", "--tests"],
    "desktop": ["cargo", "test", "--no-fail-fast", "--locked", "--offline", "--workspace",
                "--tests"],
}
# Desktop's checks also run the tests that need a built engine, and leave out
# only the one that needs a speech model.
CHOICE = {"engine": [],
          "desktop": ["--include-ignored", "--skip", "a_short_hold_without_speech_gives_no_words"]}
# Where the tests of each part are written.
SOURCES = {"engine": ("apps/cli", "apps/tui", "crates"), "desktop": ("apps/desktop/src", "apps/desktop/dictation")}
ENGINE_BUILD = {"CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_DEV_INCREMENTAL": "false"}


def programs(target):
    """Build the app that drives itself, and the engine that it starts."""
    return (["cargo", "build", "--locked", "--offline", "--features", "window-trial"],
            ["cargo", "build", "--locked", "--offline", "--target-dir", str(target / "engine"),
             "-p", "axio"])


def request(env):
    """What the person asked for. What they typed is never printed, only its place."""
    part = env["TRY_PART"]
    if part not in PARTS:
        raise SystemExit(f"The part is one of {', '.join(PARTS)}.")
    if not re.fullmatch(r"[0-9]{1,2}", env["TRY_TIMES"]) or not 1 <= int(env["TRY_TIMES"]) <= MOST:
        raise SystemExit(f"Repeat the tests 1 to {MOST} times.")
    names = env["TRY_NAMES"].split()
    if not names:
        raise SystemExit("Name at least one test.")
    form, letters = ((r"[a-z]+(-[a-z]+)*", "small letters and single hyphens") if part == "window"
                     else (r"[A-Za-z0-9_][A-Za-z0-9_:]*", "letters, digits, `_` and `:`"))
    for place, name in enumerate(names, 1):
        if not re.fullmatch(form, name):
            raise SystemExit(f"Name {place} cannot be one: it may have only {letters}. "
                             "Separate names with spaces.")
    return dict(part=part, names=names, times=int(env["TRY_TIMES"]),
                go_on=env["TRY_GO_ON"] == "true")


def load(env):
    path = Path(env["RUNNER_TEMP"]) / "try-tests.json"
    return json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}


def save(env, state):
    path = Path(env["RUNNER_TEMP"]) / "try-tests.json"
    path.write_text(json.dumps(state), encoding="utf-8")


def target(env):
    return Path(env["CARGO_TARGET_DIR"]).resolve()


def call(command, cwd, env):
    print("$", " ".join(command), flush=True)
    status = subprocess.run(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL).returncode
    if status:
        raise SystemExit(f"This failed with exit code {status}: {' '.join(command)}")


def listed(part, names, env, *more):
    """The tests of all programs that these names match."""
    folder = DESKTOP if part == "desktop" else ROOT
    run = subprocess.run([*TESTS[part], "--", "--list", "--format", "terse", *more, *names],
                         cwd=folder, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                         encoding="utf-8")
    if run.returncode:
        raise SystemExit("The built tests could not be listed.")
    return re.findall(r"(?m)^(\S+): test$", run.stdout)


def mistyped(part, names):
    """The names with a part that no source and no path has, so no test can match."""
    files = [path for folder in SOURCES[part] for path in (ROOT / folder).rglob("*.rs")]
    code = "\n".join(f"{path.relative_to(ROOT)}\n{path.read_text(encoding='utf-8')}" for path in files)
    return [name for name in names if any(word not in code for word in name.split("::"))]


def check(env):
    save(env, {})
    asked = request(env)
    if asked["part"] == "window":
        # The script knows its trials and says which there are.
        run = subprocess.run([sys.executable, "-B", str(WINDOW), "--list", *asked["names"]],
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
        if run.returncode:
            raise SystemExit("Nothing was built.")
    elif wrong := mistyped(asked["part"], asked["names"]):
        raise SystemExit(f"Nothing in the code is called `{wrong[0]}`.")
    save(env, dict(started=time.time(), parts=[], tests=[], rounds=[]))


def build(env):
    asked, state = request(env), load(env)
    part, names = asked["part"], asked["names"]
    before = time.time()
    state["parts"].append(["Packages and download", before - state["started"]])

    def finish(what):
        nonlocal before
        state["parts"].append([what, time.time() - before])
        before = time.time()

    app, engine = programs(target(env)) if part != "engine" else (None, None)
    if part == "window":
        call(app, DESKTOP, env)
        finish("Build the app")
        call(engine, ROOT, env | ENGINE_BUILD)
        finish("Build the engine")
        state["tests"] = names
    else:
        call([*TESTS[part][:2], "--no-run", *TESTS[part][3:]], ROOT if part == "engine" else DESKTOP, env)
        finish("Build the tests")
        # `--skip` and its test, without the choice about ignored ones.
        skip = CHOICE[part][1:]
        found = listed(part, names, env, *skip)
        ignored = listed(part, names, env, "--ignored", *skip)
        for name in names:
            if not any(name in test for test in found):
                raise SystemExit(f"No test has `{name}` in its name. A test of code that only "
                                 "another system or variant builds is not here.")
        if part == "engine":
            found = list((Counter(found) - Counter(ignored)).elements())
            for name in names:
                if not any(name in test for test in found):
                    raise SystemExit(f"The checks leave out every test with `{name}` in its name.")
        elif ignored:
            call(engine, ROOT, env | ENGINE_BUILD)
            finish("Build the engine")
            state["engine"] = True
        state["tests"] = found
        print(f"{len(found)} tests match.")
    save(env, state)


def follow(command, cwd, env):
    """Run it, show its output as it comes and keep it."""
    with subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as running:
        lines = []
        for line in running.stdout:
            sys.stdout.buffer.write(line)
            sys.stdout.flush()
            lines.append(line)
    return running.returncode, b"".join(lines).decode("utf-8", "replace")


def once(asked, state, env):
    """One round. Why it is not a pass, one line for each reason."""
    part, names, tests = asked["part"], asked["names"], state["tests"]
    # What a trial leaves at work can still hold its folder on Windows.
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True,
                                     dir=env["RUNNER_TEMP"] if part == "engine" else None) as own:
        if part == "window":
            screen = ["xvfb-run", "-a"] if sys.platform.startswith("linux") else []
            status, output = follow([*screen, sys.executable, "-B", str(WINDOW), own, *names],
                                    DESKTOP, env)
            if status:
                said = output.strip().splitlines() or [""]
                return [f"Exit code {status}: {cell(said[-1][:300])}"]
            return [] if "Window script completed." in output else ["No trial ran."]
        if part == "engine":
            env = env | dict(TMPDIR=own, TEMP=own, TMP=own)
        if state.get("engine"):
            suffix = ".exe" if os.name == "nt" else ""
            env = env | dict(AXIO_TEST_ENGINE=str(target(env) / f"engine/debug/axio{suffix}"))
        status, output = follow([*TESTS[part], "--", *CHOICE[part], *names],
                                DESKTOP if part == "desktop" else ROOT, env)
        failed = re.findall(r"\btest (\S+)(?: - should panic)? \.\.\. FAILED", output)
        faults = [f"`{name}` failed." for name in failed]
        passed = sum(map(int, re.findall(r"\btest result: \w+\. (\d+) passed", output)))
        if status and not failed:
            faults.append(f"Exit code {status}. The log says more.")
        elif passed + len(failed) != len(tests):
            faults.append(f"{passed + len(failed)} of {len(tests)} tests ran.")
        left = len(os.listdir(own))
        if part == "engine" and left:
            faults.append(f"The tests left {left} temporary entries behind.")
        return faults


def run(env):
    asked, state = request(env), load(env)
    for number in range(1, asked["times"] + 1):
        print(f"\n=== Round {number} of {asked['times']} ===", flush=True)
        # Noted before it starts, so that one that is cut off is named too.
        now = dict(seconds=None, faults=[])
        state["rounds"].append(now)
        save(env, state)
        before = time.time()
        now["faults"] = once(asked, state, env)
        now["seconds"] = time.time() - before
        save(env, state)
        print(f"=== Round {number}: {' '.join(now['faults']) or 'passed'} ===", flush=True)
        if now["faults"] and not asked["go_on"]:
            break
    red = [number for number, one in enumerate(state["rounds"], 1) if one["faults"]]
    if red:
        raise SystemExit(f"Red in round {', '.join(map(str, red))}.")


def spell(seconds):
    minutes, rest = divmod(round(seconds), 60)
    return f"{minutes} min {rest} s" if minutes else f"{rest} s"


def summary(state, asked):
    rounds = state.get("rounds")
    if not rounds:
        return ("### Nothing ran\n\nNo test was started. The step that failed says why.\n")
    faults = [["It did not finish."] if one["seconds"] is None else one["faults"] for one in rounds]
    red = sum(map(bool, faults))
    lines = [f"### {red} of {len(rounds)} rounds failed" if red
             else f"### {len(rounds)} of {len(rounds)} rounds passed", ""]
    if len(rounds) < asked["times"]:
        lines += [f"{asked['times'] - len(rounds)} more were not started.", ""]
    lines += ["This is no check of a change. `gate` never counts it.", "",
              "| Round | Result | Time |", "| --- | --- | --- |"]
    for number, (one, why) in enumerate(zip(rounds, faults), 1):
        took = "" if one["seconds"] is None else spell(one["seconds"])
        lines.append(f"| {number} | {'**Failed.** ' + ' '.join(why) if why else 'Passed'} | {took} |")
    lines += ["", "| Before the rounds | Time |", "| --- | --- |"]
    lines += [f"| {what} | {spell(seconds)} |" for what, seconds in state["parts"]]
    tests = state["tests"]
    lines += ["", f"What ran in each round ({asked['part']}, {len(tests)}):", ""]
    lines += [f"- {cell(name)}" for name in tests[:LISTED]]
    if len(tests) > LISTED:
        lines.append(f"- {len(tests) - LISTED} more")
    return "\n".join(lines) + "\n"


def report(env):
    state = load(env)
    text = summary(state, request(env) if state.get("rounds") else None)
    print(text)
    append(env, "GITHUB_STEP_SUMMARY", text)


def main():
    # The Windows console code page would mangle names in the job log.
    sys.stdout.reconfigure(encoding="utf-8")
    step = {"check": check, "build": build, "run": run, "report": report}.get(" ".join(sys.argv[1:]))
    if step is None:
        raise SystemExit("Usage: try_tests.py check|build|run|report")
    step(dict(os.environ))


if __name__ == "__main__":
    main()
