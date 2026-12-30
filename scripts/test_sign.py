"""Stand-in programs, a fake Apple and a fake GitHub. Nothing here signs or
contacts either.

The last class runs this Mac's own codesign on throwaway local signatures.
"""
import ast
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import mac_app
import notices
import rehearse
import sign

SHA = "a" * 40
RUN = 49
TEAM = "TEAM123456"
SEAL = b"\nsigned by "
CHANGELOG = f"## {rehearse.VERSION} (1 January 2027)\n\nThe second alpha.\n"


class GitHub:
    """What GitHub says about the release run that built a candidate."""

    def __init__(self, candidate):
        self.run = dict(path=".github/workflows/release.yml", event="workflow_dispatch",
                        head_branch="main", head_sha=SHA, status="completed",
                        conclusion="success", run_attempt=2,
                        repository=dict(full_name=rehearse.REPOSITORY))
        hosts = ("macos-latest", "ubuntu-latest", "windows-latest")
        names = ["preflight", "release", *(f"build ({host}, {target})"
                                           for host, target in zip(hosts, rehearse.TARGETS))]
        self.jobs = [dict(id=i, name=name, conclusion="success") for i, name in enumerate(names)]
        records = {target: rehearse.verify(candidate, target, json.loads(
            (candidate / f"{target}.json").read_text(encoding="utf-8"))["commit"], RUN)
            for target in rehearse.ASSETS}
        self.logs = {}
        for job in self.jobs[2:]:
            target = job["name"].split(", ")[1].rstrip(")")
            lines = ["Compiling {x}", json.dumps(dict(status="unsigned-rehearsal",
                                                      archive=records[target])), "{", "[1]"]
            if target == rehearse.MAC:
                lines.append(json.dumps(records[rehearse.DESKTOP]))
            self.logs[job["id"]] = lines
        self.silent = ""

    def __call__(self, args):
        assert args[1:3] in (["api", args[2]], ["run", "view"]), args
        text = " ".join(args)
        if self.silent and self.silent in text:
            return False, ""
        if args[1] == "run":
            assert args[3:5] == ["--repo", rehearse.REPOSITORY] and args[-1] == "--log", args
            name = self.jobs[int(args[args.index("--job") + 1])]["name"]
            log = self.logs[int(args[args.index("--job") + 1])]
            return True, "".join(f"{name}\tStep\t2027-01-01T00:00:00.0000000Z {line}\n"
                                 for line in log)
        base = f"repos/{rehearse.REPOSITORY}/actions/runs/{RUN}"
        if args[2] == base:
            return True, json.dumps(self.run)
        assert args[2] == f"{base}/attempts/2/jobs?per_page=100", args
        return True, json.dumps(dict(jobs=self.jobs))


