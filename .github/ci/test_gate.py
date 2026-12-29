import contextlib
import io
import json
import unittest

import gate

NOTHING = dict(engine="false", desktop="false", mac="false")
EVERYTHING = dict(engine="true", desktop="true", mac="true")
JOBS = ("linux", "windows", "macos", "desktop", "desktop-mac")


def results(answers, *ran, classify="success", **others):
    """What GitHub hands over when classify gave these answers and these jobs passed."""
    needs = dict(classify=dict(result=classify, outputs=answers))
    for name in JOBS:
        result = others.get(name.replace("-", "_"), "success" if name in ran else "skipped")
        handed = dict(verdict="passed") if "desktop" in name and result == "success" else {}
        needs[name] = dict(result=result, outputs=handed)
    return needs


class GateTests(unittest.TestCase):
    def judge(self, needs, event="pull_request"):
        """The reasons for a red gate, or an empty text."""
        with contextlib.redirect_stdout(io.StringIO()) as printed:
            try:
                gate.main(dict(NEEDS=json.dumps(needs), GITHUB_EVENT_NAME=event))
            except SystemExit as error:
                self.assertTrue(error.code)
                self.assertIn("::error::", printed.getvalue())
                return str(error.code)
        return ""

    def test_each_kind_of_change_passes_with_exactly_its_jobs(self):
        for answers, ran in (
            (NOTHING, ("linux",)),
            (dict(NOTHING, engine="true"), ("linux", "windows")),
            (dict(NOTHING, engine="true", mac="true"), ("linux", "windows", "macos")),
            (dict(NOTHING, desktop="true"), ("linux", "desktop")),
            (dict(NOTHING, desktop="true", mac="true"), ("linux", "desktop", "desktop-mac")),
            (dict(EVERYTHING, mac="false"), ("linux", "windows", "desktop")),
            (EVERYTHING, JOBS),
        ):
            with self.subTest(answers=answers):
                self.assertEqual(self.judge(results(answers, *ran)), "")
                # A job that classify asked for cannot be skipped.
                for missing in ran:
                    left = [name for name in ran if name != missing]
                    self.assertIn(f"{missing}: skipped", self.judge(results(answers, *left)))

    def test_a_job_that_did_not_pass_is_red_even_if_nobody_asked_for_it(self):
        for name in JOBS:
            for result in ("failure", "cancelled", ""):
                for answers in (EVERYTHING, NOTHING):
                    needs = results(answers, *(JOBS if answers is EVERYTHING else ["linux"]))
                    needs[name] = dict(result=result, outputs={})
                    with self.subTest(name=name, result=result, answers=answers):
                        self.assertIn(f"{name}: {result or 'no result'}", self.judge(needs))

    def test_a_missing_job_is_red(self):
        for name in JOBS:
            needs = results(EVERYTHING, *JOBS)
            del needs[name]
            with self.subTest(name=name):
                self.assertIn(f"{name}: missing", self.judge(needs))

    def test_a_missing_or_failed_classify_is_red_even_if_everything_passed(self):
        for result in ("failure", "cancelled", "skipped", ""):
            with self.subTest(result=result):
                self.assertIn("classify: ", self.judge(results({}, *JOBS, classify=result)))
        needs = results(EVERYTHING, *JOBS)
        del needs["classify"]
        self.assertIn("classify: missing", self.judge(needs))

    def test_an_answer_that_is_missing_or_unreadable_is_red(self):
        for name in ("engine", "desktop", "mac"):
            for answer in (None, "", "no", "False"):
                answers = dict(EVERYTHING, **{name: answer})
                if answer is None:
                    del answers[name]
                with self.subTest(name=name, answer=answer):
                    self.assertIn(f"classify: no answer about {name}",
                                  self.judge(results(answers, *JOBS)))

    def test_desktop_needs_its_own_verdict_as_well(self):
        # The caller sees one result and would miss a job skipped inside.
        for name in ("desktop", "desktop-mac"):
            for outputs in ({}, dict(verdict=""), dict(verdict="failed")):
                needs = results(EVERYTHING, *JOBS)
                needs[name]["outputs"] = outputs
                with self.subTest(name=name, outputs=outputs):
                    self.assertEqual(self.judge(needs), f"Not passed. {name}: no verdict")

    def test_other_events_need_everything(self):
        # Nothing is classified there.
        for event in ("schedule", "workflow_dispatch"):
            self.assertEqual(self.judge(results({}, *JOBS, classify="skipped"), event), "")
            for missing in JOBS:
                left = [name for name in JOBS if name != missing]
                self.assertIn(f"{missing}: skipped",
                              self.judge(results({}, *left, classify="skipped"), event))
        self.assertIn("classify: skipped", self.judge(results({}, *JOBS, classify="skipped")))

    def test_every_fault_is_named(self):
        found = self.judge(results(EVERYTHING, "linux", "macos", windows="failure",
                                   desktop="cancelled"))
        for fault in ("windows: failure", "desktop: cancelled", "desktop-mac: skipped"):
            self.assertIn(fault, found)

    def test_unreadable_results_are_red(self):
        for env in ({}, dict(NEEDS="", GITHUB_EVENT_NAME="pull_request"),
                    dict(NEEDS="[]", GITHUB_EVENT_NAME="pull_request"),
                    dict(NEEDS="{}", GITHUB_EVENT_NAME="pull_request")):
            with self.subTest(env=env), contextlib.redirect_stdout(io.StringIO()), \
                    self.assertRaises((Exception, SystemExit)):
                gate.main(env)


if __name__ == "__main__":
    unittest.main()
