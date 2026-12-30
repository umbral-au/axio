"""Keep the merge checks distinct from optional measurements."""
import itertools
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
import tested
import try_tests
import verdict as verdicts

WORKFLOWS = Path(__file__).resolve().parents[1] / "workflows"


def workflow(name):
    return (WORKFLOWS / name).read_text(encoding="utf-8")


def desktop(name):
    return (WORKFLOWS.parents[1] / "apps/desktop" / name).read_text(encoding="utf-8")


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
    """A `${{ }}` expression of names, strings, `==`, `!=`, `&&` and `||`. Unset names are empty.

    Its text is in small letters, since GitHub ignores case when it compares.
    """
    python = re.sub(r"'[^']*'|[\w.-]+",
                    lambda m: m[0] if m[0][0] == "'" else repr(values.get(re.sub(r"[.-]", "_", m[0]), "")),
                    expression)
    python = re.sub(r"'[^']*'", lambda m: m[0].lower(), python)
    return eval(python.replace("&&", "and").replace("||", "or"), {"__builtins__": {}})


PULL = dict(github_event_name="pull_request", github_ref="refs/pull/7/merge")
MERGED = dict(github_event_name="push", github_ref="refs/heads/main")
UNCACHED = [dict(MERGED, github_event_name=event) for event in ("schedule", "workflow_dispatch")]


def expanded(text):
    """The text with every job's steps and every step that an alias stands for."""
    for name, lines in re.findall(r"(?ms)^    steps: &([\w-]+)\n(.+?)(?=^  \S|^$|\Z)", text):
        text = text.replace(f"    steps: &{name}\n", "    steps:\n")
        text = text.replace(f"    steps: *{name}\n", "    steps:\n" + lines)
    steps = dict(re.findall(r"(?ms)^      - &(\w+)\n        (.+?)(?=^      - |^  \S|^$|\Z)", text))
    text = re.sub(r"(?m)^      - &\w+\n        ", "      - ", text)
    return re.sub(r"(?m)^      - \*(\w+)\n", lambda m: "      - " + steps[m[1]], text)


def cache_faults(texts):
    """Where the workflows break the rule for the cache of built dependencies.

    Only the run after a merge saves it, from a build that started with nothing,
    and only if no entry has that name yet. Only pull requests read it. If none
    fits exactly they may take an older one that differs in lockfiles and
    manifests alone, since Cargo sees what those change. Both may ask what is
    there. The daily run, the rehearsal and the release do nothing of this.
    Axio's own packages are taken out before saving and before use, and a failed
    answer or download never fails the job.
    """
    faults = []
    for file, text in texts.items():
        text = expanded(re.sub(r"(?m)^\s*#.*\n", "", text))
        if re.search(r"(?m)^\s+(- )?cache\S*:|rust-cache|sccache", text):
            faults.append(f"{file}: another kind of cache")
        for job, lines in jobs(text).items():
            steps = re.split(r"(?m)^      - ", lines.split("    steps:\n", 1)[-1])[1:]
            for i, part in enumerate(steps):
                action = re.search(r"uses: (actions/cache\S*)@", part)
                if not action:
                    if "restore-keys" in part:
                        faults.append(f"{file}, {job}: another kind of cache")
                    continue
                where = f"{file}, {job}"
                kind = action[1] + (" to look" if "          lookup-only: true\n" in part else "")
                saving = kind == "actions/cache/save"
                known = dict(steps_fetch_outcome="success", steps_key_outcome="success",
                             steps_key_outputs_key="dependencies-1", steps_strip_outputs_ready="true",
                             steps_look_outputs_cache_hit="true",
                             steps_look_outputs_cache_matched_key="dependencies-1")

                def on(lines, event, **changed):
                    when = re.search(r"(?m)^        if: (?:\$\{\{ )?(.+?)(?: \}\})?$", lines)
                    when = when[1].replace("!cancelled()", "'yes'") if when else "'yes'"
                    return bool(evaluate(when, **{**known, **changed}, **event))

                runs = [name for name, event in (
                    ("pull", PULL), ("fork", dict(PULL, github_event_pull_request_head_repo_fork="1")),
                    ("merged", MERGED), ("branch", dict(MERGED, github_ref="refs/heads/other")),
                    ("daily", UNCACHED[0]), ("hand, rehearsal or release", UNCACHED[1]),
                ) if on(part, event)]
                allowed = {"actions/cache/restore to look": ["pull", "fork", "merged"],
                           "actions/cache/restore": ["pull", "fork"],
                           "actions/cache/save": ["merged"]}.get(kind)
                if file != "desktop.yml" or runs != allowed:
                    faults.append(f"{where}: {kind} on {runs}")
                needed = {"actions/cache/restore": "steps_look_outputs_cache_matched_key",
                          "actions/cache/save": "steps_strip_outputs_ready"}
                for missing in {"steps_key_outputs_key", needed.get(kind, "steps_key_outputs_key")}:
                    # Without a name nothing was looked up.
                    gone = {missing: ""} | ({"steps_look_outputs_cache_matched_key": ""}
                                            if kind == "actions/cache/restore" else {})
                    if any(on(part, event, **gone) for event in (PULL, MERGED)):
                        faults.append(f"{where}: {kind} without {missing}")
                if "path: ${{ env.CARGO_TARGET_DIR }}\n" not in part + "\n":
                    faults.append(f"{where}: another folder")
                if "key: ${{ steps.key.outputs.key }}\n" not in part + "\n":
                    faults.append(f"{where}: another key")
                if not saving and "        continue-on-error: true\n" not in part:
                    faults.append(f"{where}: {kind} can fail the job")
                # Any entry of this system may be named, to say what changed. Only
                # one with the same machine and settings may be loaded.
                named = {
                    "actions/cache/restore to look":
                        "restore-keys: |\n            ${{ steps.key.outputs.older }}\n"
                        "            ${{ steps.key.outputs.system }}\n          lookup-only: true\n",
                    "actions/cache/restore": "restore-keys: ${{ steps.key.outputs.older }}\n",
                }.get(kind, "")
                if not (part + "\n").replace("\n\n", "\n").endswith(f"          {named}" if named else "") \
                        or part.count("restore-keys") != bool(named):
                    faults.append(f"{where}: {kind} with another entry")
                if kind.endswith("look"):
                    continue
                beside = steps[i - 1] if saving else (steps + [""])[i + 1]
                if saving:
                    if "dependencies.py strip" not in beside:
                        faults.append(f"{where}: Axio's own packages are left in")
                    if on(beside, MERGED) or not all(
                            on(beside, MERGED, steps_look_outputs_cache_hit=hit) for hit in ("", "false")):
                        faults.append(f"{where}: saves an entry that exists, or never saves")
                elif "dependencies.py use" not in beside or not all(
                        on(beside, PULL, steps_look_outputs_cache_hit=hit, steps_restore_outputs_cache_hit=hit,
                           steps_restore_outcome=outcome, steps_look_outputs_cache_matched_key=found)
                        for hit in ("true", "false", "") for outcome in ("success", "failure", "skipped")
                        for found in ("dependencies-1", "")):
                    faults.append(f"{where}: Axio's own packages are left in")
    return faults


