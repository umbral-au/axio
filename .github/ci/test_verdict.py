import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path

import verdict


class VerdictTests(unittest.TestCase):
    def judge(self, expected, **results):
        """The output for these job results, or the reasons for a red verdict."""
        needs = {name.replace("_", "-"): dict(result=result, outputs={})
                 for name, result in results.items()}
        with tempfile.TemporaryDirectory() as home:
            output = Path(home) / "output"
            env = dict(NEEDS=json.dumps(needs), EXPECTED=expected, GITHUB_OUTPUT=str(output))
            printed = io.StringIO()
            with contextlib.redirect_stdout(printed):
                try:
                    verdict.main(env)
                except SystemExit as error:
                    self.assertFalse(output.exists(), "A red verdict must not hand out a result.")
                    self.assertTrue(error.code)
                    return str(error.code)
            return output.read_text()

    def test_every_expected_job_passed(self):
        self.assertEqual(self.judge("tests window", tests="success", window="success"),
                         "verdict=passed\n")

    def test_a_job_that_was_not_asked_for_may_be_skipped(self):
        self.assertEqual(self.judge(" tests  ", tests="success", mac_tests="skipped"),
                         "verdict=passed\n")

    def test_an_expected_job_that_did_not_pass_is_red(self):
        for result in ("failure", "cancelled", "skipped", "", "neutral"):
            with self.subTest(result=result):
                self.assertIn("window", self.judge("tests window", tests="success", window=result))

    def test_a_missing_job_is_red(self):
        self.assertIn("window: missing", self.judge("tests window", tests="success"))

    def test_an_unexpected_fault_is_red(self):
        for result in ("failure", "cancelled"):
            with self.subTest(result=result):
                self.assertIn("mac-tests", self.judge("tests", tests="success", mac_tests=result))

    def test_every_fault_is_named(self):
        found = self.judge("tests window", tests="failure", window="cancelled")
        self.assertIn("tests: failure", found)
        self.assertIn("window: cancelled", found)

    def test_asking_for_nothing_is_red(self):
        for expected in ("", "  "):
            self.assertIn("No job", self.judge(expected, tests="skipped"))

    def test_unreadable_results_are_red(self):
        for env in ({}, dict(NEEDS="", EXPECTED="tests"), dict(NEEDS="[]", EXPECTED="tests")):
            with self.subTest(env=env), self.assertRaises(Exception):
                verdict.main(env)


if __name__ == "__main__":
    unittest.main()
