"""Keep the merge checks distinct from optional measurements."""
import os
import re
import runpy
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import changes
import gate
import try_tests

WORKFLOWS = Path(__file__).resolve().parents[1] / "workflows"


def workflow(name):
    return (WORKFLOWS / name).read_text(encoding="utf-8")


def desktop(name):
    return (WORKFLOWS.parents[1] / "desktop" / name).read_text(encoding="utf-8")


def jobs(text):
    """Each job's lines, keyed by its id."""
    parts = re.split(r"(?m)^  ([\w-]+):\n", text.split("\njobs:\n", 1)[1])
    return dict(zip(parts[1::2], parts[2::2]))


def step(job, name):
    """One named step's lines."""
    return re.split(r"(?m)^      - ", job.split(f"      - name: {name}\n", 1)[1], maxsplit=1)[0]


def uses(job, name):
    """The switches a job hands to a workflow of this repository, or None."""
    if f"    uses: ./.github/workflows/{name}\n" not in job:
        return None
    return dict(re.findall(r"(?m)^      (\w+): (.+)$", job.split("    with:\n", 1)[1]))


def condition(job, **values):
    """Whether the `if` of a job or step holds. `!cancelled()` is true and unset names are empty."""
    text = re.search(r"(?m)^(?:    )+if: (?:\$\{\{ )?(.+?)(?: \}\})?$", job)[1]
    text = text.replace("!cancelled()", "'yes'").replace("always()", "'yes'")
    return bool(evaluate(text, **values))


def evaluate(expression, **values):
    """A `${{ }}` expression of names, strings, `==`, `!=`, `&&` and `||`. Unset names are empty."""
    python = re.sub(r"'[^']*'|[\w.-]+",
                    lambda m: m[0] if m[0][0] == "'" else repr(values.get(re.sub(r"[.-]", "_", m[0]), "")),
                    expression)
    return eval(python.replace("&&", "and").replace("||", "or"), {"__builtins__": {}})