class WorkflowTests(unittest.TestCase):
    def test_only_merges_save_the_built_dependencies_and_only_pull_requests_read_them(self):
        texts = {path.name: workflow(path.name) for path in WORKFLOWS.iterdir()}
        self.assertEqual(cache_faults(texts), [])
        desktop = texts["desktop.yml"]
        self.assertEqual(desktop.count("actions/cache/restore@"), 2)
        self.assertEqual(desktop.count("actions/cache/save@"), 1)
        for name, job in jobs(expanded(desktop)).items():
            self.assertEqual("actions/cache/save@" in job, name in (
                "tests", "window", "windows-tests", "windows-window"), name)
        parts = jobs(desktop)
        self.assertIn("actions/cache/restore@", parts["tests"])
        self.assertIn("actions/cache/save@", parts["tests"])
        for name in ("key", "look", "restore", "use", "strip", "save"):
            self.assertIn(f"      - &{name}\n", parts["tests"])
            self.assertIn(f"      - *{name}\n", parts["window"])
        # Both halves of the tests start from one set, which only the first saves.
        for name in ("key", "look", "restore", "use"):
            self.assertIn(f"      - *{name}\n", parts["voice"])
        for name in ("strip", "save"):
            self.assertNotIn(f"      - *{name}\n", parts["voice"])
        for name in ("mac-tests", "mac-window", "verdict"):
            self.assertNotRegex(parts[name], r"actions/cache|- \*|dependencies\.py")

    @unittest.skipUnless(os.name == "posix", "requires Unix shell scripts")
    def test_a_fault_around_the_cache_says_so_and_builds_everything(self):
        tests = jobs(expanded(workflow("desktop.yml")))["tests"]

        def run(name, works):
            command = re.search(r"(?ms)^        run: (?:\|\n)?(.+?)(?=^      \S|\Z)", step(tests, name))[1]
            with tempfile.TemporaryDirectory() as tmp:
                python = Path(tmp) / "python3"
                python.write_text(f"#!/bin/sh\nexit {0 if works else 1}\n")
                python.chmod(0o755)
                target = Path(tmp) / "target"
                (target / "debug").mkdir(parents=True)
                output = Path(tmp) / "output"
                output.touch()
                done = subprocess.run(
                    ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", command], text=True,
                    capture_output=True, env=dict(PATH=tmp + os.pathsep + os.environ["PATH"],
                                                  GITHUB_OUTPUT=str(output), CARGO_TARGET_DIR=str(target)))
                self.assertEqual(done.returncode, 0, done.stderr)
                self.assertEqual("::warning::" in done.stdout, not works, name)
                return output.read_text(), target.exists()

        self.assertEqual(run("Name the built dependencies", False), ("", True))
        # What could not be cleaned is thrown away, never used or saved.
        self.assertEqual(run("Take out anything but dependencies", False), ("", False))
        self.assertEqual(run("Take out anything but dependencies", True), ("", True))
        self.assertEqual(run("Keep only the dependencies", False), ("", True))
        self.assertEqual(run("Keep only the dependencies", True), ("ready=true\n", True))
        # The checks themselves never wait for any of it.
        for name, part in (("tests", "Build and test native desktop"),
                           ("voice", "Build and test offline voice paths"),
                           ("window", "Drive the app in a real window")):
            self.assertIn("        if: ${{ !cancelled() && steps.fetch.outcome == 'success' }}\n",
                          step(jobs(workflow("desktop.yml"))[name], part))

    def test_every_way_around_the_cache_rule_is_noticed(self):
        texts = {path.name: workflow(path.name) for path in WORKFLOWS.iterdir()}
        restore = "github.event_name == 'pull_request'"
        save = "github.event_name == 'push' && github.ref == 'refs/heads/main'"
        step = ("      - uses: actions/cache@" + "0" * 40 + "\n        with:\n"
                "          path: ${{ env.CARGO_TARGET_DIR }}\n"
                "          key: ${{ steps.key.outputs.key }}\n")

        def changed(file, old, new):
            self.assertIn(old, texts[file])
            return cache_faults({**texts, file: texts[file].replace(old, new)})

        for file in ("release.yml", "ci.yml", "resume.yml"):
            with self.subTest("a cache in " + file):
                self.assertTrue(changed(file, "    steps:\n", "    steps:\n" + step))
        for why, old, new in (
            ("a save on a pull request", save, restore),
            ("a save on any branch", save, "github.event_name == 'push'"),
            ("a save by hand", save, "github.ref == 'refs/heads/main'"),
            ("the daily run and the release read it", restore, "github.event_name != 'push'"),
            ("one action that also saves", "actions/cache/restore@", "actions/cache@"),
            ("our own packages are saved", "dependencies.py strip", "dependencies.py key"),
            ("our own packages are used", "dependencies.py use", "dependencies.py key"),
            ("an older set from other compilers", "restore-keys: ${{ steps.key.outputs.older }}",
             "restore-keys: ${{ steps.key.outputs.system }}"),
            ("an older set from any job", "restore-keys: ${{ steps.key.outputs.older }}",
             "restore-keys: dependencies-"),
            ("a second, shorter name", "restore-keys: ${{ steps.key.outputs.older }}",
             "restore-keys: |\n            ${{ steps.key.outputs.older }}\n"
             "            ${{ steps.key.outputs.system }}"),
            ("main loads an older set", f"{restore} && steps.look", f"({restore} || {save}) && steps.look"),
            ("a release loads an older set", f"{restore} && steps.look",
             "github.event_name != 'push' && steps.look"),
            ("an older set is used as it came", f"{restore} && steps.key.outputs.key != '' }}}}\n        env:",
             f"{restore} && steps.key.outputs.key != '' && steps.restore.outputs.cache-hit == 'true' }}}}\n"
             "        env:"),
            ("main saves nothing beside an older set", "steps.look.outputs.cache-hit != 'true'",
             "steps.look.outputs.cache-matched-key == ''"),
            ("loading what was only looked for", "          lookup-only: true\n", ""),
            ("reading without a key", " && steps.key.outputs.key != ''", ""),
            ("fetching what is not there", " && steps.look.outputs.cache-matched-key != ''", ""),
            ("a failed answer or download fails the job", "        continue-on-error: true\n", ""),
            ("saving what is saved already", " && steps.look.outputs.cache-hit != 'true'", ""),
            ("saving what was not cleaned", " && steps.strip.outputs.ready == 'true'", ""),
            ("a fixed key", "key: ${{ steps.key.outputs.key }}", "key: dependencies"),
            ("another folder", "path: ${{ env.CARGO_TARGET_DIR }}", "path: ~/.cargo"),
        ):
            with self.subTest(why):
                self.assertTrue(changed("desktop.yml", old, new))

    def test_the_files_of_a_release_never_come_from_a_saved_set(self):
        text = workflow("release.yml")
        self.assertNotRegex(text, r"actions/cache|dependencies\.py|sccache|rust-cache")
        self.assertRegex(text, r"(?m)^on:\n  workflow_dispatch:")
        self.assertNotRegex(text, r"(?m)^  (push|pull_request\w*|workflow_call|schedule):")
        # It calls the checks of Desktop, which then leave every set alone.
        for job, lines in jobs(expanded(workflow("desktop.yml"))).items():
            for part in re.split(r"(?m)^      - ", lines)[1:]:
                if "actions/cache" in part:
                    for ref in ("refs/heads/main", "refs/tags/v1"):
                        self.assertFalse(condition(
                            part, github_event_name="workflow_dispatch", github_ref=ref,
                            steps_key_outputs_key="a", steps_look_outputs_cache_hit="true",
                            steps_look_outputs_cache_matched_key="a",
                            steps_strip_outputs_ready="true"), job)

    def test_workflows_are_pinned_and_only_the_release_job_writes(self):
        self.assertEqual({p.name for p in WORKFLOWS.iterdir()},
                         {"ci.yml", "desktop.yml", "full.yml", "resume.yml", "release.yml", "try.yml"})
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
            self.assertNotIn("pull_request_target", text)

    def test_pr_checks_keep_their_names_and_only_linux_checks_docs(self):
        ci = workflow("ci.yml")
        self.assertIn("  pull_request:", ci)
        self.assertIn("  schedule:", ci)
        self.assertIn("  push:\n    branches: [main]\n", ci)
        self.assertNotIn("continue-on-error", ci)
        self.assertNotIn("size.py", ci)
        self.assertNotIn("allocations.py", ci)
        for os in ("ubuntu", "windows", "macos"):
            job = ci.split(f"name: check ({os}-latest)\n")[1].split("\n\n")[0]
            if os != "macos":
                self.assertIn(f"runs-on: {os}-latest", job)
            self.assertIn("python -B .github/ci/verify.py", job)
            self.assertIn("!cancelled()", job)
        self.assertEqual(ci.count("changes.py report"), 1)
        self.assertEqual(ci.count("privacy.py"), 1)

    def test_the_required_checks_run_on_every_pull_request(self):
        ci = jobs(workflow("ci.yml"))
        # Unless the change needs it, Windows is skipped, which GitHub counts as
        # passed. Without a change to the engine Linux says why it built nothing.
        report = step(ci["linux"], "Report a change that leaves the engine alone")
        verify = step(ci["linux"], "Verify workspace")
        for result, engine, builds in (("success", "false", False), ("success", "true", True),
                                       ("success", "", True), ("failure", "false", True),
                                       ("skipped", "", True)):
            known = dict(needs_classify_result=result, needs_classify_outputs_engine=engine)
            with self.subTest(result=result, engine=engine):
                self.assertTrue(condition(ci["linux"], **known))
                for windows in ("true", "", "false"):
                    self.assertEqual(
                        condition(ci["windows"], **known, needs_classify_outputs_windows=windows),
                        builds and (windows != "false" or result != "success"))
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
        mac = uses(ci["desktop-mac"], "desktop.yml")
        asks = {name: re.fullmatch(r"\$\{\{ (.+) \}\}", call.pop(name.split()[1]))[1]
                for name, call in (("desktop variants", switches), ("desktop windows", switches),
                                   ("desktop-mac variants", mac), ("desktop-mac mac_tests", mac))}
        self.assertEqual(switches, dict(linux="true", mac="false", mac_tests="false"))
        self.assertEqual(mac, dict(linux="false", windows="false", mac="true"))

        every_job = {*gate.JOBS, "macos", "desktop-mac"}

        def started(result, **answers):
            known = dict(needs_classify_result=result)
            known |= {f"needs_classify_outputs_{name}": answer for name, answer in answers.items()}
            found = {name for name in every_job if condition(ci[name], **known)}
            return found | {name for name, ask in asks.items()
                            if name.split()[0] in found and evaluate(ask, **known)}

        everything = {*every_job, *asks}
        for asked, ran in (
            ("", {"linux"}),
            ("windows", {"linux"}),
            ("engine", {"linux"}),
            ("engine windows", {"linux", "windows"}),
            ("engine mac", {"linux"}),
            ("engine mac mac_tests", {"linux", "macos"}),
            ("desktop", {"linux", "desktop"}),
            ("desktop windows", {"linux", "desktop", "desktop windows"}),
            ("desktop variants", {"linux", "desktop", "desktop variants"}),
            ("desktop mac", {"linux", "desktop", "desktop-mac"}),
            ("desktop mac mac_tests", {"linux", "desktop", "desktop-mac", "desktop-mac mac_tests"}),
            ("desktop variants mac", {"linux", "desktop", "desktop variants", "desktop-mac",
                                      "desktop-mac variants"}),
            ("engine desktop", {"linux", "desktop"}),
            ("engine desktop windows", {"linux", "windows", "desktop", "desktop windows"}),
            ("engine desktop variants mac windows", everything - {"macos", "desktop-mac mac_tests"}),
            ("engine desktop variants mac mac_tests windows", everything),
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
        self.assertIn("    if: ${{ always() && github.event_name != 'push' && "
                      "needs.tested.outputs.tested != 'true' }}\n", job)
        # The rule on main knows the job by this name, and no other job may have it.
        self.assertNotRegex(job, r"(?m)^    name:")
        self.assertEqual([path.name for path in WORKFLOWS.iterdir()
                          if re.search(r"(?m)^  gate:$|^    name: gate$", workflow(path.name))],
                         ["ci.yml"])
        needs = re.search(r"(?m)^    needs: \[(.+)\]$", job)[1].split(", ")
        self.assertEqual(needs, ["classify", "tested", *gate.JOBS])
        # A new job must join the gate. Only the Mac's may be left out, since a
        # Mac can be hard to get, and the gate names those by their checks.
        self.assertEqual(set(ci) - set(needs), {"gate", "macos", "desktop-mac"})
        self.assertIn(f"    name: {gate.MACS['engine']}\n", ci["macos"])
        parts = jobs(workflow("desktop.yml"))
        for check, part in ((gate.MACS["desktop"], "mac-tests"), (gate.WINDOW, "mac-window")):
            call, inner = check.split(" / ")
            self.assertEqual(call, "desktop-mac")
            self.assertIn(f"    name: {inner}\n", parts[part])
        for script in gate.BY_HAND.values():
            self.assertTrue((WORKFLOWS.parents[1] / script).is_file(), script)
        self.assertIn("          NEEDS: ${{ toJSON(needs) }}\n"
                      "        run: python3 -B .github/ci/gate.py\n", job)
        # Forks get neither variables nor a token that can write.
        self.assertIn("    runs-on: ubuntu-latest\n", job)
        for text in ("vars.", "head.repo", "token", "concurrency", "continue-on-error"):
            self.assertNotIn(text, job)

    def test_the_daily_run_leaves_out_only_a_commit_that_was_tested_completely(self):
        ci = jobs(workflow("ci.yml"))
        checks = (*gate.JOBS, "macos", "desktop-mac")
        for event in ("pull_request", "push", "schedule", "workflow_dispatch"):
            # Nobody else asks. A job that was skipped hands out nothing.
            self.assertEqual(condition(ci["tested"], github_event_name=event), event == "schedule")
            for name in (*checks, *(["gate"] if event != "push" else [])):
                with self.subTest(event=event, job=name):
                    known = dict(github_event_name=event, needs_classify_result="skipped")
                    self.assertTrue(condition(ci[name], **known))
                    # Any other answer, also none, runs everything.
                    for answer in ("false", "no"):
                        self.assertTrue(condition(ci[name], **known, needs_tested_outputs_tested=answer))
                    for answer in ("true", "True"):
                        self.assertFalse(condition(ci[name], **known, needs_tested_outputs_tested=answer))
        for name in checks:
            self.assertIn("    needs: [classify, tested]\n", ci[name])
        self.assertIn("      tested: ${{ steps.tested.outputs.tested }}\n", ci["tested"])
        # The step that asks has the name that the output is read from.
        self.assertIn("      - id: tested\n        env:\n          GH_TOKEN: ${{ github.token }}\n"
                      "        run: python3 -B .github/ci/tested.py\n", ci["tested"])
        # It may read runs. No other job of any workflow may.
        self.assertIn("    permissions:\n      contents: read\n      actions: read\n    outputs:\n", ci["tested"])
        self.assertEqual([path.name for path in WORKFLOWS.iterdir()
                          for _ in re.findall(r"actions: (?:read|write)", workflow(path.name))], ["ci.yml"])
        self.assertEqual([name for name, job in ci.items() if "permissions:" in job], ["tested"])

    def test_a_complete_run_has_every_job_that_runs_after_a_merge(self):
        inner = jobs(workflow("desktop.yml"))

        def shown(name, job):
            return (re.search(r"(?m)^    name: (.+)$", job) or [0, name])[1]

        ran = set()
        for name, job in jobs(workflow("ci.yml")).items():
            if not condition(job, **MERGED, needs_classify_result="skipped"):
                continue
            switches = uses(job, "desktop.yml")
            if switches is None:
                ran.add(shown(name, job))
                continue
            for key, value in switches.items():
                ask = re.fullmatch(r"\$\{\{ (.+) \}\}", value)
                switches[key] = evaluate(ask[1], needs_classify_result="skipped") if ask else value == "true"
            ran |= {f"{name} / {shown(part, lines)}" for part, lines in inner.items()
                    if condition(lines, **{f"inputs_{key}": value for key, value in switches.items()})}
        self.assertEqual(ran, set(tested.JOBS))
        self.assertEqual(len([name for name in ran if "macos-latest" in name]), 3)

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

    def test_the_full_label_starts_only_the_macs_checks_beside_the_required_ones(self):
        text = workflow("full.yml")
        trigger = text.split("\non:\n", 1)[1].split("\npermissions:\n", 1)[0]
        self.assertEqual(trigger.strip(), "pull_request:\n    types: [labeled]")
        full = jobs(text)
        self.assertEqual(list(full), ["macos", "desktop"])
        for job in full.values():
            self.assertTrue(condition(job, github_event_label_name="full"))
            self.assertFalse(condition(job, github_event_label_name="bug"))
        # The same as after a merge, on a Mac. Linux and Windows have run already,
        # and the next push runs everything there too.
        after = jobs(workflow("ci.yml"))
        self.assertEqual(full["macos"].split("    runs-on: ")[1].strip(),
                         after["macos"].split("    runs-on: ")[1].strip())
        mac = uses(after["desktop-mac"], "desktop.yml")
        self.assertEqual(uses(full["desktop"], "desktop.yml"), mac | dict(variants="true", mac_tests="true"))
        self.assertEqual((mac["linux"], mac["windows"], mac["mac"]), ("false", "false", "true"))
        self.assertTrue(evaluate(mac["mac_tests"][4:-3], needs_classify_result="skipped"))
        self.assertNotRegex(text, r"ubuntu-latest|windows-latest")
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
        self.assertEqual(list(parts), ["tests", "window", "voice", "windows-tests", "windows-window",
                                       "windows-voice", "mac-tests", "mac-window", "verdict"])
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
        for linux, windows, mac, mac_tests, variants in itertools.product((True, False), repeat=5):
            switches = dict(inputs_linux=linux, inputs_windows=windows, inputs_mac=mac,
                            inputs_mac_tests=mac_tests, inputs_variants=variants)
            asked = " ".join(evaluate(part, **switches) for part in expected).split()
            started = [name for name in list(parts)[:-1] if condition(parts[name], **switches)]
            self.assertEqual(asked, started)
            # A job that was asked for and skipped is never overlooked.
            passed = {name: dict(result="success" if name in started else "skipped")
                      for name in list(parts)[:-1]}
            for name in started:
                for result in ("failure", "cancelled", "skipped"):
                    self.assertEqual(verdicts.faults({**passed, name: dict(result=result)}, asked),
                                     [f"{name}: {result}"])
                self.assertEqual(verdicts.faults({n: j for n, j in passed.items() if n != name}, asked),
                                 [f"{name}: missing"])
        for name in list(parts)[:-1]:
            system = name.split("-")[0] if "-" in name else "linux"
            # An ordinary pull request leaves out the half with local voice.
            more = " && inputs.variants" if name.endswith("voice") else ""
            # It also leaves the tests on a Mac to the merge, but never the window there.
            more += " && inputs.mac_tests" if name == "mac-tests" else ""
            # Without a status function GitHub would skip these with the caller's needs.
            self.assertIn(f"    if: ${{{{ !cancelled() && inputs.{system}{more} }}}}\n", parts[name])
        inputs = text.split("    inputs:\n", 1)[1].split("    outputs:\n", 1)[0]
        self.assertEqual(re.findall(r"(?m)^      (\w+):$", inputs), ["linux", "windows", "mac", "mac_tests", "variants"])
        self.assertEqual(inputs.count("        required: true\n"), 5)
        # Only the two steps that ask GitHub's cache may fail, and never a check.
        lenient = [part for job in parts.values() for part in re.split(r"(?m)^      - ", job)
                   if "continue-on-error" in part]
        self.assertEqual([re.search(r"(?m)^        name: (.+)", part)[1] for part in lenient],
                         ["Look for the built dependencies", "Fetch the built dependencies"])
        for part in lenient:
            self.assertRegex(part, r"(?m)^        uses: actions/cache/restore@")
            self.assertNotRegex(part, r"(?m)^        run:")
        self.assertEqual(text.count("continue-on-error"), 2)

    def test_a_red_job_of_desktop_makes_the_gate_red(self):
        parts = list(jobs(workflow("desktop.yml")))[:-1]
        answers = dict.fromkeys(changes.ANSWERS, "true")
        asked = [name for name in parts if not name.startswith("mac-")]
        self.assertIn("windows-voice", asked)
        for red in asked:
            for result in ("failure", "cancelled", "skipped"):
                with self.subTest(job=red, result=result):
                    inside = {name: dict(result="skipped" if name not in asked else
                                         result if name == red else "success") for name in parts}
                    self.assertEqual(verdicts.faults(inside, asked), [f"{red}: {result}"])
                    # Then the verdict's job fails, hands out nothing, and GitHub
                    # calls the whole file failed.
                    needs = dict(classify=dict(result="success", outputs=answers),
                                 linux=dict(result="success"), windows=dict(result="success"),
                                 desktop=dict(result="failure", outputs={}))
                    self.assertEqual(gate.faults(needs, "pull_request"), ["desktop: failure"])
                    needs["desktop"]["result"] = "success"
                    self.assertEqual(gate.faults(needs, "pull_request"), ["desktop: no verdict"])

    def test_a_failed_step_does_not_hide_the_next(self):
        for name, job in jobs(workflow("desktop.yml")).items():
            for part in re.split(r"(?m)^      - ", job)[1:]:
                if "./apps/desktop/check.sh" in part or "./apps/desktop/package.sh" in part:
                    # Only an ordinary pull request leaves out the voice trial.
                    voice = "inputs.variants && " if name == "window" and "--voice-" in part else ""
                    self.assertIn(f"        if: ${{{{ !cancelled() && {voice}"
                                  "steps.fetch.outcome == 'success' }}\n", part, name)
        self.assertIn("\n  AXIO_KEEP_GOING: 1\n", workflow("desktop.yml"))
        verify = step(jobs(workflow("ci.yml"))["linux"], "Verify workspace")
        self.assertIn("if: ${{ !cancelled() && ", verify)

    def test_an_ordinary_pull_request_tests_only_the_variant_that_ships(self):
        parts = jobs(workflow("desktop.yml"))
        tests = step(parts["tests"], "Build and test native desktop")
        self.assertIn("          VARIANTS: ${{ inputs.variants }}\n", tests)
        # Anything but a clear no asks for the half that also lints local voice.
        choice = re.search(r"if \[\[ \$VARIANTS == false \]\]; then\n +(.+)\n +else\n +(.+)\n",
                           tests)
        self.assertEqual(choice.groups(),
                         ("./apps/desktop/check.sh --shipped", "./apps/desktop/check.sh --part plain"))
        # A job of its own tests the variant with local voice, or it is skipped.
        voice = step(parts["voice"], "Build and test offline voice paths")
        self.assertEqual(re.findall(r"check\.sh.*", voice), ["check.sh --part voice"])
        for name in ("voice", "windows-voice"):
            for variants in (True, False):
                self.assertEqual(condition(parts[name], inputs_linux=True, inputs_windows=True,
                                           inputs_variants=variants), variants)
        # The Mac's own option leaves its second round out.
        mac = step(jobs(workflow("desktop.yml"))["mac-tests"], "Build and test the macOS app")
        self.assertIn("          VARIANTS: ${{ inputs.variants }}\n", mac)
        choice = re.search(r"run: \|\n +if \[\[ \$VARIANTS == false \]\]; then\n +(.+)\n +else\n +(.+)\n +fi\n",
                           mac)
        self.assertEqual(choice.groups(), ("./apps/desktop/check.sh --shipped", "./apps/desktop/check.sh"))
        # What ships is built without a feature.
        package = step(jobs(workflow("desktop.yml"))["window"],
                       "Package the development app and open it")
        self.assertNotIn("--with-voice", package)

    def test_the_app_that_the_tests_leave_out_is_built_and_opened_beside_them(self):
        parts = jobs(workflow("desktop.yml"))
        package = step(parts["window"], "Package the development app and open it")
        for linux, windows, variants in itertools.product((True, False), repeat=3):
            asked = dict(inputs_linux=linux, inputs_windows=windows, inputs_variants=variants,
                         steps_fetch_outcome="success")
            for tests, window in (("tests", "window"), ("windows-tests", "windows-window")):
                self.assertEqual(condition(parts[tests], **asked), condition(parts[window], **asked))
            self.assertTrue(condition(package, **asked))
        # Once under Xvfb and once on Windows, and without an option of its own.
        self.assertEqual(package.count("./apps/desktop/package.sh --check-launch\n"), 2)
        self.assertIn('\n./build.sh ${voice:+"$voice"}\n', desktop("package.sh"))

    def test_the_macs_second_round_runs_everywhere_but_in_ordinary_pull_requests(self):
        ask = uses(jobs(workflow("ci.yml"))["desktop-mac"], "desktop.yml")["variants"]

        def asked(value, result="skipped", **answers):
            # A merge and the daily run classify nothing.
            if value.startswith("${{"):
                known = {f"needs_classify_outputs_{name}": text for name, text in answers.items()}
                return evaluate(value[4:-3], needs_classify_result=result, **known)
            return value == "true"

        for case, value in (("the run after a merge and the daily run", ask),
                            *((file, uses(jobs(workflow(file))["desktop"], "desktop.yml")["variants"])
                              for file in ("full.yml", "release.yml"))):
            with self.subTest(case):
                self.assertTrue(asked(value))
        ordinary = dict.fromkeys(changes.ANSWERS, "true") | dict(variants="false")
        self.assertFalse(asked(ask, "success", **ordinary))
        self.assertTrue(asked(ask, "success", **ordinary | dict(variants="true")))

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
            text = (WORKFLOWS.parents[1] / "apps/desktop" / script).read_text(encoding="utf-8")
            self.assertIn('export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"\n', text)

    def test_the_release_checks_desktop_on_all_three_systems(self):
        release = jobs(workflow("release.yml"))
        self.assertEqual(uses(release["desktop"], "desktop.yml"),
                         dict(linux="true", windows="true", mac="true", mac_tests="true", variants="true"))
        self.assertIn("    if: github.ref == 'refs/heads/main'\n", release["desktop"])
        # A checkout without a ref takes the commit that the run started on.
        for path in WORKFLOWS.iterdir():
            self.assertNotRegex(workflow(path.name), r"(?m)^          ref:")

    def test_desktop_has_separate_native_linux_and_windows_checks(self):
        text = workflow("desktop.yml")
        self.assertIn("defaults:\n  run:\n    shell: bash\n", text)
        for name in ("tests", "window", "voice"):
            job, windows = jobs(text)[name], jobs(text)[f"windows-{name}"]
            self.assertIn(f"    name: {name} (ubuntu-latest)\n", job)
            self.assertIn(f"    name: {name} (windows-latest)\n", windows)
            self.assertIn("    runs-on: ubuntu-latest\n", job)
            self.assertIn("    runs-on: windows-latest\n", windows)
            # Both take the same steps.
            self.assertIn(f"    steps: *{name}-steps\n", windows)
            self.assertIn("run: .github/ci/linux_packages.sh\n", job)
            self.assertIn("./apps/desktop/fetch.sh", job)

    def test_tests_and_window_trials_run_side_by_side(self):
        parts = jobs(workflow("desktop.yml"))
        for name in list(parts)[:-1]:
            self.assertNotIn("    needs:", parts[name])
        for tests, window in (("tests", "window"), ("windows-tests", "windows-window"),
                              ("mac-tests", "mac-window")):
            self.assertNotRegex(parts[tests], r"check\.sh --(voice-)?window|package\.sh")
            self.assertNotRegex(parts[window], r"check\.sh( --voice-local| --part \w+| --shipped)?\n")
        self.assertNotRegex(parts["voice"], r"check\.sh --(voice-)?window|package\.sh")

    def test_linux_window_check_requires_a_real_rendered_editor(self):
        job = jobs(workflow("desktop.yml"))["window"]
        packages = (WORKFLOWS.parent / "ci/linux_packages.sh").read_text(encoding="utf-8")
        self.assertIn("mesa-vulkan-drivers", packages)
        self.assertIn("xvfb-run -a ./apps/desktop/check.sh --window", job)
        trials = desktop("tests/window/trials/reopen.py")
        self.assertIn("--window-trial", trials)
        self.assertIn("Window trial passed.", trials)

    def test_every_desktop_host_drives_a_real_window_or_fails(self):
        parts = jobs(workflow("desktop.yml"))
        windows = step(parts["window"], "Drive the app in a real window")
        self.assertEqual(windows.count("./apps/desktop/check.sh --window"), 2)
        self.assertIn("Win32_VideoController", windows)
        macos = step(parts["mac-window"], "Drive the app in a real window")
        for text in (windows, macos):
            # A host without graphics must fail, never pass by skipping.
            self.assertRegex(text, r"\n        timeout-minutes: \d+\n")
            self.assertNotRegex(text, r"check\.sh --window *(\|\||&&|;)")
            self.assertNotIn("exit 0", text)

    def test_integrated_voice_controls_run_in_the_window_without_a_mic(self):
        parts = jobs(workflow("desktop.yml"))
        trial = "./apps/desktop/check.sh --voice-window"
        for name, count in (("mac-window", 1), ("window", 2)):
            window = step(parts[name], "Drive the voice controls in a real window")
            self.assertEqual(window.count(trial), count)
            self.assertNotIn("AXIO_VOICE_SOURCE=microphone", window)
        self.assertIn("xvfb-run -a " + trial, parts["window"])
        trials = desktop("tests/window/voice_trials.py")
        self.assertIn('AXIO_VOICE_SOURCE="sample-conversation"', trials)
        for trial in ("--test-voice-settings", "--test-dictation"):
            self.assertIn(trial, trials)

    def test_desktop_packages_are_checked_on_every_host_and_never_uploaded(self):
        text = workflow("desktop.yml")
        parts = jobs(text)
        for name in ("tests", "mac-tests"):
            self.assertIn("run: python3 -B -m unittest discover -s apps/desktop/tests\n", parts[name])
        for name in ("window", "mac-window"):
            job = parts[name]
            check = step(job, "Package the development app and open it")
            self.assertIn("./apps/desktop/package.sh --check-launch", check)
            self.assertLess(job.index("./apps/desktop/check.sh --window"),
                            job.index("./apps/desktop/package.sh"))
        self.assertIn("xvfb-run -a ./apps/desktop/package.sh --check-launch", parts["window"])
        for file in ("ci.yml", "desktop.yml", "full.yml"):
            self.assertNotIn("upload-artifact", workflow(file))
            self.assertNotIn("--release", workflow(file))

    def test_linux_audio_checks_use_generated_speech_without_a_microphone(self):
        job = jobs(workflow("desktop.yml"))["voice"]
        packages = (WORKFLOWS.parent / "ci/linux_packages.sh").read_text(encoding="utf-8")
        # Recording needs libasound2-dev to build on Linux.
        for package in ("libspeexdsp1", "espeak-ng", "libsdl2-2.0-0", "libasound2-dev"):
            self.assertIn(package, packages)
        for name in ("AXIO_TEST_PORTABLE_AUDIO=1", "AXIO_SPEEXDSP", "AXIO_ESPEAK_NG", "AXIO_SDL2"):
            self.assertIn(name, job)
        self.assertNotIn("AXIO_VOICE_SOURCE=microphone", job)
        gate = (WORKFLOWS.parents[1] / "apps/desktop/check.sh").read_text(encoding="utf-8")
        self.assertIn("SDL_AUDIODRIVER=dummy", gate)
        self.assertIn("--features audio-fixtures local::duplex::fixture", gate)

    def test_desktop_is_verified_on_macos_without_changing_cli_builds(self):
        job = jobs(workflow("desktop.yml"))["mac-tests"]
        self.assertIn("            ./apps/desktop/check.sh\n", job)
        self.assertLess(job.index("./apps/desktop/fetch.sh"), job.index("./apps/desktop/check.sh"))
        for name, other in jobs(workflow("ci.yml")).items():
            self.assertNotIn("apps/desktop/check.sh", other, name)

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
            subprocess.run(["./apps/desktop/fetch.sh"], cwd=root, check=True, env=env)
            lines = calls.read_text().splitlines()
            self.assertIn(f"{root}: cargo fetch --locked --target aarch64-apple-darwin", lines)
            # What the app ships with is checked for every system, and offline.
            self.assertIn(f"{root}/apps/desktop: cargo fetch --locked", lines)
            self.assertEqual(lines[-1], f"{root}/apps/desktop: cargo metadata --locked --format-version 1 "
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

    def test_a_person_can_also_measure_terminal_latency(self):
        text = workflow("resume.yml")
        self.assertRegex(text, r"(?m)^  workflow_dispatch:\n    inputs:\n      terminal_latency:\n"
                               r"        description: .+\n        type: boolean\n        default: false$")
        self.assertEqual([path.name for path in WORKFLOWS.iterdir()
                          if "terminal_latency" in workflow(path.name)], ["resume.yml"])
        measure = step(jobs(text)["measure"], "Measure terminal latency offline")
        # The nightly run has no switch, so it stays as it was.
        for switch, system, runs in ((True, "Linux", True), (True, "macOS", True), (True, "Windows", False),
                                     (False, "Linux", False), ("", "Linux", False), ("", "macOS", False)):
            with self.subTest(switch=switch, system=system):
                self.assertEqual(condition(measure, inputs_terminal_latency=switch, runner_os=system), runs)
        # The sizes need a folder that nothing was built in, and leave the base's
        # program there. So this builds the one that ships in a folder of its own.
        self.assertEqual(re.findall(r"(?m)^          (.+)$", measure), [
            'cargo build --locked --profile ship --bin axio --target-dir "$RUNNER_TEMP/latency"',
            'python3 -B scripts/terminal_latency.py "$RUNNER_TEMP/latency/ship/axio"'])
        self.assertNotIn("continue-on-error", text)

    def test_the_release_checks_all_three_platforms_before_packaging(self):
        build = jobs(workflow("release.yml"))["build"]
        self.assertIn("      fail-fast: false\n", build)
        self.assertEqual(re.findall(r"- os: (\S+)\n            target: (\S+)\n", build),
                         [("macos-latest", "aarch64-apple-darwin"), ("ubuntu-latest", "x86_64-unknown-linux-gnu"),
                          ("windows-latest", "x86_64-pc-windows-msvc")])
        self.assertLess(build.index("python -B .github/ci/verify.py"), build.index("rehearse.py build"))

    def test_release_runs_only_from_a_dispatch_on_main(self):
        text = workflow("release.yml")
        trigger = text.split("\non:\n", 1)[1].split("\npermissions:\n", 1)[0]
        self.assertEqual(re.findall(r"(?m)^  (\S+):", trigger), ["workflow_dispatch"])
        self.assertRegex(trigger, r"\n      tag:\n(        .+\n)*        required: false\n")
        self.assertNotIn("default:", trigger)
        parts = jobs(text)
        self.assertEqual(list(parts), ["preflight", "build", "desktop", "candidate", "release"])
        # The first job runs from any ref so that a wrong one fails loudly.
        self.assertNotRegex(parts["preflight"], r"(?m)^    if:")
        self.assertIn("run: python3 -B scripts/release.py check\n", parts["preflight"])
        for name, before in (("build", "preflight"), ("desktop", "preflight"),
                             ("candidate", "[build, desktop]"), ("release", "candidate")):
            self.assertIn(f"    needs: {before}\n    if: github.ref == 'refs/heads/main'", parts[name])
            for ref, tag in (("refs/heads/main", ""), ("refs/heads/main", "v1"),
                             ("refs/heads/topic", ""), ("refs/heads/topic", "v1")):
                with self.subTest(job=name, ref=ref, tag=tag):
                    self.assertEqual(condition(parts[name], github_ref=ref, inputs_tag=tag),
                                     ref == "refs/heads/main" and (name != "release" or tag != ""))
        self.assertNotRegex(text, r"always\(\)|cancelled\(\)|continue-on-error")

    def test_without_a_tag_the_release_is_a_rehearsal_that_only_reads(self):
        """It builds and checks the same. Only the job that drafts is left out,
        and no other job can write or knows how to draft."""
        parts = jobs(workflow("release.yml"))
        for name, job in parts.items():
            if name != "release":
                with self.subTest(job=name):
                    self.assertNotRegex(job, r"permissions:|gh release|git (tag|push)")
        # What is drafted is checked again by the job that drafts it.
        for name in ("Download this run's archives and build records",
                     "Check each archive against its build record"):
            self.assertEqual(step(parts["candidate"], name).rstrip(),
                             step(parts["release"], name).rstrip())
        # A rehearsal must never take the place of a release that waits.
        group = re.search(r"\n  group: \$\{\{ (.+) \}\}\n", workflow("release.yml"))[1]
        self.assertEqual(evaluate(group, inputs_tag="v1"), "release")
        self.assertEqual(evaluate(group), "rehearsal")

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

    def test_the_release_checks_what_it_built_and_keeps_only_a_complete_set(self):
        text = workflow("release.yml")
        parts = jobs(text)
        # In this order, and none may be left out or fail quietly.
        build = parts["build"].split("    steps:\n", 1)[1]
        self.assertEqual(re.findall(r"(?m)^      - (?:name: (.+)|uses: actions/(checkout)@.+)$", build), [
            ("", "checkout"), ("Check repository privacy", ""), ("Verify workspace", ""),
            ("Package and test the extracted executable offline", ""),
            ("Package the Mac app, test it offline and open it", ""),
            ("Keep the archives and their build records", "")])
        self.assertIn("          fetch-depth: 0\n", build)
        privacy = step(build, "Check repository privacy")
        self.assertIn("if: runner.os == 'Linux'\n", privacy)
        self.assertIn("python3 -B -m unittest discover -s .github/ci\n", privacy)
        self.assertIn("python3 -B .github/ci/privacy.py\n", privacy)
        self.assertEqual(step(build, "Verify workspace").strip(), "run: python -B .github/ci/verify.py")
        pack = step(build, "Package and test the extracted executable offline")
        self.assertNotIn(" if:", pack)
        self.assertIn("          EXPECTED_TARGET: ${{ matrix.target }}\n", pack)
        self.assertIn("run: python -B scripts/rehearse.py build candidate\n", pack)
        app = step(build, "Package the Mac app, test it offline and open it")
        self.assertIn("python3 -B scripts/rehearse.py desktop candidate --check-launch\n", app)
        self.assertIn("if: runner.os == 'macOS'\n", app)
        self.assertIn("./apps/desktop/fetch.sh\n", app)
        keep = step(parts["build"], "Keep the archives and their build records")
        self.assertIn("name: axio-${{ matrix.target }}\n", keep)
        self.assertIn("path: candidate/\n", keep)
        self.assertIn("if-no-files-found: error\n", keep)
        fetch = step(parts["release"], "Download this run's archives and build records")
        self.assertIn("pattern: axio-*\n", fetch)
        self.assertIn("merge-multiple: true\n", fetch)
        self.assertIn("runs-on: ubuntu-latest\n", parts["release"])
        self.assertLess(parts["candidate"].index("rehearse.py index candidate"),
                        parts["candidate"].index("name: candidate\n"))

    def test_a_repeat_keeps_what_passed_and_never_mixes_runs(self):
        """"Re-run failed jobs" leaves the files of the jobs that passed. A
        repeated job must replace its own, and nothing may come from another run."""
        text = workflow("release.yml")
        self.assertNotIn("run_attempt", text)
        uploads = [part for part in re.split(r"(?m)^      - ", text) if "actions/upload-artifact@" in part]
        self.assertEqual(len(uploads), 2)
        for upload in uploads:
            self.assertIn("          overwrite: true\n", upload)
        # The upload comes last, so a job that failed has left no new files.
        self.assertTrue(jobs(text)["build"].split("      - ")[-1].startswith("name: Keep the archives"))
        # Without these the action reads only the run it belongs to.
        self.assertNotRegex(text, r"run-id:|github-token:|repository:|digest-mismatch:")

    def test_hosted_jobs_never_sign_or_claim_a_signature(self):
        text = workflow("release.yml").lower()
        self.assertNotRegex(text.replace("unsigned", ""), r"sign|notari[sz]|gpg|attest|certificate|staple")
        self.assertNotIn("secrets.", text)
        # The build signs locally only, and the packager never signs.
        root = WORKFLOWS.parents[1]
        build = (root / "apps/desktop/build.sh").read_text(encoding="utf-8")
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
        self.assertEqual(commands[-1][-2:], [".github/ci/side_by_side.py", "scripts"])
