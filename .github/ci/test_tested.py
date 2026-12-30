import contextlib
import io
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import tested

SHA = "a" * 40
MACS = ("check (macos-latest)", "desktop-mac / tests (macos-latest)", "desktop-mac / window (macos-latest)")


def run(number=7, **changed):
    return dict(id=number, event="push", head_branch="main", head_sha=SHA, status="completed", conclusion="success",
                run_attempt=1, html_url=f"https://example.test/{number}") | changed


def jobs(**changed):
    """What GitHub lists for a complete run. Skipped jobs are those of the other systems."""
    found = dict.fromkeys(tested.JOBS, "success") | dict.fromkeys(("classify", "gate"), "skipped")
    found |= {"desktop / tests (macos-latest)": "skipped"} | changed
    return [dict(name=name, conclusion=conclusion) for name, conclusion in found.items() if conclusion != "missing"]


class TestedTests(unittest.TestCase):
    def ask(self, runs=(), listed=None, **answers):
        """What the job hands out. `listed` holds each run's jobs, `answers` replaces whole answers."""
        self.asked = []

        def answer(command, **_):
            path = command[-1]
            self.asked.append(path)
            if "failure" in answers:
                raise answers["failure"]
            if "/jobs?" in path:
                number = int(path.split("/runs/")[1].split("/")[0])
                found = (listed or {}).get(number, jobs())
                text = json.dumps(dict(total_count=answers.get("total", len(found)), jobs=found))
            else:
                text = json.dumps(dict(total_count=len(runs), workflow_runs=list(runs)))
            return subprocess.CompletedProcess(command, 0, answers.get("text", text), "")

        with tempfile.TemporaryDirectory() as folder, patch("tested.subprocess.run", side_effect=answer), \
                contextlib.redirect_stdout(io.StringIO()) as printed:
            output, summary = Path(folder) / "output", Path(folder) / "summary"
            output.touch()
            summary.touch()
            tested.main(dict(GITHUB_REPOSITORY="example/axio", GITHUB_SHA=SHA, GITHUB_OUTPUT=str(output),
                             GITHUB_STEP_SUMMARY=str(summary)))
            self.printed, self.summary = printed.getvalue(), summary.read_text()
            return output.read_text()

    def test_a_commit_with_a_complete_green_run_on_main_is_left_out(self):
        for event in ("push", "schedule", "workflow_dispatch"):
            with self.subTest(event=event):
                gate = "skipped" if event == "push" else "success"
                self.assertEqual(self.ask([run(event=event)], {7: jobs(gate=gate)}), "tested=true\n")
                self.assertIn("https://example.test/7", self.summary)
        self.assertEqual(self.asked, [
            f"repos/example/axio/actions/workflows/ci.yml/runs?branch=main&head_sha={SHA}&per_page=100",
            "repos/example/axio/actions/runs/7/attempts/1/jobs?per_page=100"])

    def test_a_commit_that_no_run_tested_runs(self):
        self.assertEqual(self.ask(), "")
        self.assertNotIn("::warning", self.printed)

    def test_every_job_must_have_passed_also_those_on_the_mac(self):
        self.assertLessEqual(set(MACS), set(tested.JOBS))
        for name in tested.JOBS:
            for conclusion in ("cancelled", "skipped", "failure", "timed_out", "neutral", None, "missing"):
                with self.subTest(name=name, conclusion=conclusion):
                    self.assertEqual(self.ask([run()], {7: jobs(**{name: conclusion})}), "")
        # A job that nobody expected may be skipped, but nothing else.
        for conclusion in ("cancelled", "failure", None):
            self.assertEqual(self.ask([run()], {7: jobs(tide=conclusion)}), "")
        # The same name twice, once red.
        self.assertEqual(self.ask([run()], {7: jobs() + [dict(name=MACS[0], conclusion="failure")]}), "")

    def test_only_a_finished_green_run_of_this_commit_on_main_counts(self):
        for changed in (dict(event="pull_request"), dict(event="pull_request_target"), dict(head_branch="topic"),
                        dict(head_sha="b" * 40), dict(status="in_progress"), dict(conclusion="failure"),
                        dict(conclusion="cancelled"), dict(conclusion=None)):
            with self.subTest(changed=changed):
                self.assertEqual(self.ask([run(**changed)]), "")

    def test_a_daily_run_that_was_left_out_does_not_count(self):
        left_out = [dict(name=name, conclusion="skipped") for name in ("check (macos-latest)", "desktop", "gate")]
        self.assertEqual(self.ask([run(event="schedule")], {7: [dict(name="tested", conclusion="success"), *left_out]}),
                         "")
        # An older, complete one beside it does.
        self.assertEqual(self.ask([run(event="schedule"), run(6)], {7: left_out}), "tested=true\n")

    def test_the_gate_must_have_passed_where_it_runs(self):
        # After a merge it does not run, daily and by hand it does.
        for event in ("schedule", "workflow_dispatch"):
            for conclusion in ("skipped", "cancelled", "failure", None, "missing"):
                with self.subTest(event=event, conclusion=conclusion):
                    self.assertEqual(self.ask([run(event=event)], {7: jobs(gate=conclusion)}), "")
        for conclusion in ("skipped", "missing"):
            self.assertEqual(self.ask([run()], {7: jobs(gate=conclusion)}), "tested=true\n")

    def test_several_incomplete_runs_do_not_add_up(self):
        self.assertEqual(self.ask([run(7), run(6)], {7: jobs(**{MACS[0]: "cancelled"}), 6: jobs(**{MACS[1]: "cancelled"})}),
                         "")

    def test_a_repeated_run_counts_with_its_newest_attempt(self):
        self.assertEqual(self.ask([run(run_attempt=3)]), "tested=true\n")
        self.assertIn("/attempts/3/jobs", self.asked[-1])

    def test_without_a_clear_answer_from_github_everything_runs(self):
        for answers in (dict(failure=subprocess.CalledProcessError(1, "gh", stderr="HTTP 403")),
                        dict(failure=subprocess.TimeoutExpired("gh", 60)), dict(failure=FileNotFoundError("gh")),
                        dict(text=""), dict(text="[]"), dict(text="{}"), dict(text="null"), dict(total=101)):
            with self.subTest(answers=answers):
                self.assertEqual(self.ask([run()], **answers), "")
                self.assertIn("::warning title=Everything runs::", self.printed)


if __name__ == "__main__":
    unittest.main()
