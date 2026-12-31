"""Choose window trials by name. Nothing here opens a window."""
import ast
import io
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from window import voice_trials

SCRIPT = Path(__file__).resolve().parent / "window/trials.py"


class TrialsTests(unittest.TestCase):
    def test_a_timed_out_trial_prints_its_progress_and_still_fails(self):
        run = subprocess.run

        def slow_trial(command, **options):
            options["timeout"] = 1
            script = "import time; print('Opening a project', flush=True); time.sleep(30)"
            return run([sys.executable, "-c", script], **options)

        with tempfile.TemporaryDirectory() as folder, patch("subprocess.run", slow_trial), \
                patch("sys.stdout", io.TextIOWrapper(io.BytesIO())) as output:
            with self.assertRaises(subprocess.TimeoutExpired):
                voice_trials.main(Path(folder))
            self.assertEqual(output.buffer.getvalue().splitlines(), [b"Opening a project"])

    @unittest.skipUnless(os.name == "posix", "Windows has no startup files for its shell")
    def test_every_shell_of_a_trial_gets_a_short_prompt(self):
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            (home / ".zshrc").write_text("PS1='shoal> '\n")
            voice_trials.run_trial([sys.executable, "-c", ""], cwd=home, timeout=30,
                                   env=dict(os.environ, AXIO_DIR=folder))
            # A trial that writes its own keeps it.
            self.assertEqual((home / ".zshrc").read_text(), "PS1='shoal> '\n")
            env = {"HOME": folder, "PS1": "p" * 80}
            said = subprocess.run(["/bin/bash", "--login", "-i", "-c", 'printf %s "$PS1"'], env=env,
                                  stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=30)
            self.assertEqual(said.stdout, "reef> ")

    def run_script(self, *args, script=SCRIPT):
        env = {k: v for k, v in os.environ.items() if not k.startswith(("AXIO_", "CARGO_"))}
        return subprocess.run([sys.executable, "-B", str(script), *args], env=env,
                              stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=30)

    def names(self, *args):
        run = self.run_script("--list", *args)
        self.assertEqual(run.returncode, 0, run.stderr)
        return run.stdout.split()

    def test_the_names_are_listed_without_a_built_app(self):
        names = self.names()
        self.assertEqual(len(names), len(set(names)))
        for name in names:
            self.assertRegex(name, r"\A[a-z]+(-[a-z]+)*\Z")
        self.assertLess({"agents", "history", "navigation"}, set(names))
        # These need a stand-in that is a shell script.
        self.assertEqual({"sign-in", "pull-requests"} <= set(names), os.name == "posix")

    def test_chosen_trials_keep_the_order_of_a_full_run(self):
        self.assertEqual(self.names("history", "agents", "history"), ["agents", "history"])

    def test_a_name_without_a_trial_fails_before_anything_starts(self):
        for args in (("--list", "agents", "agent"), ("agents", "agent")):
            with self.subTest(args=args), tempfile.TemporaryDirectory() as scratch:
                run = self.run_script(*args if args[0] == "--list" else (scratch, *args))
                self.assertNotEqual(run.returncode, 0)
                self.assertEqual(run.stdout, "")
                self.assertIn("There is no trial `agent`", run.stderr)
                self.assertIn("agents", run.stderr.split("Choose from", 1)[1])
                self.assertEqual(os.listdir(scratch), [])

    def test_a_new_file_adds_a_trial_without_changing_the_runner(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for path in SCRIPT.parent.glob("*.py"):
                shutil.copy2(path, root)
            trials = root / "trials"
            trials.mkdir()
            for path in SCRIPT.with_suffix("").glob("*.py"):
                shutil.copy2(path, trials)
            (trials / "catch_a_wave.py").write_text("def run(ctx): raise AssertionError\n")
            result = self.run_script("--list", "catch-a-wave", script=root / SCRIPT.name)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, "catch-a-wave\n")

    def drive(self, *endings):
        """Runs made-up trials that end in these ways. Gives the run and the names that started."""
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            shutil.copy2(SCRIPT, root)
            trials = root / "trials"
            trials.mkdir()
            (trials / "__init__.py").write_text("class Scratch:\n    def __init__(self, root): self.root = root\n")
            for order, (name, ending) in enumerate(zip("abcdef", endings)):
                (trials / f"{name}.py").write_text(
                    f"import os, signal, subprocess, sys\nORDER = {order}\ndef run(ctx):\n"
                    f"    with (ctx.root / 'started').open('a') as file: file.write('{name}')\n    {ending}\n")
            run = self.run_script(str(root), script=root / SCRIPT.name)
            return run, (root / "started").read_text()

    def test_the_other_trials_run_after_a_failure_and_the_whole_run_fails(self):
        for how, ending in {"exit": "sys.exit('no wave')", "exit without a reason": "sys.exit()",
                            "exit as if all was well": "sys.exit(0)", "exception": "raise ValueError('no wave')",
                            "time": "subprocess.run([sys.executable, '-c', 'import time; time.sleep(30)'], timeout=0.1)",
                            }.items():
            for place in range(3):
                with self.subTest(how=how, place=place):
                    run, started = self.drive(*(ending if n == place else "pass" for n in range(3)))
                    self.assertEqual((run.returncode, started), (1, "abc"), run.stderr)
                    self.assertIn(f"Failed: {'abc'[place]}.", run.stderr.splitlines()[-1])
                    self.assertEqual("no wave" in run.stderr, "no wave" in ending)

    def test_a_run_without_a_failure_passes(self):
        run, started = self.drive("pass", "pass")
        self.assertEqual((run.returncode, started, run.stderr), (0, "ab", ""))

    def test_the_end_names_the_first_failure_first_and_says_what_it_can_mean(self):
        run, started = self.drive("pass", "sys.exit('no wave')", "pass", "raise ValueError")
        self.assertEqual((run.returncode, started), (1, "abcd"))
        self.assertEqual(run.stderr.splitlines()[-1],
                         "Failed: b, d. The trials share folders, so what failed after b can be a result of that.")

    def test_a_run_ends_after_three_failures(self):
        run, started = self.drive("sys.exit('1')", "pass", "sys.exit('2')", "sys.exit('3')", "pass", "pass")
        self.assertEqual((run.returncode, started), (1, "abcd"))
        self.assertIn("Failed: a, c, d.", run.stderr.splitlines()[-1])
        self.assertIn("Not started after 3 failures: e, f.", run.stderr.splitlines()[-1])
        # Nothing is left out if the third is the last one.
        run, started = self.drive("sys.exit('1')", "sys.exit('2')", "sys.exit('3')")
        self.assertEqual((run.returncode, started), (1, "abc"))
        self.assertNotIn("Not started", run.stderr)

    def test_an_interruption_ends_the_run_at_once(self):
        for how in ("raise KeyboardInterrupt", "os.kill(os.getpid(), signal.SIGTERM); __import__('time').sleep(30)"):
            with self.subTest(how=how):
                run, started = self.drive("pass", how, "pass")
                self.assertNotEqual(run.returncode, 0)
                self.assertEqual(started, "ab")

    def test_the_platform_trials_are_selected_on_the_right_systems(self):
        names = self.names()
        for name in ("sign-in", "worktree-setup", "pull-requests"):
            self.assertEqual(name in names, os.name == "posix")
        self.assertIn("tables", names)
        self.assertEqual("traces" in names, sys.platform == "linux")

    def test_no_file_hides_its_trial(self):
        # The runner leaves out some names and folders, and what a flag says.
        trials = SCRIPT.with_suffix("")
        flags = {}
        for path in trials.rglob("*.py"):
            name = path.relative_to(trials).as_posix()
            if name != "__init__.py":
                self.assertRegex(name, r"\A[a-z]+(_[a-z]+)*\.py\Z")
            for flag in re.findall(r"\b[A-Z]+_ONLY\b", path.read_text(encoding="utf-8")):
                flags.setdefault(flag, set()).add(name)
        self.assertEqual(flags, {"UNIX_ONLY": {"agent_choice.py", "pull_requests.py", "sign_in.py", "worktree_setup.py"},
                                 "LINUX_ONLY": {"traces.py"}})

    def test_every_trial_the_app_knows_belongs_to_a_name(self):
        # No option should start the app at import time or outside a named trial.
        paths = list(SCRIPT.with_suffix("").glob("*.py"))
        self.assertTrue(paths)
        visible = set()
        for path in [SCRIPT, *paths]:
            tree = ast.parse(path.read_text(encoding="utf-8"))
            runs = []
            for item in tree.body:
                if path != SCRIPT and isinstance(item, ast.FunctionDef):
                    if item.name == "run":
                        runs.append(item)
                    continue
                if path.stem == "__init__" and isinstance(item, ast.ClassDef):
                    # The two worktree trials share one fixture.
                    item.body = [method for method in item.body
                                 if not (isinstance(method, ast.FunctionDef)
                                         and method.name == "remove_worktrees")]
                for node in ast.walk(item):
                    if isinstance(node, ast.Constant) and isinstance(node.value, str):
                        self.assertNotIn("--test-", node.value, path)
            if path != SCRIPT and not path.stem.startswith("_"):
                self.assertEqual(len(runs), 1, path)
                visible.add(path.stem.replace("_", "-"))
        self.assertLessEqual(set(self.names()), visible)


if __name__ == "__main__":
    unittest.main()