class Apple:
    """Signatures are a last line in a program. Approval is a list of digests."""

    def __init__(self, team=TEAM, answer="Accepted", staples=True, grants=None):
        self.team, self.answer, self.staples = team, answer, staples
        # What each signed file may do, by its name. `grants` replaces it.
        self.allowed, self.grants = {}, grants or {}
        self.approved = set()
        self.calls = []
        self.github = None
        # How often each step fails before it works.
        self.lost = {}

    def count(self, *words):
        return sum(call[1:1 + len(words)] == list(words) for call in self.calls)

    @staticmethod
    def program(path):
        return path / mac_app.PROGRAM if path.suffix == ".app" else path

    def signer(self, path):
        return self.program(path).read_bytes().partition(SEAL)[2].decode()

    def codesign(self, args, path):
        program = self.program(path)
        body = program.read_bytes().partition(SEAL)[0]
        if "--sign" in args:
            who = args[args.index("--sign") + 1]
            program.write_bytes(body + SEAL + (b"-" if who == "-" else self.team.encode()))
            if who != "-":
                self.allowed[path.name] = Path(args[args.index("--entitlements") + 1]).read_text(
                    encoding="utf-8") if "--entitlements" in args else ""
            if path.suffix == ".app":
                (path / "Contents/_CodeSignature").mkdir(exist_ok=True)
                (path / "Contents/_CodeSignature/CodeResources").write_bytes(b"seal")
            return True
        if "--remove-signature" in args:
            program.write_bytes(body)
            return True
        if "--check-notarization" in args:
            return rehearse.digest(program) in self.approved
        wanted = re.search(r'subject\.OU\] = "(\w+)"', " ".join(args))[1]
        return self.signer(path) == wanted

    def __call__(self, *args):
        args = [str(arg) for arg in args]
        self.calls.append(args)
        path, out = Path(args[-1]), ""
        if self.lost.get(step := " ".join(args[1:3]), 0):
            self.lost[step] -= 1
            return subprocess.CompletedProcess(args, 1, stdout="", stderr="connection lost")
        if args[0] == "gh":
            done, out = self.github(args)
        elif args[:2] == ["codesign", "--display"]:
            assert args[2:5] == ["--entitlements", "-", "--xml"], args
            done, out = True, self.grants.get(path.name, self.allowed.get(path.name, ""))
        elif args[0] == "codesign":
            done = self.codesign(args, path)
        elif args[0] == "ditto":
            shutil.make_archive(str(path.with_suffix("")), "zip", args[-2])
            done = path.is_file()
        elif args[1:3] == ["notarytool", "submit"]:
            with tempfile.TemporaryDirectory() as temp:
                shutil.unpack_archive(args[3], temp)
                if self.answer == "Accepted":
                    self.approved |= {rehearse.digest(p) for p in Path(temp).rglob("*") if p.is_file()}
            done, out = True, json.dumps(dict(id="synthetic", message="Successfully uploaded file"))
        elif args[1:3] == ["notarytool", "wait"]:
            assert args[3] == "synthetic", args
            done, out = True, json.dumps(dict(id="synthetic", status=self.answer)) if self.answer else ""
        elif args[1:3] == ["stapler", "staple"]:
            if self.staples:
                (path / "Contents/CodeResources").write_bytes(b"ticket")
            done = True
        elif args[1:3] == ["stapler", "validate"]:
            done = (path / "Contents/CodeResources").is_file()
        elif args[0] == "spctl":
            done = self.signer(path) == TEAM
        else:
            raise AssertionError(f"unexpected command {args}")
        return subprocess.CompletedProcess(args, 0 if done else 1, stdout=out, stderr="refused")


