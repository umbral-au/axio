"""Checks that side_by_side.py is red whenever a test failed or didn't run."""
import contextlib
import io
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import side_by_side

SCRIPT = Path(side_by_side.__file__)
GREEN = """
import unittest

class First(unittest.TestCase):
    def test_one(self):
        pass

    def test_two(self):
        pass

class Second(unittest.TestCase):
    def test_three(self):
        print("said by a green class")
"""


class SideBySide(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.folder = Path(scratch.name)
        self.write("test_green.py", GREEN)

    def write(self, name, text):
        (self.folder / name).write_text(text, encoding="utf-8")

    def ran(self, red):
        done = subprocess.run([sys.executable, "-B", SCRIPT, self.folder], text=True,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.assertEqual(done.returncode, 1 if red else 0, done.stdout)
        # A fault in one class never hides the others.
        self.assertIn("test_green.First", done.stdout)
        self.assertIn("test_green.Second", done.stdout)
        return done.stdout

    def broken(self, body, start=""):
        self.write("test_broken.py", f"import os, sys, unittest\n{start}\n"
                   f"class Broken(unittest.TestCase):\n    def test_it(self):\n        {body}\n"
                   "    def test_more(self):\n        pass\n")
        return self.ran(red=True)

    def test_green_classes_are_counted_and_say_nothing(self):
        said = self.ran(red=False)
        self.assertIn("3 of 3 tests ran, in 2 classes", said)
        self.assertNotIn("said by a green class", said)

    def test_a_failing_test_is_red_and_shown_whole(self):
        said = self.broken("print('\\n'.join(f'line {n}' for n in range(5000))); self.fail('why')")
        self.assertIn("line 0\n", said)
        self.assertIn("line 4999\n", said)
        self.assertIn("AssertionError: why", said)
        # What it printed comes before why it failed, as it happened.
        self.assertLess(said.index("line 4999\n"), said.index("FAIL: test_it"))
        self.assertIn("Red: test_broken.Broken", said)
        self.assertNotIn("Red: test_green", said)

    def test_a_crash_is_red(self):
        self.assertIn("Red: test_broken.Broken", self.broken("os.abort()"))

    def test_an_early_end_is_red_even_when_it_says_all_went_well(self):
        said = self.broken("print('partway', flush=True); os._exit(0)")
        self.assertIn("Red: test_broken.Broken, which ran 0 of 2 tests", said)
        self.assertIn("partway", said)

    def test_a_class_that_runs_fewer_tests_than_were_found_is_red(self):
        # Its second process finds one test where the first found two.
        said = self.broken("pass", "seen = os.path.exists(__file__ + '.seen')\n"
                           "open(__file__ + '.seen', 'w').close()\n"
                           "def load_tests(loader, tests, pattern):\n"
                           "    tests = list(loader.loadTestsFromTestCase(Broken))\n"
                           "    return unittest.TestSuite(tests[:1] if seen else tests)")
        self.assertIn("Red: test_broken.Broken, which ran 1 of 2 tests", said)
        self.assertIn("4 of 5 tests ran", said)

    def test_a_class_that_runs_no_test_is_red(self):
        said = self.broken("pass", "seen = os.path.exists(__file__ + '.seen')\n"
                           "open(__file__ + '.seen', 'w').close()\n"
                           "def load_tests(loader, tests, pattern):\n"
                           "    return unittest.TestSuite() if seen else "
                           "loader.loadTestsFromTestCase(Broken)")
        self.assertIn("Red: test_broken.Broken, which ran 0 of 2 tests", said)

    def test_a_module_that_cannot_be_imported_is_red(self):
        said = self.broken("pass", "import no_such_module")
        self.assertIn("No module named 'no_such_module'", said)
        self.assertIn("3 of 4 tests ran, in 3 classes, 1 red", said)

    def test_a_module_that_skips_itself_is_red(self):
        said = self.broken("pass", "raise unittest.SkipTest('not here')")
        self.assertIn("3 of 4 tests ran, in 3 classes, 1 red", said)

    def test_finding_no_test_is_red(self):
        (self.folder / "test_green.py").unlink()
        done = subprocess.run([sys.executable, "-B", SCRIPT, self.folder],
                              capture_output=True, text=True)
        self.assertEqual(done.returncode, 1)
        self.assertIn("0 of 0 tests ran", done.stdout)

    def test_the_longest_class_comes_first(self):
        self.write("test_slow.py", "import time, unittest\nclass Slow(unittest.TestCase):\n"
                   "    def test_it(self):\n        time.sleep(2)\n")
        said = self.ran(red=False)
        self.assertLess(said.index("test_slow.Slow"), said.index("test_green."))

    def test_at_most_four_run_at_once_and_no_more_than_there_are_processors(self):
        for processors, expected in ((1, 1), (3, 3), (4, 4), (18, 4), (None, 1)):
            with self.subTest(processors=processors), \
                    patch.object(side_by_side.os, "cpu_count", lambda: processors), \
                    patch.object(side_by_side, "ThreadPoolExecutor",
                                 wraps=side_by_side.ThreadPoolExecutor) as pool, \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertFalse(side_by_side.main(self.folder))
                pool.assert_called_once_with(expected)


if __name__ == "__main__":
    unittest.main()
