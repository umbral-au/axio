"""Choose window trials by name. Nothing here opens a window."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parent / "window/trials.py"


class TrialsTests(unittest.TestCase):
    def run_script(self, *args):
        env = {k: v for k, v in os.environ.items() if not k.startswith(("AXIO_", "CARGO_"))}
        return subprocess.run([sys.executable, "-B", str(SCRIPT), *args], env=env,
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

    def test_every_trial_the_app_knows_belongs_to_a_name(self):
        text = SCRIPT.read_text(encoding="utf-8")
        parts = re.split(r'(?m)^@trial\(', text)
        shared, last = parts[0], parts[-1].split("\nif __name__", 1)
        self.assertEqual(len(last), 2)
        # Whatever starts the app outside a trial would run for every name.
        self.assertNotIn('"--test-', shared + last[1])
        self.assertEqual(len(parts) - 1, text.count("\n@trial("))


if __name__ == "__main__":
    unittest.main()