class Signing(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.candidate, self.signed = self.root / "candidate", self.root / "signed"
        self.out = self.root / "out"
        self.build(self.candidate)
        self.unfinished = self.root / "signed-unfinished"
        for target, name in ((rehearse, "smoke"), (mac_app, "check"), (sign.time, "sleep")):
            patcher = patch.object(target, name)
            setattr(self, name, patcher.start())
            self.addCleanup(patcher.stop)

    def build(self, folder, engine=b"engine", inside=None, program=b"window", licences=b"licences",
              sha=SHA, run=RUN):
        """What the release run hands over, or a changed copy of it."""
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            axio = work / "axio"
            axio.with_name(notices.NAME).write_bytes(licences)
            for target in rehearse.TARGETS:
                axio.write_bytes(engine if target == rehearse.MAC else target.encode())
                rehearse.package(axio, folder, target, sha, run)
            app = work / mac_app.APP
            for name, data in ((mac_app.PROGRAM, program), (mac_app.ENGINE, inside or engine),
                               *((name, b"part") for name in mac_app.PARTS)):
                (app / name).parent.mkdir(parents=True, exist_ok=True)
                (app / name).write_bytes(data)
            self.pack(folder, app, sha, run)
        if folder == self.candidate and run == RUN:
            self.github = GitHub(folder)

    def pack(self, folder, app, sha=SHA, run=RUN):
        archive = folder / rehearse.filename(rehearse.DESKTOP)
        mac_app.pack(app, archive, rehearse.VERSION, sha)
        rehearse.keep_record(archive, rehearse.DESKTOP, sha, run)

    def sign(self, apple):
        apple.github = self.github
        with patch.object(sign, "tool", apple), patch("builtins.print") as said:
            sign.sign(RUN, self.candidate, self.signed, SHA, "Synthetic Identity",
                      "synthetic-profile")
        return " ".join(str(call.args[0]) for call in said.call_args_list)

    def ready(self, apple, team=TEAM, signed=None):
        apple.github = self.github
        with patch.object(sign, "tool", apple):
            sign.ready(RUN, self.candidate, signed or self.signed, self.out, SHA, team, CHANGELOG)

    def refused(self, reason, *args, **options):
        with self.assertRaisesRegex(ValueError, reason):
            self.ready(*args, **options)
        self.assertEqual({p.name for p in self.root.iterdir()} - {"candidate", "signed", "other"}, set())

    def test_signed_and_approved_files_are_ready(self):
        apple = Apple()
        self.sign(apple)
        self.ready(apple)
        manifest = json.loads((self.out / "release.json").read_text(encoding="utf-8"))
        self.assertEqual((manifest["status"], manifest["commit"]), ("ready", SHA))
        names = [rehearse.filename(target) for target in rehearse.ASSETS]
        self.assertEqual([asset["name"] for asset in manifest["assets"]], names)
        self.assertEqual({p.name for p in self.out.iterdir()},
                         {*names, "SHA256SUMS", "release.json", "notes.md"})
        for target in rehearse.ASSETS:
            name = rehearse.filename(target)
            source = self.signed if target in (rehearse.MAC, rehearse.DESKTOP) else self.candidate
            self.assertEqual((self.out / name).read_bytes(), (source / name).read_bytes())
            self.assertIn(f"{rehearse.digest(source / name)}  {name}\n",
                          (self.out / "SHA256SUMS").read_text(encoding="ascii"))
        notes = (self.out / "notes.md").read_text(encoding="utf-8")
        self.assertIn("signed with a Developer ID and approved by Apple", notes)
        self.assertNotIn("Not ready", notes)
        self.smoke.assert_called_once()
        self.check.assert_called_once()

    def test_signing_hardens_and_timestamps_and_submits_once(self):
        apple = Apple()
        self.sign(apple)
        signings = [call for call in apple.calls if "Synthetic Identity" in call]
        self.assertEqual([Path(call[-1]).name for call in signings], ["axio", mac_app.APP])
        for call in signings:
            self.assertEqual(call[call.index("--options") + 1], "runtime")
            self.assertIn("--timestamp", call)
        # Only the app records speech. A command it runs never needs to.
        self.assertEqual(["--entitlements" in call for call in signings], [False, True])
        self.assertEqual(plistlib.loads(apple.allowed[mac_app.APP].encode()),
                         {"com.apple.security.device.audio-input": True})
        self.assertEqual(apple.count("notarytool", "submit"), 1)

    def test_an_app_that_cannot_record_or_may_do_more_is_never_ready(self):
        """Without the entitlement, macOS keeps the microphone from a hardened app."""
        microphone = sign.ENTITLEMENTS.read_text(encoding="utf-8")
        more = plistlib.dumps({**plistlib.loads(microphone.encode()),
                               "com.apple.security.get-task-allow": True}).decode()
        for name, grants in ((mac_app.APP, ""), (mac_app.APP, more), ("axio", microphone)):
            with self.subTest(name=name, grants=grants[:9]):
                apple = Apple(grants={name: grants})
                self.sign(apple)
                self.refused(f"{name} was signed with other permissions", apple)
                shutil.rmtree(self.signed)

    def test_the_run_s_own_unsigned_files_are_never_ready(self):
        self.refused("axio has no valid Developer ID signature", Apple(), signed=self.candidate)

    def test_a_local_signature_or_another_team_is_never_ready(self):
        self.sign(Apple(team="-"))
        self.refused("no valid Developer ID signature", Apple())
        shutil.rmtree(self.signed)
        self.sign(Apple(team="OTHER12345"))
        self.refused("no valid Developer ID signature", Apple())

    def test_files_apple_has_not_approved_are_never_ready(self):
        self.sign(Apple())
        self.refused("Apple has not approved axio", Apple())

    def test_an_app_without_its_approval_attached_is_never_ready(self):
        apple = Apple(staples=False)
        self.sign(apple)
        self.refused("does not carry Apple's approval", apple)

    def test_a_refusal_from_apple_leaves_nothing_signed(self):
        for answer, reason in (("Invalid", "answered 'Invalid'.*log synthetic.*Delete"),
                               ("In Progress", "no answer"), ("", "no answer")):
            with self.subTest(answer=answer), self.assertRaisesRegex(ValueError, reason):
                self.sign(Apple(answer=answer))
            self.assertFalse(self.signed.exists())
            shutil.rmtree(self.unfinished)

    def test_a_hiccup_after_signing_keeps_the_work_and_the_same_command_goes_on(self):
        for step, submissions in (("notarytool submit", 2), ("notarytool wait", 1),
                                  ("stapler staple", 1)):
            with self.subTest(step=step):
                apple = Apple()
                apple.lost = {step: sign.TRIES if step == "stapler staple" else 1}
                with self.assertRaisesRegex(ValueError, "connection lost.*same command again"):
                    self.sign(apple)
                self.assertTrue(self.unfinished.is_dir())
                self.assertFalse(self.signed.exists())
                self.sign(apple)
                self.assertEqual(sum("Synthetic Identity" in call for call in apple.calls), 2)
                self.assertEqual(apple.count("notarytool", "submit"), submissions)
                self.assertFalse(self.unfinished.exists())
                self.ready(apple)
                shutil.rmtree(self.signed)
                shutil.rmtree(self.out)

    def test_a_full_disk_after_the_approval_keeps_the_work_too(self):
        apple = Apple()
        with patch.object(mac_app, "pack", side_effect=OSError("No space left on device")), \
                self.assertRaisesRegex(OSError, "No space left"):
            self.sign(apple)
        self.assertFalse(self.signed.exists())
        self.sign(apple)
        self.assertEqual(apple.count("notarytool", "submit"), 1)
        self.assertFalse(self.unfinished.exists())
        self.ready(apple)

    def test_the_submission_number_is_said_before_apple_answers(self):
        apple = Apple()
        self.assertIn("synthetic", self.sign(apple))
        shutil.rmtree(self.signed)
        apple.lost = {"notarytool wait": 1}
        with self.assertRaisesRegex(ValueError, "synthetic"):
            self.sign(apple)

    def test_attaching_the_approval_is_tried_again(self):
        apple = Apple()
        apple.lost = {"stapler staple": sign.TRIES - 1}
        self.sign(apple)
        self.assertEqual(apple.count("stapler", "staple"), sign.TRIES)
        self.assertEqual(self.sleep.call_count, sign.TRIES - 1)
        self.ready(apple)

    def test_a_kept_folder_that_is_not_the_same_work_is_refused(self):
        apple = Apple()
        apple.lost = {"notarytool wait": 1}
        with self.assertRaises(ValueError):
            self.sign(apple)
        for name in ("both.zip", "state.json", "built/cli/axio",
                     f"built/app/{mac_app.NAME}/{mac_app.APP}/{mac_app.PROGRAM}",
                     f"built/app/{mac_app.NAME}/{mac_app.APP}/Contents/_CodeSignature/CodeResources"):
            path = self.unfinished / name
            kept = path.read_bytes()
            for change in (lambda: path.write_bytes(b"changed"), path.unlink):
                change()
                with self.subTest(name=name), self.assertRaisesRegex(ValueError, "Delete it"):
                    self.sign(apple)
                path.write_bytes(kept)
        extra = self.unfinished / "built/cli/extra"
        extra.write_bytes(b"extra")
        with self.assertRaisesRegex(ValueError, "Delete it"):
            self.sign(apple)
        extra.unlink()
        # The same files, but from another release run.
        ours = self.candidate, self.github
        self.candidate = self.root / "other"
        self.build(self.candidate, engine=b"other engine")
        with self.assertRaisesRegex(ValueError, "Delete it"):
            self.sign(apple)
        self.candidate, self.github = ours
        self.sign(apple)
        self.ready(apple)

    def test_only_the_release_run_s_own_files_are_signed_or_ready(self):
        apple = Apple()
        self.sign(apple)
        signed = self.root / "other"
        self.signed.rename(signed)
        other = "b" * 64
        faults = [
            *((dict(run={**self.github.run, key: value}), "is not a successful release run")
              for key, value in (("path", ".github/workflows/ci.yml"), ("event", "pull_request"),
                                 ("head_branch", "topic"), ("head_sha", "b" * 40),
                                 ("status", "in_progress"), ("conclusion", "failure"),
                                 ("repository", dict(full_name="someone/axio")))),
            *((dict(jobs=[*self.github.jobs[:i], {**job, "conclusion": "skipped"},
                          *self.github.jobs[i + 1:]]), "is not a successful release run")
              for i, job in enumerate(self.github.jobs)),
            *((dict(jobs=[j for j in self.github.jobs if j is not job]),
               "is not a successful release run") for job in self.github.jobs),
            *((dict(logs={**self.github.logs, i: [
                line.replace(re.search(r'"sha256": "(\w+)"', line)[1], other)
                if "sha256" in line else line for line in log]}), "is not the file")
              for i, log in self.github.logs.items()),
            *((dict(logs={**self.github.logs, i: ["nothing"]}), "is not the file")
              for i in self.github.logs),
            *((dict(silent=silent), "GitHub did not say")
              for silent in (f"runs/{RUN}", "attempts", "--log")),
        ]
        for fault, reason in faults:
            with self.subTest(fault=fault):
                kept = dict(self.github.__dict__)
                self.github.__dict__.update(fault)
                with self.assertRaisesRegex(ValueError, reason):
                    self.sign(apple)
                self.refused(reason, apple, signed=signed)
                self.assertFalse(self.signed.exists())
                self.github.__dict__.update(kept)
        self.ready(apple, signed=signed)

    def test_files_from_another_run_of_the_same_commit_are_never_signed_or_ready(self):
        apple = Apple()
        self.sign(apple)
        for folder in (self.signed, self.candidate):
            shutil.rmtree(folder)
            self.build(folder, run=RUN + 1)
            self.refused("candidate mismatch for .*run", apple)
        shutil.rmtree(self.signed)
        with self.assertRaisesRegex(ValueError, "candidate mismatch for .*run"):
            self.sign(apple)

    def test_the_files_of_a_rehearsal_are_never_signed(self):
        """Without a tag the run succeeds, but its last job is skipped."""
        next(job for job in self.github.jobs if job["name"] == "release")["conclusion"] = "skipped"
        with self.assertRaisesRegex(ValueError, "is not a successful release run"):
            self.sign(Apple())
        self.assertFalse(self.unfinished.exists())

    def test_the_mac_app_is_compared_with_the_mac_job_s_log(self):
        mac, linux, _ = self.github.logs
        self.github.logs[linux].append(self.github.logs[mac].pop())
        with self.assertRaisesRegex(ValueError, "axio-desktop.* is not the file"):
            self.sign(Apple())

    def test_signed_files_from_another_build_are_never_ready(self):
        """Properly signed and approved, but not what the release run tested."""
        ours = self.candidate, self.github
        for fault in (dict(engine=b"other engine"), dict(program=b"other window"),
                      dict(licences=b"other licences")):
            with self.subTest(fault=fault):
                self.candidate = self.root / "other"
                self.build(self.candidate, **fault)
                apple = Apple()
                self.sign(apple)
                self.candidate, self.github = ours
                self.refused("not the ones the release run built", apple)
                shutil.rmtree(self.signed)
                shutil.rmtree(self.root / "other")

    def test_an_app_built_around_another_engine_is_never_ready(self):
        shutil.rmtree(self.candidate)
        self.build(self.candidate, inside=b"another engine")
        apple = Apple()
        self.sign(apple)
        self.refused("not the ones the release run built", apple)

    def test_a_file_added_to_the_app_is_never_ready(self):
        apple = Apple()
        self.sign(apple)
        with tempfile.TemporaryDirectory() as temp:
            app = mac_app.unpack(self.signed / rehearse.filename(rehearse.DESKTOP), Path(temp) / "app")
            (app / "Contents/Resources/extra").write_bytes(b"extra")
            self.pack(self.signed, app)
        self.refused("not the ones the release run built", apple)

    def test_missing_changed_or_mixed_files_are_never_ready(self):
        apple = Apple()
        self.sign(apple)
        for target in rehearse.ASSETS:
            mac = target in (rehearse.MAC, rehearse.DESKTOP)
            for folder in [self.candidate, *([self.signed] if mac else [])]:
                archive = folder / rehearse.filename(target)
                data, record = archive.read_bytes(), folder / f"{target}.json"
                kept = record.read_bytes()
                with self.subTest(target=target, folder=folder.name):
                    archive.write_bytes(b"changed")
                    self.refused(f"candidate mismatch for {target}", apple)
                    archive.unlink()
                    self.refused(f"missing candidate for {target}", apple)
                    archive.write_bytes(data)
                    rehearse.keep_record(archive, target, "b" * 40, RUN)
                    self.refused(f"candidate mismatch for {target}", apple)
                    record.write_bytes(kept)
        self.ready(apple)

    def test_a_program_naming_this_computer_s_home_folder_is_never_ready(self):
        shutil.rmtree(self.candidate)
        self.build(self.candidate, program=b"window " + str(Path.home()).encode())
        apple = Apple()
        self.sign(apple)
        self.refused("names this computer's home folder", apple)

    def test_a_program_that_fails_its_tests_is_never_ready(self):
        apple = Apple()
        self.sign(apple)
        for check in (self.smoke, self.check):
            check.side_effect = ValueError("wrong version")
            self.refused("wrong version", apple)
            check.side_effect = None

    def test_an_unset_team_or_an_existing_result_is_refused(self):
        apple = Apple()
        self.sign(apple)
        for team in ("", "short", 'A" or true', "TEAM123456\n"):
            with self.subTest(team=team):
                self.refused("Set AXIO_SIGNING_TEAM", apple, team=team)
        with self.assertRaisesRegex(ValueError, "already exists"):
            self.sign(apple)
        self.out.mkdir()
        with self.assertRaisesRegex(ValueError, "already exists"):
            self.ready(apple)
        self.assertEqual(list(self.out.iterdir()), [])

    def test_an_unreleased_changelog_is_never_ready(self):
        apple = Apple()
        self.sign(apple)
        with patch(f"{__name__}.CHANGELOG", CHANGELOG.replace("1 January 2027", "unreleased")):
            self.refused("still marks", apple)


class CommandLineTests(unittest.TestCase):
    def test_a_download_inside_the_checkout_is_refused_with_the_way_out(self):
        """The guide's steps once put it there, which made the checkout unclean."""
        with tempfile.TemporaryDirectory() as temp:
            for args in (["init", "-q"], ["config", "status.showUntrackedFiles", "no"]):
                subprocess.run(["git", "-C", temp, *args], check=True, capture_output=True,
                               env=dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull))
            (Path(temp) / "candidate").mkdir()
            (Path(temp) / "candidate/axio").write_bytes(b"axio")
            with patch.object(sys, "argv", ["sign.py", "sign", str(RUN), "candidate", "signed"]), \
                    patch.object(rehearse, "ROOT", Path(temp)), \
                    self.assertRaisesRegex(ValueError, "Keep the downloaded files outside it"):
                sign.main()

    def test_an_older_python_is_refused_in_a_plain_sentence(self):
        script = Path(sign.__file__)
        ast.parse(script.read_text(encoding="utf-8"), feature_version=(3, 9))
        old = "import runpy, sys; sys.version_info = (3, 10, 9); runpy.run_path(sys.argv[1])"
        done = subprocess.run([sys.executable, "-B", "-c", old, script], capture_output=True,
                              text=True, check=False)
        self.assertEqual((done.returncode, done.stdout), (1, ""))
        self.assertRegex(done.stderr, r"^Signing needs Python 3\.11 or later, and this is 3\.10\.")
        self.assertEqual(done.stderr.count("\n"), 1)

    def test_a_missing_tool_is_named(self):
        self.assertRaisesRegex(ValueError, "no-such-tool is not installed",
                               sign.must, "Could not ask.", "no-such-tool", "x")