class WorkflowTests(unittest.TestCase):
    def test_workflows_are_pinned_uncached_and_only_the_release_job_writes(self):
        self.assertEqual({p.name for p in WORKFLOWS.iterdir()},
                         {"ci.yml", "desktop.yml", "full.yml", "resume.yml", "rehearse.yml",
                          "release.yml", "try.yml"})
        for path in WORKFLOWS.iterdir():
            text = workflow(path.name)
            self.assertIn("\npermissions:\n  contents: read\n", text)
            writers = {name for name, job in jobs(text).items() if re.search(r":\s*write\b", job)}
            self.assertEqual(writers, {"release"} if path.name == "release.yml" else set())
            self.assertEqual(len(re.findall(r":\s*write\b", text)), len(writers))
            for name in writers:
                self.assertIn("    permissions:\n      contents: write\n", jobs(text)[name])
            for action in re.findall(r"uses: (\S+)", text):
                # A file of this repository comes from the commit being checked.
                if action != "./.github/workflows/desktop.yml":
                    self.assertRegex(action, r"@[0-9a-f]{40}$")
            self.assertNotIn("secrets", text)
            self.assertEqual(text.count("actions/checkout@"), text.count("persist-credentials: false"))
            self.assertNotIn("actions/cache", text)
            self.assertNotRegex(text, r"(?m)^\s+cache:")
            self.assertNotIn("pull_request_target", text)

    def test_pr_checks_keep_their_names_and_only_linux_checks_docs(self):
        ci = workflow("ci.yml")
        self.assertIn("  pull_request:", ci)
        self.assertIn("  schedule:", ci)
        self.assertIn("  push:\n    branches: [main]\n", ci)
        self.assertNotIn("labeled", ci)
        self.assertNotIn("continue-on-error", ci)
        self.assertNotIn("size.py", ci)
        self.assertNotIn("allocations.py", ci)
        for os in ("ubuntu", "windows", "macos"):
            job = ci.split(f"name: check ({os}-latest)\n")[1].split("\n\n")[0]
            if os != "macos":
                self.assertIn(f"runs-on: {os}-latest", job)
            self.assertIn("python -B .github/ci/verify.py", job)
            self.assertIn("!cancelled()", job)
            self.assertIn("needs.classify.outputs.engine != 'false'", job)
        self.assertEqual(ci.count("changes.py report"), 1)
        self.assertEqual(ci.count("privacy.py"), 1)

    def test_the_required_checks_run_on_every_pull_request(self):
        ci = jobs(workflow("ci.yml"))
        # Without a change to the engine, Windows is skipped, which GitHub counts
        # as passed, and Linux says why it built nothing.
        report = step(ci["linux"], "Report a change that leaves the engine alone")
        verify = step(ci["linux"], "Verify workspace")
        for result, engine, builds in (("success", "false", False), ("success", "true", True),
                                       ("success", "", True), ("failure", "false", True),
                                       ("skipped", "", True)):
            known = dict(needs_classify_result=result, needs_classify_outputs_engine=engine)
            with self.subTest(result=result, engine=engine):
                self.assertTrue(condition(ci["linux"], **known))
                self.assertEqual(condition(ci["windows"], **known), builds)
                self.assertEqual(condition(verify, **known), builds)
                self.assertEqual(condition(report, **known), not builds)
        self.assertIn("run: python3 -B .github/ci/changes.py report\n", report)
        for job in ("linux", "windows"):
            for text in ("vars.", "head.repo", "labels", "event_name"):
                self.assertNotIn(text, ci[job].split("    steps:")[0].replace(
                    "group: ${{ github.event_name }}", ""))

    def test_a_pull_request_runs_what_it_can_break_and_any_doubt_runs_everything(self):
        ci = jobs(workflow("ci.yml"))
        switches = uses(ci["desktop"], "desktop.yml")
        variants = re.fullmatch(r"\$\{\{ (.+) \}\}", switches.pop("variants"))[1]
        self.assertEqual(switches, dict(portable="true", mac="false"))
        self.assertEqual(uses(ci["desktop-mac"], "desktop.yml"),
                         dict(portable="false", mac="true", variants="true"))

        every_job = {*gate.JOBS, "macos", "desktop-mac"}

        def started(result, **answers):
            known = dict(needs_classify_result=result)
            known |= {f"needs_classify_outputs_{name}": answer for name, answer in answers.items()}
            found = {name for name in every_job if condition(ci[name], **known)}
            if "desktop" in found and evaluate(variants, **known):
                found.add("variants")
            return found

        everything = {*every_job, "variants"}
        for asked, ran in (
            ("", {"linux"}),
            ("engine", {"linux", "windows"}),
            ("engine mac", {"linux", "windows", "macos"}),
            ("desktop", {"linux", "desktop"}),
            ("desktop variants", {"linux", "desktop", "variants"}),
            ("desktop mac", {"linux", "desktop", "desktop-mac"}),
            ("engine desktop", {"linux", "windows", "desktop"}),
            ("engine desktop variants mac", everything),
        ):
            answers = {name: "true" if name in asked.split() else "false"
                       for name in changes.ANSWERS}
            with self.subTest(asked=asked):
                self.assertEqual(started("success", **answers), ran)
                # The gate expects exactly the jobs that start, except on a Mac.
                needs = dict(classify=dict(result="success", outputs=answers))
                needs |= {name: dict(result="success" if name in ran else "skipped",
                                     outputs=dict(verdict="passed")) for name in gate.JOBS}
                self.assertEqual(gate.faults(needs, "pull_request"), [])
                for name in ran & set(gate.JOBS):
                    skipped = {**needs, name: dict(result="skipped", outputs={})}
                    self.assertEqual(gate.faults(skipped, "pull_request"), [f"{name}: skipped"])
        # An answer that is missing, and main, the daily run and runs by hand,
        # where nothing is classified.
        self.assertEqual(started("success"), everything)
        for result in ("failure", "cancelled", "skipped"):
            self.assertEqual(started(result, **dict.fromkeys(changes.ANSWERS, "false")),
                             everything)
        self.assertIn("    if: github.event_name == 'pull_request'\n", ci["classify"])
        for name in changes.ANSWERS:
            self.assertIn(f"      {name}: ${{{{ steps.classify.outputs.{name} }}}}\n",
                          ci["classify"])

    def test_the_gate_reports_on_every_pull_request_and_needs_every_job(self):
        ci = jobs(workflow("ci.yml"))
        job = ci["gate"]
        for event in ("pull_request", "schedule", "workflow_dispatch"):
            self.assertTrue(condition(job, github_event_name=event))
        # A newer commit on main replaces a waiting job. That is no fault.
        self.assertFalse(condition(job, github_event_name="push"))
        self.assertIn("    if: ${{ always() && github.event_name != 'push' }}\n", job)
        # The rule on main knows the job by this name, and no other job may have it.
        self.assertNotRegex(job, r"(?m)^    name:")
        self.assertEqual([path.name for path in WORKFLOWS.iterdir()
                          if re.search(r"(?m)^  gate:$|^    name: gate$", workflow(path.name))],
                         ["ci.yml"])
        needs = re.search(r"(?m)^    needs: \[(.+)\]$", job)[1].split(", ")
        self.assertEqual(needs, ["classify", *gate.JOBS])
        # A new job must join the gate. Only the Mac's may be left out, since a
        # Mac can be hard to get, and the gate names those by their checks.
        self.assertEqual(set(ci) - set(needs), {"gate", "baseline", "macos", "desktop-mac"})
        self.assertIn(f"    name: {gate.MACS['engine']}\n", ci["macos"])
        call, inner = gate.MACS["desktop"].split(" / ")
        self.assertEqual(call, "desktop-mac")
        self.assertIn(f"    name: {inner}\n", jobs(workflow("desktop.yml"))["mac-tests"])
        self.assertIn("          NEEDS: ${{ toJSON(needs) }}\n"
                      "        run: python3 -B .github/ci/gate.py\n", job)
        # Forks get neither variables nor a token that can write.
        self.assertIn("    runs-on: ubuntu-latest\n", job)
        for text in ("vars.", "head.repo", "token", "concurrency", "continue-on-error"):
            self.assertNotIn(text, job)

    def test_main_never_cancels_a_run_and_a_missing_mac_holds_nothing_up(self):
        text = workflow("ci.yml")
        whole = re.search(r"(?m)^concurrency:\n  group: ci-\$\{\{ (.+) \}\}\n"
                          r"  cancel-in-progress: \$\{\{ (.+) \}\}$", text)
        pull = dict(github_event_name="pull_request", github_ref="refs/pull/7/merge",
                    github_run_id="1")
        self.assertEqual(evaluate(whole[1], **pull), "refs/pull/7/merge")
        self.assertTrue(evaluate(whole[2], **pull))
        for event in ("push", "schedule", "workflow_dispatch"):
            # Each run is alone, so only the queues of its jobs count.
            run = dict(pull, github_event_name=event, github_ref="refs/heads/main")
            self.assertEqual(evaluate(whole[1], **run), "1")
            self.assertFalse(evaluate(whole[2], **run))
        queues = []
        for name in ("linux", "windows", "desktop", "macos", "desktop-mac"):
            queue = re.search(r"(?m)^    concurrency:\n      group: (.+)\n"
                              r"      cancel-in-progress: false$", jobs(text)[name])
            self.assertIsNotNone(queue, name)
            self.assertIn("${{ github.event_name }}-${{ github.ref }}", queue[1])
            queues.append(queue[1])
        # Two jobs of one run in one queue would replace each other.
        self.assertEqual(len(set(queues)), 5)
        self.assertNotIn("concurrency", workflow("desktop.yml"))

    def test_only_our_own_pull_requests_can_use_another_mac(self):
        macs = [("ci.yml", "macos"), ("full.yml", "macos"), ("desktop.yml", "mac-tests"),
                ("desktop.yml", "mac-window")]
        for file, name in macs:
            mac = jobs(workflow(file))[name]
            runner = re.search(r"(?m)^    runs-on: \$\{\{ (.+) \}\}$", mac)
            self.assertIsNotNone(runner, "The Mac job has a fixed machine.")

            def machine(head, variable):
                return evaluate(runner[1], github_repository="example/axio",
                                vars_MAC_RUNNER=variable,
                                github_event_pull_request_head_repo_full_name=head)

            self.assertEqual(machine("example/axio", "other-mac"), "other-mac")
            for head, variable, why in (
                ("example/axio", "", "the variable is empty"),
                ("fork/axio", "other-mac", "a fork"),
                ("", "other-mac", "a deleted fork, main, the schedule, a release or a run by hand"),
            ):
                with self.subTest(why, file=file, job=name):
                    self.assertEqual(machine(head, variable), "macos-latest")
            # Nothing else about the pull request, such as its branch, plays a part.
            self.assertEqual(set(re.findall(r"[a-z_]+(?:\.\w+)+", runner[1])),
                             {"github.event.pull_request.head.repo.full_name", "github.repository",
                              "vars.MAC_RUNNER"})

    def test_no_other_job_can_leave_the_hosted_machines(self):
        hosted = {"ubuntu-latest", "windows-latest", "macos-latest"}
        macs = {"ci.yml": ["macos"], "full.yml": ["macos"],
                "desktop.yml": ["mac-tests", "mac-window"]}
        for path in WORKFLOWS.iterdir():
            text = workflow(path.name)
            for name, job in jobs(text).items():
                with self.subTest(workflow=path.name, job=name):
                    if uses(job, "desktop.yml"):
                        # The jobs of that file are checked here too.
                        self.assertNotIn("runs-on:", job)
                        continue
                    runner = re.search(r"(?m)^    runs-on: (.+)$", job)[1]
                    if runner == "${{ matrix.os }}":
                        listed = re.findall(r"\bos: (.+)", job)
                        self.assertLessEqual(set(re.findall(r"[\w-]+", " ".join(listed))), hosted)
                        self.assertTrue(listed)
                    elif path.name == "try.yml":
                        # A person chooses, but only between these two.
                        choice = re.fullmatch(r"\$\{\{ (.+) \}\}", runner)[1]
                        machines = [evaluate(choice, inputs_system=system)
                                    for system in ("Windows", "Linux", "macos-latest", "")]
                        self.assertEqual(machines, ["windows-latest"] + ["ubuntu-latest"] * 3)
                    elif name in macs.get(path.name, []):
                        self.assertIn("vars.MAC_RUNNER", runner)
                    else:
                        self.assertIn(runner, hosted)
            self.assertEqual(text.count("vars."), len(macs.get(path.name, [])))

    def test_the_full_label_only_adds_checks_beside_the_required_ones(self):
        text = workflow("full.yml")
        trigger = text.split("\non:\n", 1)[1].split("\npermissions:\n", 1)[0]
        self.assertEqual(trigger.strip(), "pull_request:\n    types: [labeled]")
        full = jobs(text)
        self.assertEqual(list(full), ["macos", "desktop"])
        for job in full.values():
            self.assertTrue(condition(job, github_event_label_name="full"))
            self.assertFalse(condition(job, github_event_label_name="bug"))
        self.assertIn("python -B .github/ci/verify.py", full["macos"])
        self.assertEqual(uses(full["desktop"], "desktop.yml"),
                         dict(portable="true", mac="true", variants="true"))
        # A later check with the same name hides an earlier one, even if skipped.
        def names(file):
            return {(re.search(r"(?m)^    name: (.+)$", job) or [0, name])[1]
                    for name, job in jobs(workflow(file)).items()}

        self.assertEqual(names("full.yml") & names("ci.yml"), set())
        # Another label must not cancel the run that this one started.
        self.assertIn("  group: full-${{ github.event.label.name }}-${{ github.ref }}\n", text)
        self.assertIn("types: [opened, synchronize, reopened]", workflow("ci.yml"))

    def test_only_a_person_starts_chosen_tests(self):
        text = workflow("try.yml")
        trigger = text.split("\non:\n", 1)[1].split("\npermissions:\n", 1)[0]
        self.assertEqual(re.findall(r"(?m)^  (\w+):", trigger), ["workflow_dispatch"])
        self.assertEqual(re.findall(r"(?m)^      (\w+):$", trigger),
                         ["system", "part", "names", "times", "go_on"])
        self.assertIn("        options: [Windows, Linux]\n", trigger)
        self.assertIn(f"        options: [{', '.join(try_tests.PARTS)}]\n", trigger)
        self.assertIn(f"1 to {try_tests.MOST}", trigger)
        # Nobody else starts it, and nothing waits for it.
        for path in WORKFLOWS.iterdir():
            if path.name != "try.yml":
                self.assertNotRegex(workflow(path.name), r"try\.yml|try_tests")

    def test_chosen_tests_can_never_stand_in_for_a_required_check(self):
        parts = jobs(workflow("try.yml"))
        self.assertEqual(list(parts), ["chosen"])
        name = re.search(r"(?m)^    name: (.+)$", parts["chosen"])[1]
        self.assertEqual(name, "chosen tests")
        # GitHub finds a required check by the name of its job alone.
        for file in ("ci.yml", "full.yml", "desktop.yml"):
            for job, lines in jobs(workflow(file)).items():
                shown = re.search(r"(?m)^    name: (.+)$", lines)
                self.assertNotIn(name, (job, shown and shown[1]))
        for word in ("changes.py", "gate.py", "verdict.py", "GITHUB_OUTPUT", "outputs:"):
            self.assertNotIn(word, workflow("try.yml"))

    def test_what_a_person_types_never_becomes_shell(self):
        text = workflow("try.yml")
        job = jobs(text)["chosen"]
        # The free text goes into variables of the job, once, and nowhere else.
        for name, variable in (("names", "TRY_NAMES"), ("times", "TRY_TIMES"),
                               ("go_on", "TRY_GO_ON"), ("part", "TRY_PART")):
            self.assertIn(f"      {variable}: ${{{{ inputs.{name} }}}}\n", job.split("    steps:")[0])
        for name in ("names", "times", "go_on"):
            self.assertEqual(text.count(f"inputs.{name}"), 1, name)
        self.assertNotIn("github.event.inputs", text)
        for part in re.split(r"(?m)^      - ", job)[1:]:
            command = part.split("run:", 1)[-1] if "run:" in part else ""
            self.assertNotIn("${{", command)
            self.assertNotRegex(command, r"TRY_|eval")
        # The script refuses other characters before anything is installed.
        steps = [line for line in re.findall(r"(?m)^ +(?:- )?run: (.+)$", job)]
        self.assertEqual(steps[0], "python -B .github/ci/try_tests.py check")

    def test_chosen_tests_run_as_they_do_in_the_checks(self):
        text = workflow("try.yml")
        job = jobs(text)["chosen"]
        # The engine's checks on Windows run outside Git's Bash, which would
        # bring tools of its own.
        shell = re.search(r"(?m)^        shell: \$\{\{ (.+) \}\}$", job)[1]
        for system, part, used in (("Windows", "engine", "pwsh"), ("Windows", "desktop", "bash"),
                                   ("Windows", "window", "bash"), ("Linux", "engine", "bash")):
            self.assertEqual(evaluate(shell, inputs_system=system, inputs_part=part), used)
        install = step(job, "Install Linux packages")
        fetch = step(job, "Fetch the dependencies")
        for system, part, installs, fetches in (
                ("Linux", "engine", False, False), ("Linux", "window", True, True),
                ("Windows", "engine", False, False), ("Windows", "desktop", False, True)):
            known = dict(inputs_system=system, inputs_part=part)
            self.assertEqual(condition(install, **known), installs)
            self.assertEqual(condition(fetch, **known), fetches)
        shared = jobs(workflow("desktop.yml"))["window"]
        self.assertEqual(fetch.split("run: ", 1)[1].strip(),
                         step(shared, "Fetch the dependencies").split("run: ", 1)[1].strip())
        self.assertIn("\n      CARGO_BUILD_JOBS: 4\n", job)
        # A round that hangs is cut off, and the summary still says which.
        self.assertRegex(step(job, "Run the tests"), r"(?m)^        timeout-minutes: \d+$")
        self.assertIn("if: ${{ !cancelled() }}\n", step(job, "Say what ran"))
        for word in ("upload-artifact", "--release", "package.sh", "continue-on-error"):
            self.assertNotIn(word, text)

    def test_the_desktop_workflow_judges_every_job_it_has(self):
        text = workflow("desktop.yml")
        parts = jobs(text)
        self.assertEqual(list(parts), ["tests", "window", "mac-tests", "mac-window", "verdict"])
        verdict = parts["verdict"]
        self.assertIn("    if: always()\n", verdict)
        self.assertIn(f"    needs: [{', '.join(list(parts)[:-1])}]\n", verdict)
        self.assertIn("          NEEDS: ${{ toJSON(needs) }}\n", verdict)
        self.assertIn("run: python3 -B .github/ci/verdict.py\n", verdict)
        self.assertIn("      verdict: ${{ steps.verdict.outputs.verdict }}\n", verdict)
        self.assertIn("        value: ${{ jobs.verdict.outputs.verdict }}\n", text)
        # What each switch asks for is what the verdict expects.
        expected = re.findall(r"\$\{\{ (.+?) \}\}",
                              re.search(r"(?m)^          EXPECTED: (.+)$", verdict)[1])
        for portable in (True, False):
            for mac in (True, False):
                switches = dict(inputs_portable=portable, inputs_mac=mac)
                asked = " ".join(evaluate(part, **switches) for part in expected).split()
                started = [name for name in list(parts)[:-1] if condition(parts[name], **switches)]
                self.assertEqual(asked, started)
        for name in list(parts)[:-1]:
            # Without a status function GitHub would skip these with the caller's needs.
            self.assertRegex(parts[name], r"(?m)^    if: \$\{\{ !cancelled\(\) && inputs\.\w+ \}\}$")
        inputs = text.split("    inputs:\n", 1)[1].split("    outputs:\n", 1)[0]
        self.assertEqual(re.findall(r"(?m)^      (\w+):$", inputs), ["portable", "mac", "variants"])
        self.assertEqual(inputs.count("        required: true\n"), 3)
        self.assertNotIn("continue-on-error", text)

    def test_a_failed_step_does_not_hide_the_next(self):
        for name, job in jobs(workflow("desktop.yml")).items():
            for part in re.split(r"(?m)^      - ", job)[1:]:
                if "./desktop/check.sh" in part or "./desktop/package.sh" in part:
                    # Only an ordinary pull request leaves out the voice trial.
                    voice = "inputs.variants && " if name == "window" and "--voice-" in part else ""
                    self.assertIn(f"        if: ${{{{ !cancelled() && {voice}"
                                  "steps.fetch.outcome == 'success' }}\n", part, name)
        self.assertIn("\n  AXIO_KEEP_GOING: 1\n", workflow("desktop.yml"))
        verify = step(jobs(workflow("ci.yml"))["linux"], "Verify workspace")
        self.assertIn("if: ${{ !cancelled() && ", verify)

    def test_an_ordinary_pull_request_tests_only_the_variant_that_ships(self):
        tests = step(jobs(workflow("desktop.yml"))["tests"],
                     "Build and test native desktop and offline voice paths")
        self.assertIn("          VARIANTS: ${{ inputs.variants }}\n", tests)
        # Anything but a clear no tests both variants.
        choice = re.search(r"if \[\[ \$VARIANTS == false \]\]; then\n +(.+)\n +else\n +(.+)\n",
                           tests)
        self.assertEqual(choice.groups(),
                         ("./desktop/check.sh", "./desktop/check.sh --voice-local"))
        # What ships is built without a feature.
        package = step(jobs(workflow("desktop.yml"))["window"],
                       "Package the development app and open it")
        self.assertNotIn("--with-voice", package)

    def test_desktop_builds_with_four_jobs_on_hosted_machines_only(self):
        self.assertIn("\nenv:\n  # ", workflow("desktop.yml"))
        self.assertIn("\n  CARGO_BUILD_JOBS: 4\n", workflow("desktop.yml"))
        # The hosted Mac has fewer cores and less memory, so its number stands apart,
        # in one place for both of its jobs.
        parts = jobs(workflow("desktop.yml"))
        self.assertRegex(parts["mac-tests"],
                         r"(?m)^    env: &mac\n(      #.*\n)*      CARGO_BUILD_JOBS: [1-4]$")
        self.assertIn("\n    env: *mac\n", parts["mac-window"])
        self.assertEqual(workflow("desktop.yml").count("CARGO_BUILD_JOBS"), 2)
        for script in ("check.sh", "build.sh"):
            text = (WORKFLOWS.parents[1] / "desktop" / script).read_text(encoding="utf-8")
            self.assertIn('export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"\n', text)

    def test_rehearsal_and_release_check_desktop_on_all_three_systems(self):
        both = dict(portable="true", mac="true", variants="true")
        rehearsal = jobs(workflow("rehearse.yml"))
        self.assertEqual(uses(rehearsal["desktop"], "desktop.yml"), both)
        self.assertIn("    if: github.ref == 'refs/heads/main'\n", rehearsal["desktop"])
        release = jobs(workflow("release.yml"))
        self.assertEqual(uses(release["desktop"], "desktop.yml"), both)
        # A checkout without a ref takes the commit that the run started on.
        for path in WORKFLOWS.iterdir():
            self.assertNotRegex(workflow(path.name), r"(?m)^          ref:")

    def test_desktop_has_separate_native_linux_and_windows_checks(self):
        text = workflow("desktop.yml")
        self.assertIn("defaults:\n  run:\n    shell: bash\n", text)
        for name in ("tests", "window"):
            job = jobs(text)[name]
            self.assertIn("os: [ubuntu-latest, windows-latest]", job)
            self.assertIn("fail-fast: false", job)
            self.assertIn("run: .github/ci/linux_packages.sh\n", job)
            self.assertIn("./desktop/fetch.sh", job)
        self.assertIn("./desktop/check.sh --voice-local", jobs(text)["tests"])

    def test_tests_and_window_trials_run_side_by_side(self):
        parts = jobs(workflow("desktop.yml"))
        for name in ("tests", "window", "mac-tests", "mac-window"):
            self.assertNotIn("    needs:", parts[name])
        for tests, window in (("tests", "window"), ("mac-tests", "mac-window")):
            self.assertNotRegex(parts[tests], r"check\.sh --(voice-)?window|package\.sh")
            self.assertNotRegex(parts[window], r"check\.sh( --voice-local)?\n")
            # The tests also lint what only the window trials build.
            self.assertEqual(*(re.search(r"(?m)^    if: .+$", parts[name])[0]
                               for name in (tests, window)))

    def test_linux_window_check_requires_a_real_rendered_editor(self):
        job = jobs(workflow("desktop.yml"))["window"]
        packages = (WORKFLOWS.parent / "ci/linux_packages.sh").read_text(encoding="utf-8")
        self.assertIn("mesa-vulkan-drivers", packages)
        self.assertIn("xvfb-run -a ./desktop/check.sh --window", job)
        gate = desktop("check.sh")
        self.assertIn("--features window-trial\n", gate)
        self.assertIn('python3 -B tests/window/trials.py "$scratch" "$@" </dev/null\n', gate)
        trials = desktop("tests/window/trials.py")
        self.assertIn("--window-trial", trials)
        self.assertIn("Window trial passed.", trials)

    def test_every_desktop_host_drives_a_real_window_or_fails(self):
        parts = jobs(workflow("desktop.yml"))
        windows = step(parts["window"], "Drive the app in a real window")
        self.assertEqual(windows.count("./desktop/check.sh --window"), 2)
        self.assertIn("Win32_VideoController", windows)
        macos = step(parts["mac-window"], "Drive the app in a real window")
        self.assertIn("./desktop/check.sh --window", macos)
        for text in (windows, macos):
            # A host without graphics must fail, never pass by skipping.
            self.assertRegex(text, r"\n        timeout-minutes: \d+\n")
            self.assertNotRegex(text, r"check\.sh --window *(\|\||&&|;)")
            self.assertNotIn("exit 0", text)

    def test_integrated_voice_controls_run_in_the_window_without_a_mic(self):
        parts = jobs(workflow("desktop.yml"))
        trial = "./desktop/check.sh --voice-window"
        for name, count in (("mac-window", 1), ("window", 2)):
            window = step(parts[name], "Drive the voice controls in a real window")
            self.assertEqual(window.count(trial), count)
            self.assertNotIn("AXIO_VOICE_SOURCE=microphone", window)
        self.assertIn("xvfb-run -a " + trial, parts["window"])
        gate = desktop("check.sh")
        self.assertIn("--features window-trial,voice-integrated\n", gate)
        self.assertIn('python3 -B tests/window/voice_trials.py "$scratch" </dev/null\n', gate)
        trials = desktop("tests/window/voice_trials.py")
        self.assertIn('AXIO_VOICE_SOURCE="sample-conversation"', trials)
        for trial in ("--test-voice-settings", "--test-dictation"):
            self.assertIn(trial, trials)

    def test_desktop_packages_are_checked_on_every_host_and_never_uploaded(self):
        text = workflow("desktop.yml")
        parts = jobs(text)
        for name in ("tests", "mac-tests"):
            self.assertIn("run: python3 -B -m unittest discover -s desktop/tests\n", parts[name])
        for name in ("window", "mac-window"):
            job = parts[name]
            check = step(job, "Package the development app and open it")
            self.assertIn("./desktop/package.sh --check-launch", check)
            self.assertLess(job.index("./desktop/check.sh --window"),
                            job.index("./desktop/package.sh"))
        self.assertIn("xvfb-run -a ./desktop/package.sh --check-launch", parts["window"])
        for file in ("ci.yml", "desktop.yml", "full.yml"):
            self.assertNotIn("upload-artifact", workflow(file))
            self.assertNotIn("--release", workflow(file))

    def test_linux_audio_checks_use_generated_speech_without_a_microphone(self):
        job = jobs(workflow("desktop.yml"))["tests"]
        packages = (WORKFLOWS.parent / "ci/linux_packages.sh").read_text(encoding="utf-8")
        # Recording needs libasound2-dev to build on Linux.
        for package in ("libspeexdsp1", "espeak-ng", "libsdl2-2.0-0", "libasound2-dev"):
            self.assertIn(package, packages)
        for name in ("AXIO_TEST_PORTABLE_AUDIO=1", "AXIO_SPEEXDSP", "AXIO_ESPEAK_NG", "AXIO_SDL2"):
            self.assertIn(name, job)
        self.assertNotIn("AXIO_VOICE_SOURCE=microphone", job)
        gate = (WORKFLOWS.parents[1] / "desktop/check.sh").read_text(encoding="utf-8")
        self.assertIn("--features audio-fixtures", gate)
        self.assertIn("SDL_AUDIODRIVER=dummy", gate)
        self.assertIn("local::duplex::fixture", gate)

    def test_desktop_is_verified_on_macos_without_changing_cli_builds(self):
        job = jobs(workflow("desktop.yml"))["mac-tests"]
        self.assertIn("run: ./desktop/check.sh\n", job)
        self.assertLess(job.index("./desktop/fetch.sh"), job.index("./desktop/check.sh"))
        for name, other in jobs(workflow("ci.yml")).items():
            self.assertNotIn("desktop/check.sh", other, name)

    @unittest.skipUnless(os.name == "posix", "requires Unix shell scripts")
    def test_desktop_fetch_prepares_apple_shader_metadata(self):
        # The shader build looks up GPUI from the published Apple crate.
        # A host-only fetch of the app misses part of that crate's lockfile.
        with tempfile.TemporaryDirectory() as tmp:
            tools = Path(tmp)
            cargo = tools / "cargo"
            cargo.write_text("""#!/bin/sh
echo "$PWD: cargo $*" >> "$CALLS"
if [ "$1" = metadata ] && [ "$5" = --manifest-path ]; then
    [ "$#" = 6 ] && [ "$6" = "/test crate/Cargo.toml" ] || exit 1
fi
if [ "$1" = metadata ]; then
    echo '{"packages":[{"name":"gpui"},{"name":"gpui_platform_apple","manifest_path":"/test crate/Cargo.toml"}]}'
fi
""")
            rustc = tools / "rustc"
            rustc.write_text("#!/bin/sh\necho 'host: aarch64-apple-darwin'\n")
            for tool in (cargo, rustc):
                tool.chmod(0o755)
            calls = tools / "calls"
            root = WORKFLOWS.parents[1]
            env = dict(os.environ, PATH=tmp + os.pathsep + os.environ["PATH"], CALLS=str(calls))
            subprocess.run(["./desktop/fetch.sh"], cwd=root, check=True, env=env)
            lines = calls.read_text().splitlines()
            for folder in (root, root / "desktop"):
                self.assertIn(f"{folder}: cargo fetch --locked --target aarch64-apple-darwin", lines)
            self.assertEqual(lines[-1], f"{root}/desktop: cargo metadata --locked --format-version 1 "
                                        "--manifest-path /test crate/Cargo.toml")

    def test_measurements_are_nightly_or_manual_only(self):
        timing = workflow("resume.yml")
        self.assertIn("  schedule:", timing)
        self.assertIn("  workflow_dispatch:", timing)
        self.assertNotIn("  push:", timing)
        self.assertNotIn("pull_request", timing)
        self.assertNotIn("check (", timing)
        self.assertIn("os: [ubuntu-latest, macos-latest, windows-latest]", timing)
        for item in ("session::tests::resuming_a_thousand_turns", "size.py", "allocations.py"):
            self.assertIn(item, timing)

    def test_rehearsal_requires_all_three_platforms_before_packaging(self):
        text = workflow("rehearse.yml")
        self.assertIn("if: github.ref == 'refs/heads/main'", text)
        self.assertNotIn("continue-on-error", text)
        for os in ("ubuntu", "macos", "windows"):
            self.assertIn(f"- os: {os}-latest", text)
        self.assertLess(text.index("python -B .github/ci/verify.py"), text.index("rehearse.py build"))

    def test_release_runs_only_from_a_dispatch_on_main(self):
        text = workflow("release.yml")
        trigger = text.split("\non:\n", 1)[1].split("\npermissions:\n", 1)[0]
        self.assertEqual(re.findall(r"(?m)^  (\S+):", trigger), ["workflow_dispatch"])
        self.assertRegex(trigger, r"\n      tag:\n(        .+\n)*        required: true\n")
        parts = jobs(text)
        self.assertEqual(list(parts), ["preflight", "build", "desktop", "release"])
        # The first job runs from any ref so that a wrong one fails loudly.
        self.assertNotRegex(parts["preflight"], r"(?m)^    if:")
        self.assertIn("run: python3 -B scripts/release.py check\n", parts["preflight"])
        for name, before in (("build", "preflight"), ("desktop", "preflight"),
                             ("release", "[build, desktop]")):
            self.assertIn(f"    needs: {before}\n    if: github.ref == 'refs/heads/main'\n",
                          parts[name])
        self.assertNotRegex(text, r"always\(\)|cancelled\(\)|continue-on-error")

    def test_release_checks_the_tag_before_building_and_again_before_the_draft(self):
        text = workflow("release.yml")
        # The tag reaches scripts only through the environment, never as shell text.
        self.assertEqual(text.count("${{ inputs.tag }}"), 3)
        self.assertEqual(text.count("          TAG: ${{ inputs.tag }}\n"), 3)
        parts = jobs(text)
        for job, name in ((parts["preflight"], "Check the branch, tag, release and notes"),
                          (parts["release"], "Check the tag and release again and write the notes")):
            check = step(job, name)
            self.assertIn("GH_TOKEN: ${{ github.token }}", check)
            self.assertIn("scripts/release.py check", check)
        release = parts["release"]
        order = [release.index(command) for command in (
            "rehearse.py index candidate", "release.py check --notes", "gh release create")]
        self.assertEqual(order, sorted(order))

    def test_release_creates_only_a_draft_prerelease_of_the_built_commit(self):
        text = workflow("release.yml")
        create = step(jobs(text)["release"], "Create a draft prerelease of this commit")
        command = " ".join(create.split("run: |", 1)[1].replace("\\\n", " ").split())
        for part in ('gh release create "$TAG"', "--draft", "--prerelease",
                     '--target "$GITHUB_SHA"', '--notes-file "$RUNNER_TEMP/notes"',
                     '--title "Axio ${TAG#v} (not ready)"'):
            self.assertIn(part, command)
        # The Mac files and checksums join the draft only after signing.
        self.assertEqual(re.findall(r"candidate/\S+", command),
                         ["candidate/axio-*-linux-gnu.tar.gz", "candidate/axio-*-windows-msvc.zip"])
        self.assertEqual(text.count("gh release"), 1)
        self.assertNotRegex(text, r"git (tag|push)|--latest|draft=false|make_latest")

    def test_release_builds_and_checks_exactly_as_the_rehearsal_does(self):
        rehearsal = workflow("rehearse.yml")
        shared = rehearsal[rehearsal.index("    if: github.ref"):
                           rehearsal.index("      - name: Measure terminal latency offline")]
        text = workflow("release.yml")
        parts = jobs(text)
        self.assertIn(shared, parts["build"])
        self.assertNotIn("terminal_latency", text)
        self.assertLess(shared.index("rehearse.py build candidate"),
                        shared.index("rehearse.py desktop candidate --check-launch"))
        app = step(shared, "Package the Mac app, test it offline and open it")
        self.assertIn("if: runner.os == 'macOS'\n", app)
        self.assertIn("./desktop/fetch.sh\n", app)
        keep = step(parts["build"], "Keep the archives and their build records")
        self.assertIn("name: axio-${{ matrix.target }}-attempt-${{ github.run_attempt }}\n", keep)
        self.assertIn("path: candidate/\n", keep)
        self.assertIn("if-no-files-found: error\n", keep)
        fetch = step(parts["release"], "Download this attempt's archives and build records")
        self.assertIn("pattern: axio-*-attempt-${{ github.run_attempt }}\n", fetch)
        self.assertIn("merge-multiple: true\n", fetch)
        self.assertIn("runs-on: ubuntu-latest\n", parts["release"])
        owner = step(parts["release"], "Keep the checked files together for the owner")
        self.assertIn("name: candidate-attempt-${{ github.run_attempt }}\n", owner)
        self.assertLess(parts["release"].index("rehearse.py index candidate"),
                        parts["release"].index("name: candidate-attempt"))

    def test_hosted_jobs_never_sign_or_claim_a_signature(self):
        for name in ("release.yml", "rehearse.yml"):
            text = workflow(name).lower()
            self.assertNotRegex(text.replace("unsigned", ""),
                                r"sign|notari[sz]|gpg|attest|certificate|staple")
            self.assertNotIn("secrets.", text)
        # The build signs locally only, and the packager never signs.
        root = WORKFLOWS.parents[1]
        build = (root / "desktop/build.sh").read_text(encoding="utf-8")
        for line in re.findall(r"codesign .*--sign.*", build):
            self.assertIn("--sign - --timestamp=none", line)
        self.assertNotRegex((root / "scripts/rehearse.py").read_text(encoding="utf-8"),
                            r"codesign|notarytool|import sign")

    def test_local_and_hosted_rust_checks_match(self):
        script = WORKFLOWS.parent / "ci" / "verify.py"
        local = (WORKFLOWS.parents[1] / "scripts/check.sh").read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as parent, \
                patch.dict(os.environ, RUNNER_TEMP=parent), \
                patch("sys.platform", "linux"), patch("subprocess.run") as run:
            run.return_value.returncode = 0
            runpy.run_path(str(script))
            run.return_value.returncode = 1
            passing, run.call_args_list = run.call_args_list, type(run.call_args_list)()
            with self.assertRaises(SystemExit), patch("pathlib.Path.exists", return_value=True):
                runpy.run_path(str(script))
            # One run shows every fault.
            self.assertEqual([call.args[0] for call in run.call_args_list],
                             [call.args[0] for call in passing])
            run.call_args_list = passing
        commands = [call.args[0] for call in run.call_args_list]
        rust = [" ".join(args) for args in commands if args[0] == "cargo"]
        self.assertEqual(rust, re.findall(r"^step .*? (cargo .+)$", local, re.M))
        self.assertEqual([cmd.split()[1] for cmd in rust], ["fmt", "clippy", "test"])
        self.assertIn("--no-fail-fast", rust[2])
        self.assertEqual(commands[-1][-3:], ["discover", "-s", "scripts"])
