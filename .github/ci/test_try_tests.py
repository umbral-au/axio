"""Run try_tests.py with a stand-in for Cargo and for the window trials."""
import os
import re
import stat
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

import try_tests

ROOT = Path(__file__).resolve().parents[2]
# Knows three tests in two programs. The third is one that the checks ignore.
# Each line of $PLAN is what a round does.
CARGO = f"""#!{sys.executable}
import os, sys
from pathlib import Path
args = sys.argv[1:]
with open(os.environ["CALLS"], "a") as calls:
    calls.write(" ".join(args) + "\\n")
if "--no-run" in args or args[0] == "build":
    sys.exit(int(os.environ.get("BUILD_FAILS", 0)))
args = args[args.index("--") + 1:]
skipped = {{args[n + 1] for n, a in enumerate(args) if a == "--skip"}}
names = [a for a in args if not a.startswith("--") and a not in skipped | {{"terse"}}]
found = [(name, "ignored" in name) for name in ("files::reads", "files::ignored", "tests::reads")
         if not names or any(part in name for part in names)]
if "--list" in args:
    for name, ignored in found:
        if ignored or "--ignored" not in args:
            print(f"{{name}}: test")
    sys.exit()
plan = Path(os.environ["PLAN"])
now, *later = plan.read_text().splitlines() or [""]
plan.write_text("\\n".join(later))
if now == "leaves":
    Path(os.environ["TMPDIR"], "left").touch()
red = False
for name, ignored in found:
    for_real = not ignored or "--include-ignored" in args
    red |= now == name
    print(f"test {{name}} ... {{'FAILED' if now == name else 'ok' if for_real else 'ignored'}}")
    if now != "nothing":
        print(f"test result: ok. {{int(for_real and now != name)}} passed; 0 failed")
print("engine:", os.environ.get("AXIO_TEST_ENGINE"))
sys.exit(101 if red else 0)
"""
TRIALS = """
import os, sys
from pathlib import Path
if sys.argv[1] == "--list":
    sys.exit("There is no trial." if "agent" in sys.argv else 0)
with open(os.environ["CALLS"], "a") as calls:
    calls.write(f"trials {Path(sys.argv[1]).is_dir()} {sys.argv[2:]} {sys.stdin.read()!r}\\n")
if os.environ.get("TRIAL_FAILS"):
    sys.exit("The crash | came `too` late.")
if not os.environ.get("TRIAL_SILENT"):
    print("Window script completed.")
"""