@unittest.skipUnless(sys.platform == "darwin", "requires macOS")
class RealTools(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.program = Path(scratch.name) / "program"
        shutil.copyfile("/usr/bin/true", self.program)
        self.program.chmod(0o755)

    def codesign(self, *args):
        subprocess.run(["codesign", *args, str(self.program)], check=True, capture_output=True)

    def test_a_local_signature_and_apple_s_own_tools_are_refused(self):
        self.codesign("--force", "--sign", "-", "--timestamp=none")
        for code in (self.program, Path("/usr/bin/true")):
            with self.subTest(code=code), \
                    self.assertRaisesRegex(ValueError, "no valid Developer ID signature"):
                sign.approved(code, TEAM)

    def test_codesign_says_what_a_program_may_do(self):
        self.codesign("--force", "--sign", "-", "--timestamp=none", "--options", "runtime")
        self.assertEqual(sign.permissions(self.program), {})
        self.codesign("--force", "--sign", "-", "--timestamp=none", "--options", "runtime",
                      "--entitlements", str(sign.ENTITLEMENTS))
        self.assertEqual(sign.permissions(self.program),
                         {"com.apple.security.device.audio-input": True})

    def test_only_the_signature_is_ignored_when_comparing_programs(self):
        self.codesign("--force", "--sign", "-", "--timestamp=none")
        plain = sign.bare(self.program)
        self.codesign("--force", "--sign", "-", "--timestamp=none", "--options", "runtime",
                      "--identifier", "a.much.longer.identifier" * 40)
        self.assertEqual(sign.bare(self.program), plain)
        data = self.program.read_bytes()
        changed = data.replace(b"libSystem.B", b"libSystem.C")
        self.assertNotEqual(changed, data)
        self.program.write_bytes(changed)
        self.assertNotEqual(sign.bare(self.program), plain)


if __name__ == "__main__":
    unittest.main()
