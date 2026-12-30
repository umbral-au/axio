import contextlib
import io
import json
import unittest

import changes
import gate

NOTHING = dict.fromkeys(changes.ANSWERS, "false")
EVERYTHING = dict.fromkeys(changes.ANSWERS, "true")
JOBS = ("linux", "windows", "desktop")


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
        """The reasons for a red gate, or an empty text. `self.printed` holds the log."""
        with contextlib.redirect_stdout(io.StringIO()) as printed:
            try:
                gate.main(dict(NEEDS=json.dumps(needs), GITHUB_EVENT_NAME=event))
            except SystemExit as error:
                self.assertTrue(error.code)
                self.assertIn("::error::", printed.getvalue())
                return str(error.code)
            finally:
                self.printed = printed.getvalue()
        return ""

    def test_each_kind_of_change_passes_with_exactly_its_jobs(self):
        for answers, ran in (
            (NOTHING, ("linux",)),
            (dict(NOTHING, engine="true"), ("linux",)),
            (dict(NOTHING, engine="true", windows="true"), ("linux", "windows")),
            # Desktop's own verdict covers its jobs on Windows.
            (dict(NOTHING, desktop="true", windows="true"), ("linux", "desktop")),
            (dict(NOTHING, desktop="true"), ("linux", "desktop")),
            (dict(NOTHING, desktop="true", variants="true"), ("linux", "desktop")),
            (EVERYTHING, JOBS),
        ):
            with self.subTest(answers=answers):
                self.assertEqual(self.judge(results(answers, *ran)), "")
                # A job that classify asked for cannot be skipped.
                for missing in ran:
                    left = [name for name in ran if name != missing]
                    self.assertIn(f"{missing}: skipped", self.judge(results(answers, *left)))

    def test_a_mac_is_named_and_not_waited_for(self):
        window = "desktop-mac / window (macos-latest)"
        engine, desktop = "check (macos-latest)", "desktop-mac / tests (macos-latest)"
        # Without the tests there, somebody has to run them on another Mac.
        by_hand, app = "./scripts/check.sh", "./apps/desktop/check.sh"
        left_out = dict(EVERYTHING, mac_tests="false")
        for answers, ran, named in (
            (dict(NOTHING, engine="true", mac="true"), ("linux",), {by_hand}),
            (dict(NOTHING, desktop="true", mac="true"), ("linux", "desktop"), {window, app}),
            (left_out, JOBS, {by_hand, window, app}),
            (dict(NOTHING, engine="true", mac="true", mac_tests="true"), ("linux",), {engine}),
            (EVERYTHING, JOBS, {engine, window, desktop}),
            (dict(EVERYTHING, mac="false"), JOBS, set()),
            (NOTHING, ("linux",), set()),
        ):
            with self.subTest(answers=answers):
                self.assertEqual(self.judge(results(answers, *ran)), "")
                notices = [line for line in self.printed.splitlines() if "::notice" in line]
                self.assertEqual(len(notices), 1 if named else 0)
                self.assertEqual({name for name in (engine, window, desktop, by_hand, app)
                                  if name in "".join(notices)}, named)
        # A red gate says so too. Without an answer nobody asked for a Mac.
        self.assertTrue(self.judge(results(EVERYTHING, "linux")))
        self.assertEqual(self.printed.count("::notice"), 1)
        for needs, event in ((results({}, *JOBS, classify="failure"), "pull_request"),
                             (results({}, *JOBS, classify="skipped"), "schedule")):
            self.judge(needs, event)
            self.assertNotIn("::notice", self.printed)

    def test_a_skipped_job_is_named_as_after_the_merge(self):
        self.assertEqual(self.judge(results(dict(NOTHING, engine="true"), "linux")), "")
        self.assertIn("linux: passed\nwindows: after the merge\n", self.printed)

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
        for name in ("engine", "desktop", "variants", "mac", "mac_tests", "windows"):
            for answer in (None, "", "no", "False"):
                answers = dict(EVERYTHING, **{name: answer})
                if answer is None:
                    del answers[name]
                with self.subTest(name=name, answer=answer):
                    self.assertIn(f"classify: no answer about {name}",
                                  self.judge(results(answers, *JOBS)))

    def test_desktop_needs_its_own_verdict_as_well(self):
        # The caller sees one result and would miss a job skipped inside.
        for outputs in ({}, dict(verdict=""), dict(verdict="failed")):
            needs = results(EVERYTHING, *JOBS)
            needs["desktop"]["outputs"] = outputs
            with self.subTest(outputs=outputs):
                self.assertEqual(self.judge(needs), "Not passed. desktop: no verdict")

    def test_other_events_need_everything(self):
        # Nothing is classified there.
        for event in ("schedule", "workflow_dispatch"):
            self.assertEqual(self.judge(results({}, *JOBS, classify="skipped"), event), "")
            for missing in JOBS:
                left = [name for name in JOBS if name != missing]
                self.assertIn(f"{missing}: skipped",
                              self.judge(results({}, *left, classify="skipped"), event))
        self.assertIn("classify: skipped", self.judge(results({}, *JOBS, classify="skipped")))

    def test_the_question_of_the_daily_run_is_no_check(self):
        # If it fails, everything runs, and that is what the gate judges.
        for event, classify in (("pull_request", "success"), ("schedule", "skipped")):
            for result in ("success", "skipped", "failure", "cancelled"):
                with self.subTest(event=event, result=result):
                    needs = results(EVERYTHING, *JOBS, classify=classify) | dict(tested=dict(result=result, outputs={}))
                    self.assertEqual(self.judge(needs, event), "")
                    self.assertNotIn("tested", self.printed)
                    needs["linux"]["result"] = "skipped"
                    self.assertIn("linux: skipped", self.judge(needs, event))

    def test_every_fault_is_named(self):
        found = self.judge(results(EVERYTHING, linux="skipped", windows="failure",
                                   desktop="cancelled"))
        for fault in ("linux: skipped", "windows: failure", "desktop: cancelled"):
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