@unittest.skipUnless(os.name == "posix", "requires a script that stands in for Cargo")
class TryTests(unittest.TestCase):
    def setUp(self):
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        self.home = Path(home.name)
        for path, text in (("tools/cargo", CARGO), ("tools/xvfb-run", '#!/bin/sh\nshift\nexec "$@"\n'),
                           ("repo/apps/desktop/tests/window/trials.py", TRIALS),
                           ("repo/crates/shore/src/files.rs", "fn reads() {} fn ignored() {} fn writes() {}"),
                           ("repo/apps/cli/src/main.rs", "mod tests {}"),
                           ("repo/apps/desktop/src/files.rs", "fn reads() {} fn ignored() {} fn writes() {}")):
            path = self.home / path
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
            path.chmod(path.stat().st_mode | stat.S_IXUSR)
        code = self.home / "repo/.github/ci"
        code.mkdir(parents=True)
        for name in ("try_tests.py", "changes.py", "sources.py"):
            (code / name).write_bytes((ROOT / ".github/ci" / name).read_bytes())
        (self.home / "temp").mkdir()

    def ask(self, part="engine", names="reads", times="1", go_on="false", plan=(), **extra):
        """Run every step as the workflow does. What failed, the log, the summary and the calls."""
        for name in ("calls", "summary"):
            (self.home / name).write_text("")
        (self.home / "plan").write_text("\n".join(plan))
        env = {k: v for k, v in os.environ.items() if not k.startswith(("AXIO_", "CARGO_", "GITHUB_"))}
        env.update(TRY_PART=part, TRY_NAMES=names, TRY_TIMES=times, TRY_GO_ON=go_on,
                   PATH=f"{self.home / 'tools'}{os.pathsep}{env['PATH']}",
                   RUNNER_TEMP=str(self.home / "temp"), CALLS=str(self.home / "calls"),
                   CARGO_TARGET_DIR=str(self.home / "target"), PLAN=str(self.home / "plan"),
                   GITHUB_STEP_SUMMARY=str(self.home / "summary"), **extra)
        failed, log = None, ""
        for step in ("check", "build", "run", "report"):
            if failed and step != "report":
                continue
            run = subprocess.run([sys.executable, "-B", str(self.home / "repo/.github/ci/try_tests.py"),
                                  step], env=env, input="typed", capture_output=True, text=True)
            log += run.stdout + run.stderr
            if run.returncode:
                self.assertNotEqual(step, "report", log)
                failed = step
        self.assertEqual([p.name for p in (self.home / "temp").iterdir() if p.is_dir()], [])
        return (failed, log, (self.home / "summary").read_text(),
                (self.home / "calls").read_text().splitlines())

    def test_a_request_is_refused_before_anything_is_built(self):
        for request, said in (
            (dict(names=""), "at least one"),
            (dict(names="  "), "at least one"),
            (dict(names="files $(touch${IFS}planted)"), "Name 2"),
            (dict(names="files;ls"), "Name 1"),
            (dict(names="--nocapture"), "Name 1"),
            (dict(names="files\n::error::planted"), "Name 2"),
            (dict(names="wéll"), "Name 1"),
            (dict(names="Agents", part="window"), "Name 1"),
            (dict(names="--list", part="window"), "Name 1"),
            (dict(names="agent", part="window"), "There is no trial"),
            (dict(times="0"), "1 to 20"),
            (dict(times="21"), "1 to 20"),
            (dict(times="1.5"), "1 to 20"),
            (dict(times="five"), "1 to 20"),
            (dict(part="everything"), "part"),
        ):
            with self.subTest(request=request):
                failed, log, summary, calls = self.ask(**request)
                self.assertEqual((failed, calls), ("check", []))
                self.assertIn(said, log)
                self.assertIn("Nothing ran", summary)
                # What a person typed is never shown back, where it could be a command.
                self.assertNotIn("planted", log + summary)

    def test_a_mistyped_name_is_red_before_the_build(self):
        # Every part of a name is in the code or is the name of a file.
        for part, names, wrong in (("engine", "files::reads files::raeds", "files::raeds"),
                                   ("engine", "flies::reads", "flies::reads"),
                                   ("desktop", "tests::reads", "tests::reads")):
            failed, log, summary, calls = self.ask(part, names)
            self.assertEqual((failed, calls), ("check", []))
            self.assertIn(f"Nothing in the code is called `{wrong}`", log)
            self.assertIn("Nothing ran", summary)

    def test_a_name_that_matches_no_test_is_red(self):
        for part in ("engine", "desktop"):
            failed, log, summary, calls = self.ask(part, "reads writes")
            self.assertEqual(failed, "build")
            self.assertIn("No test has `writes` in its name", log)
            self.assertIn("Nothing ran", summary)
            self.assertTrue(all("--no-run" in call or "--list" in call for call in calls))
        # The engine's checks leave these out, so here they would show nothing.
        failed, log, *_ = self.ask("engine", "files::ignored")
        self.assertEqual(failed, "build")
        self.assertIn("leave out", log)

    def test_every_round_runs_what_the_names_match(self):
        failed, log, summary, calls = self.ask(names="reads", times="3")
        self.assertIsNone(failed, log)
        rounds = [call for call in calls if "--no-run" not in call and "--list" not in call]
        self.assertEqual(rounds, ["test --no-fail-fast --locked --workspace --tests -- reads"] * 3)
        self.assertIn("3 of 3 rounds passed", summary)
        for name in ("files::reads", "tests::reads"):
            self.assertIn(f"`{name}`", summary)
        self.assertNotIn("files::ignored", summary)
        self.assertIn("Build", summary)
        self.assertIn("`gate`", summary)

    def test_it_stops_at_the_first_red_round_or_runs_them_all(self):
        plan = ("", "tests::reads", "", "files::reads")
        failed, _, summary, calls = self.ask(times="5", plan=plan)
        self.assertEqual(failed, "run")
        self.assertIn("1 of 2 rounds failed", summary)
        self.assertRegex(summary, r"\| 2 \| .*`tests::reads` failed")
        self.assertIn("3 more were not started", summary)
        failed, _, summary, _ = self.ask(times="5", go_on="true", plan=plan)
        self.assertEqual(failed, "run")
        self.assertIn("2 of 5 rounds failed", summary)
        self.assertRegex(summary, r"\| 4 \| .*`files::reads` failed")
        self.assertRegex(summary, r"\| 5 \| Passed")

    def test_a_round_without_tests_or_with_leftovers_is_red(self):
        for plan, said in (("nothing", "0 of 2 tests"), ("leaves", "1 temporary")):
            failed, _, summary, _ = self.ask(plan=(plan,))
            self.assertEqual(failed, "run")
            self.assertIn(said, summary)

    def test_desktop_builds_the_engine_only_for_tests_that_start_it(self):
        failed, log, _, calls = self.ask("desktop", "reads")
        self.assertIsNone(failed, log)
        self.assertFalse(any(call.startswith("build ") for call in calls))
        self.assertIn("engine: None", log)
        failed, log, summary, calls = self.ask("desktop", "files")
        self.assertIsNone(failed, log)
        engine, = [call for call in calls if call.startswith("build ")]
        folder = self.home.resolve() / "target/engine"
        self.assertEqual(engine, f"build --locked --offline --target-dir {folder} -p axio")
        self.assertRegex(log, rf"engine: {re.escape(str(folder))}/debug/axio")
        self.assertIn("`files::ignored`", summary)

    def test_window_trials_run_by_name_in_a_folder_of_their_own(self):
        failed, log, summary, calls = self.ask("window", "agents place", times="2")
        self.assertIsNone(failed, log)
        self.assertEqual([call for call in calls if call.startswith("trials")],
                         ["trials True ['agents', 'place'] ''"] * 2)
        self.assertIn("`agents`", summary)
        failed, _, summary, _ = self.ask("window", "agents", TRIAL_FAILS="1")
        self.assertEqual(failed, "run")
        self.assertRegex(summary, r"\| 1 \| .*The crash \\\| came `too` late\.")
        failed, _, summary, _ = self.ask("window", "agents", TRIAL_SILENT="1")
        self.assertEqual(failed, "run")
        self.assertIn("No trial ran", summary)

    def test_a_failed_build_starts_nothing(self):
        for part in try_tests.PARTS:
            failed, _, summary, calls = self.ask(part, "files", BUILD_FAILS="3")
            self.assertEqual((failed, len(calls)), ("build", 1))
            self.assertIn("Nothing ran", summary)

    def test_a_round_that_was_cut_off_is_named(self):
        state = dict(started=0, parts=[["Build", 61]], tests=["files::reads"],
                     rounds=[dict(seconds=4, faults=[]), dict(seconds=None, faults=[])])
        text = try_tests.summary(state, dict(part="engine", names=["files"], times=3, go_on=False))
        self.assertIn("1 of 2 rounds failed", text)
        self.assertRegex(text, r"\| 2 \| .*did not finish")
        self.assertIn("1 min 1 s", text)

    def test_the_sources_that_it_searches_for_names_exist(self):
        for part, folders in try_tests.SOURCES.items():
            for folder in folders:
                with self.subTest(part=part, folder=folder):
                    self.assertTrue(any((ROOT / folder).rglob("*.rs")))

    def test_it_searches_every_package_of_the_engine(self):
        with open(ROOT / "Cargo.toml", "rb") as manifest:
            members = tomllib.load(manifest)["workspace"]["members"]
        packages = [path for member in members for path in ROOT.glob(member)]
        self.assertGreater(len(packages), 5)
        folders = [ROOT / folder for folder in try_tests.SOURCES["engine"]]
        missed = [path.relative_to(ROOT).as_posix() for path in packages
                  if not any(path.is_relative_to(folder) for folder in folders)]
        self.assertEqual(missed, [], "Add these to SOURCES in try_tests.py.")

    def test_it_builds_and_runs_what_the_checks_do(self):
        check = (ROOT / "apps/desktop/check.sh").read_text(encoding="utf-8")
        # Desktop's tests are the checks' own, without the one for a real model.
        line = re.search(r"cargo test (--no-fail-fast .+--workspace) -- --include-ignored \\\n +"
                         r"--exact --skip (\S+)", check)
        shared, skipped = line.groups()
        self.assertEqual(" ".join(try_tests.TESTS["desktop"]), f"cargo test {shared} --tests")
        self.assertEqual(try_tests.CHOICE["desktop"], ["--include-ignored", "--skip", skipped])
        window = check.split("if [[ ${1:-} == --window ", 1)[1].split("\nfi\n", 1)[0]
        app, engine = [" ".join(command) for command in try_tests.programs(Path("$target"))]
        self.assertIn(f"        {app}\n", window)
        self.assertIn(engine.replace("$target/engine", '"$engine_target"'), window)
        for setting in try_tests.ENGINE_BUILD.items():
            self.assertIn("=".join(setting), window)
        verify = (ROOT / ".github/ci/verify.py").read_text(encoding="utf-8")
        listed = ", ".join(f'"{word}"' for word in try_tests.TESTS["engine"][:-1])
        self.assertIn(f"run([{listed}], env=env)", verify)


if __name__ == "__main__":
    unittest.main()
