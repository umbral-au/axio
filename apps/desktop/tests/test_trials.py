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
