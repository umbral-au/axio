"""Synthetic archives only. Hosted jobs exercise the actual binaries."""
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import mac_app
import notices
import rehearse


# Looks both functions up as Rust's library does, through the table of
# addresses that the linker fills in. A linker may answer other ways differently.
PROBE = """
fn main() {
    let (spawnp, getpid): (usize, usize);
    unsafe {
        std::arch::asm!(
            ".weak pidfd_spawnp",
            ".weak pidfd_getpid",
            "mov {spawnp}, qword ptr [rip + pidfd_spawnp@GOTPCREL]",
            "mov {getpid}, qword ptr [rip + pidfd_getpid@GOTPCREL]",
            spawnp = out(reg) spawnp,
            getpid = out(reg) getpid,
        );
    }
    println!("{spawnp:#x} {getpid:#x}");
}
"""


class Rehearsal(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.out = self.root / "out"
        self.file = self.root / "binary"
        self.file.write_bytes(b"fixture")
        self.file.chmod(0o644)
        self.file.with_name(notices.NAME).write_bytes(b"licences")
        self.sha = "a" * 40
        self.run_id = 49

    def package(self, target, sha=None):
        return rehearse.package(self.file, self.out, target, sha or self.sha, self.run_id)

    def package_all(self):
        """Every file of a release. The Mac app here is only a stand-in."""
        for target in rehearse.TARGETS:
            self.package(target)
        archive = self.out / rehearse.filename(rehearse.DESKTOP)
        archive.write_bytes(b"app")
        rehearse.keep_record(archive, rehearse.DESKTOP, self.sha, self.run_id)

    def test_every_archive_round_trips_and_matches_the_index(self):
        self.package_all()
        for target in rehearse.TARGETS:
            archive = self.out / rehearse.filename(target)
            binary = rehearse.unpack(archive, self.root / target, target)
            self.assertEqual(binary.read_bytes(), b"fixture")
            self.assertEqual(binary.name, "axio.exe" if target.startswith("x86_64-pc") else "axio")
            self.assertEqual(binary.with_name(notices.NAME).read_bytes(), b"licences")
        rehearse.index(self.out, self.sha, self.run_id)
        result = json.loads((self.out / "release.json").read_text())
        self.assertEqual(result["repository"], "umbral-au/axio")
        self.assertEqual(result["tag"], "v0.1.0-alpha.3")
        self.assertEqual(result["commit"], self.sha)
        self.assertEqual(result["status"], "unsigned-rehearsal")
        self.assertEqual([asset["name"] for asset in result["assets"]], [
            "axio-0.1.0-alpha.3-aarch64-apple-darwin.tar.gz",
            "axio-0.1.0-alpha.3-x86_64-unknown-linux-gnu.tar.gz",
            "axio-0.1.0-alpha.3-x86_64-pc-windows-msvc.zip",
            "axio-desktop-0.1.0-alpha.3-aarch64-apple-darwin.zip"])
        for line in (self.out / "SHA256SUMS").read_text().splitlines():
            digest, name = line.split()
            self.assertEqual(digest, rehearse.digest(self.out / name))

    def test_nothing_is_packaged_without_its_licences(self):
        self.file.with_name(notices.NAME).unlink()
        for target in rehearse.TARGETS:
            with self.subTest(target=target), self.assertRaises(FileNotFoundError):
                self.package(target)
            self.assertFalse((self.out / f"{target}.json").exists())

    def test_a_linux_file_for_newer_systems_only_is_refused(self):
        """These lines are what readelf says about 0.1.0-alpha.2, and more."""
        def says(*names):
            lines = "".join(f"  0x0{i}0:   Name: {name}  Flags: none  Version: {i}\n"
                            for i, name in enumerate(names))
            answer = subprocess.CompletedProcess([], 0, stdout=(
                "Version symbols section '.gnu.version' contains 2 entries:\n"
                "  000:   0 (*local*)       3 (GLIBC_2.99)\n"
                "Version needs section '.gnu.version_r' contains 1 entry:\n"
                f"  000000: Version: 1  File: libc.so.6  Cnt: {len(names)}\n{lines}"))
            return patch.object(rehearse.subprocess, "run", return_value=answer)

        for names in (["GLIBC_2.2.5", "GLIBC_2.34"], ["GLIBC_2.35", "OPENSSL_3.0.0", "GCC_4.2.0"]):
            with self.subTest(names=names), says(*names):
                rehearse.check_linux(self.file)
        for name in ("GLIBC_2.36", "GLIBC_2.39", "GLIBC_2.100", "GLIBC_3.0", "GLIBC_ABI_DT_RELR",
                     "OPENSSL_3.2.0", "GCC_14.0.0", "OTHER_1.0"):
            with self.subTest(name=name), says("GLIBC_2.34", name), \
                    self.assertRaisesRegex(ValueError, f"too new for .*{name}"):
                rehearse.check_linux(self.file)
        with says(), self.assertRaisesRegex(ValueError, "readelf named no versions"):
            rehearse.check_linux(self.file)

    @unittest.skipUnless(sys.platform == "linux" and shutil.which("readelf"), "needs readelf on Linux")
    def test_the_real_readelf_names_what_a_program_needs(self):
        with patch.dict(rehearse.NEWEST, GLIBC=(2, 0)), \
                self.assertRaisesRegex(ValueError, r"too new for .*GLIBC_2\."):
            rehearse.check_linux(Path(sys.executable).resolve())

    def test_only_a_packed_linux_command_is_checked_for_older_systems(self):
        for target in rehearse.TARGETS:
            with self.subTest(target=target), patch.object(notices, "check"), \
                    patch.object(notices, "collect", return_value="written for this build"), \
                    patch.object(rehearse, "check_linux", side_effect=ValueError("too new")) as check, \
                    patch.object(rehearse, "smoke") as smoke:
                if target == rehearse.LINUX:
                    with self.assertRaisesRegex(ValueError, "too new"):
                        rehearse.command(self.file, self.out, target, self.sha, self.run_id)
                    smoke.assert_not_called()
                else:
                    rehearse.command(self.file, self.out, target, self.sha, self.run_id)
                    check.assert_not_called()

    def test_only_the_linux_command_is_linked_for_older_systems(self):
        base = ["cargo", "rustc", "--locked", "--profile", "ship", "-p", "axio", "--bin", "axio"]
        for target in rehearse.TARGETS:
            with self.subTest(target=target):
                extra = rehearse.build(target)[len(base):]
                self.assertEqual(rehearse.build(target)[:len(base)], base)
                if target != rehearse.LINUX:
                    self.assertEqual(extra, [])
                    continue
                self.assertEqual(extra[:2], ["--", "-C"])
                script = Path(extra[2].removeprefix("link-arg="))
                self.assertTrue(script.is_file())
                self.assertEqual(len(extra), 3)

    @unittest.skipUnless(shutil.which("cargo"), "asks Cargo")
    def test_cargo_finds_the_command_from_the_root(self):
        """Before it compiles anything, Cargo says which package lacks a feature."""
        for target in rehearse.TARGETS:
            with self.subTest(target=target):
                cargo, rustc, *rest = rehearse.build(target)
                asked = subprocess.run(
                    [cargo, rustc, "--features", "no-such-feature", "--target-dir",
                     self.root / "target", *rest],
                    cwd=rehearse.ROOT, capture_output=True, text=True, encoding="utf-8")
                self.assertIn("the package 'axio' does not contain this feature: no-such-feature",
                              asked.stderr)

    @unittest.skipUnless((platform.system(), platform.machine()) == ("Linux", "x86_64"),
                         "links and runs a program for Linux on x86-64, the only Linux release")
    def test_the_linker_makes_what_older_systems_lack_missing(self):
        """The release's own build command, with a small program in place of axio.
        Any other address than 0 looks like a function, and calling it crashes."""
        cargo = (rehearse.ROOT / "Cargo.toml").read_text(encoding="utf-8")
        profile = re.search(r"(?ms)^\[profile\.ship\]\n.*?(?=^\[|\Z)", cargo)[0]
        package = '[package]\nname = "axio"\nversion = "0.0.0"\n'
        for name, text in (("Cargo.toml", f'{package}edition = "2024"\n\n{profile}'),
                           ("Cargo.lock", f"version = 4\n\n[{package.replace(']', ']]', 1)}"),
                           ("src/main.rs", PROBE)):
            (self.root / name).parent.mkdir(exist_ok=True)
            (self.root / name).write_text(text, encoding="utf-8")
        cargo, rustc, *rest = rehearse.build(rehearse.LINUX)
        # From the checkout, so its toolchain and settings count here too.
        subprocess.run([cargo, rustc, "--quiet", "--manifest-path", self.root / "Cargo.toml",
                        "--target-dir", self.root / "target", *rest],
                       cwd=rehearse.ROOT, check=True)
        found = subprocess.run([self.root / "target/ship/axio"], check=True, capture_output=True,
                               text=True).stdout
        self.assertEqual(found, "0x0 0x0\n", "scripts/older-linux.ld needs Rust's own linker.")

    def test_an_archive_with_other_files_is_refused(self):
        for target in rehearse.TARGETS:
            archive = self.package(target)
            if archive.suffix == ".zip":
                with zipfile.ZipFile(archive, "a") as bundle:
                    bundle.write(self.file, "extra")
            else:
                with tarfile.open(archive, "w:gz") as bundle:
                    for name in ("axio", "LICENSE", notices.NAME, "extra"):
                        source = rehearse.ROOT / name if name == "LICENSE" else self.file
                        entry = bundle.gettarinfo(source, name)
                        entry.mode = 0o755
                        with source.open("rb") as stream:
                            bundle.addfile(entry, stream)
            with self.subTest(target=target), \
                    self.assertRaisesRegex(ValueError, "unexpected archive contents"):
                rehearse.unpack(archive, self.root / target, target)
        archive = self.root / "app.zip"
        mac_app.pack(self.app(), archive, rehearse.VERSION, self.sha)
        with zipfile.ZipFile(archive, "a") as bundle:
            bundle.write(self.file, f"{mac_app.NAME}/extra")
        with self.assertRaisesRegex(ValueError, "unexpected archive contents"):
            mac_app.unpack(archive, self.root / "app")

    def test_the_packed_command_must_list_every_dependency(self):
        target = next(iter(rehearse.TARGETS))
        with patch.object(notices, "collect", return_value="written for this build") as collect, \
                patch.object(notices, "check") as check, patch.object(rehearse, "smoke") as smoke:
            rehearse.command(self.file, self.out, target, self.sha, self.run_id)
            collect.assert_called_once_with(["axio"], target)
            check.assert_called_once_with("written for this build", ["axio"], target)
            check.side_effect = ValueError("The notices leave out serde 1.0.0.")
            smoke.reset_mock()
            with self.assertRaisesRegex(ValueError, "leave out serde"):
                rehearse.command(self.file, self.out, target, self.sha, self.run_id)
            smoke.assert_not_called()

    def app(self):
        """A stand-in app, where the build script leaves the real one."""
        app = self.root / "ship" / mac_app.APP
        for name in (mac_app.PROGRAM, mac_app.ENGINE, *mac_app.PARTS):
            (app / name).parent.mkdir(parents=True, exist_ok=True)
            (app / name).write_bytes(b"fixture" if name == mac_app.ENGINE else name.encode())
        return app

    def test_the_packed_app_must_list_every_dependency(self):
        self.app()
        self.out.mkdir()
        run = subprocess.run

        def built(argv, **options):
            return None if argv[0] == "./apps/desktop/build.sh" else run(argv, **options)

        with patch.dict(rehearse.os.environ, CARGO_TARGET_DIR=str(self.root)), \
                patch.object(rehearse.subprocess, "run", built), patch.object(mac_app, "check"), \
                patch.object(notices, "check") as check:
            rehearse.desktop(self.file, self.out, self.sha, self.run_id)
            check.assert_called_once_with(mac_app.NOTICES, ["axio-desktop", "axio"], rehearse.MAC)
            check.side_effect = ValueError("The notices leave out gpui 0.3.0.")
            with self.assertRaisesRegex(ValueError, "leave out gpui"):
                rehearse.desktop(self.file, self.out, self.sha, self.run_id)

    def test_the_app_and_its_folder_carry_the_same_licences(self):
        app = self.app()
        archive = self.root / "app.zip"
        mac_app.pack(app, archive, rehearse.VERSION, self.sha)
        top = mac_app.unpack(archive, self.root / "unpacked").parent
        self.assertEqual({path.name for path in top.iterdir()},
                         {mac_app.APP, "LICENSE", "README.txt", notices.NAME})
        self.assertEqual((top / notices.NAME).read_text(encoding="utf-8"), mac_app.NOTICES)
        for name in mac_app.PARTS:
            with self.subTest(name=name):
                data = (app / name).read_bytes()
                (app / name).unlink()
                with self.assertRaisesRegex(ValueError, f"has no {name}"):
                    mac_app.pack(app, archive, rehearse.VERSION, self.sha)
                (app / name).write_bytes(data)

    def test_checksums_are_in_the_sha256sum_format(self):
        self.package_all()
        rehearse.index(self.out, self.sha, self.run_id)
        names = [rehearse.filename(target) for target in rehearse.ASSETS]
        expected = "".join(f"{rehearse.digest(self.out / name)}  {name}\n" for name in names)
        self.assertEqual((self.out / "SHA256SUMS").read_bytes(), expected.encode("ascii"))
        tool = shutil.which("sha256sum") or shutil.which("shasum")
        if tool:
            algorithm = ["-a", "256"] if Path(tool).stem == "shasum" else []
            subprocess.run([tool, *algorithm, "--check", "SHA256SUMS"], cwd=self.out,
                           check=True, capture_output=True)

    def smoke(self, target, fault=None):
        calls = []
        suffix = Path(rehearse.TARGETS[target]).suffix

        def run(argv, *, env, **kwargs):
            binary, *args = argv
            calls.append((binary.name, args))
            self.assertEqual(binary.read_bytes(), b"fixture")
            home = Path(env["HOME"])
            self.assertEqual(env["USERPROFILE"], str(home))
            self.assertNotEqual(Path(kwargs["cwd"]), home)
            self.assertNotIn("OPENAI_API_KEY", env)
            self.assertIn("AXIO_DEV_SCRIPT", env)
            if args == ["config", "get", "model", "--json"]:
                settings = Path(env["AXIO_DIR"]) / "user-settings.json"
                model = json.loads(settings.read_text(encoding="utf-8"))["model"]
                if fault == "wrong_settings" and binary.stem == "axio-alpha":
                    model = "openai:other"
                if fault == "ignored_switch":
                    model = "openai:trial"
                if fault == "wrong_recovery" and binary.stem == "axio":
                    model = "openai:other"
                if fault == "extra_data" and model == "openai:other":
                    (settings.parent / "sessions").mkdir()
                if fault == "modified_settings":
                    settings.write_bytes(settings.read_bytes() + b"\n")
                layer = "environment" if fault == "wrong_layer" else "user"
                output = json.dumps(dict(key="model", value=model, layer=layer))
            elif args == ["--version"]:
                output = f"axio {rehearse.VERSION} ({self.sha})"
            elif args == ["--help"]:
                output = "Usage: axio " if fault == "wrong_channel" else f"Usage: {binary.stem} "
            else:
                output = "Hello from the script.\n"
                data = Path(env["AXIO_DIR"])
                self.assertNotEqual(data, home / ".axio")
                logs = data / "sessions"
                logs.mkdir(parents=True, exist_ok=True)
                log = logs / "one.jsonl"
                if "--continue" in args:
                    self.assertTrue(log.exists())
                    if args[-1] == "recovered":
                        self.assertEqual(binary.name, "axio" + suffix)
                        self.assertFalse((home / ".cargo" / "bin" / ("axio-alpha" + suffix)).exists())
                        if fault == "lost_history":
                            log.write_bytes(b"")
                    else:
                        self.assertEqual(binary.name, "axio-alpha" + suffix)
                    for name in ("axio", "ax"):
                        self.assertTrue((home / ".cargo" / "bin" / (name + suffix)).is_file())
                    if fault == "replace":
                        (binary.parent / ("ax" + suffix)).write_bytes(b"changed")
                    if fault == "legacy":
                        (home / ".axio" / "extra").touch()
                    if fault == "truncate":
                        log.write_bytes(b"")
                    if fault == "wrong_prompt":
                        args[-1] = "unexpected"
                    if fault == "failed_resume":
                        output = "unexpected reply"
                    if fault == "split":
                        log = logs / "two.jsonl"
                with log.open("a", encoding="utf-8") as stream:
                    print(json.dumps(dict(kind="prompt", body=dict(text=args[-1]))), file=stream)
            return rehearse.subprocess.CompletedProcess(argv, 0, stdout=output)

        with patch.dict(rehearse.os.environ, OPENAI_API_KEY="synthetic"), \
                patch.object(rehearse.subprocess, "run", side_effect=run):
            archive = self.package(target)
            if fault == "different_build":
                self.file.write_bytes(b"other build")
            evidence = rehearse.smoke(archive, target, self.sha, self.run_id, self.file)
        self.assertEqual(evidence["status"], "unsigned-rehearsal")
        self.assertEqual(evidence["version"], rehearse.VERSION)
        self.assertEqual(evidence["archive"], rehearse.record(archive, target, self.sha, self.run_id))
        self.assertEqual(evidence["executable"], {
            "bytes": self.file.stat().st_size,
            "sha256": rehearse.digest(self.file),
        })
        self.assertNotIn(str(self.root), json.dumps(evidence))
        self.assertIn(("axio-alpha" + suffix, ["config", "get", "model", "--json"]), calls)
        self.assertIn(("axio-alpha" + suffix, ["ask", "--continue", "again"]), calls)
        self.assertIn(("axio" + suffix, ["ask", "--continue", "recovered"]), calls)

    def test_renamed_candidate_continues_beside_existing_commands(self):
        for target in rehearse.TARGETS:
            with self.subTest(target=target):
                self.smoke(target)

    def test_rehearsal_detects_wrong_or_modified_user_settings(self):
        for fault in ("wrong_settings", "modified_settings", "ignored_switch",
                      "wrong_layer", "wrong_recovery", "extra_data"):
            with self.subTest(fault=fault), self.assertRaisesRegex(ValueError, "user settings"):
                self.smoke(next(iter(rehearse.TARGETS)), fault)

    def test_rehearsal_rejects_replacement_data_changes_and_split_sessions(self):
        failures = {
            "wrong_channel": "launcher help",
            "replace": "existing commands",
            "legacy": "existing commands",
            "split": "original session",
            "truncate": "original session",
            "lost_history": "original session",
            "wrong_prompt": "unexpected prompt history",
            "failed_resume": "offline continuation failed",
            "different_build": "packaged executable differs",
        }
        for fault, reason in failures.items():
            with self.subTest(fault=fault), self.assertRaisesRegex(ValueError, reason):
                self.smoke(next(iter(rehearse.TARGETS)), fault)

    def test_interrupted_extraction_is_left_alone_and_a_fresh_retry_works(self):
        for target, name in rehearse.TARGETS.items():
            with self.subTest(target=target):
                archive = self.package(target)
                partial = self.root / target
                partial.mkdir()
                (partial / name).write_bytes(b"incomplete")
                with self.assertRaises(FileExistsError):
                    rehearse.unpack(archive, partial, target)
                self.assertEqual((partial / name).read_bytes(), b"incomplete")
                rehearse.verify(self.out, target, self.sha, self.run_id)
                retry = rehearse.unpack(archive, self.root / (target + "-retry"), target)
                self.assertEqual(retry.read_bytes(), self.file.read_bytes())

    def test_missing_mixed_or_modified_files_cannot_be_indexed(self):
        for target in rehearse.ASSETS:
            archive = self.out / rehearse.filename(target)
            record = self.out / f"{target}.json"
            other = next(name for name in rehearse.ASSETS if name != target)

            def another_system():
                record.write_bytes((self.out / f"{other}.json").read_bytes())
                archive.write_bytes((self.out / rehearse.filename(other)).read_bytes())

            for fault, change, reason in (
                    ("no file", archive.unlink, "missing candidate"),
                    ("no record", record.unlink, "missing candidate"),
                    ("another commit", lambda: rehearse.keep_record(
                        archive, target, "b" * 40, self.run_id), "candidate mismatch.*commit"),
                    ("another run", lambda: rehearse.keep_record(
                        archive, target, self.sha, self.run_id + 1), "candidate mismatch.*run"),
                    ("another system", another_system, "candidate mismatch.*target"),
                    ("an old record beside a new file",
                     lambda: archive.write_bytes(archive.read_bytes()[::-1]),
                     "candidate mismatch.*sha256"),
                    ("half a file", lambda: archive.write_bytes(
                        archive.read_bytes()[:archive.stat().st_size // 2]),
                     "candidate mismatch.*bytes"),
                    ("half a record", lambda: record.write_bytes(record.read_bytes()[:40]),
                     "candidate mismatch"),
                    ("an empty record", lambda: record.write_bytes(b""), "candidate mismatch")):
                self.package_all()
                change()
                with self.subTest(target=target, fault=fault), \
                        self.assertRaisesRegex(ValueError, reason) as refused:
                    rehearse.index(self.out, self.sha, self.run_id)
                self.assertIn(f"for {target}", str(refused.exception))
        self.assertFalse((self.out / "release.json").exists())

    def test_a_file_that_belongs_to_no_record_is_refused(self):
        """The draft takes files by pattern, so one too many would join it."""
        for name in ("axio-0.1.0-alpha.2-x86_64-unknown-linux-gnu.tar.gz", "SHA256SUMS", "folder"):
            self.package_all()
            extra = self.out / name
            extra.mkdir() if name == "folder" else extra.write_bytes(b"left over")
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, f"unexpected .*{name}"):
                rehearse.index(self.out, self.sha, self.run_id)
            self.assertFalse((self.out / "release.json").exists())
            extra.rmdir() if name == "folder" else extra.unlink()

    def test_files_from_several_attempts_of_one_run_belong_together(self):
        self.package_all()
        self.file.write_bytes(b"built again on the second attempt")
        self.package(rehearse.MAC)
        rehearse.index(self.out, self.sha, self.run_id)
        self.assertTrue((self.out / "release.json").is_file())

    def test_a_job_on_another_system_than_asked_for_builds_nothing(self):
        host = rehearse.notices.host()
        head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=rehearse.ROOT, check=True,
                              capture_output=True, text=True).stdout.strip()
        other = next(target for target in rehearse.TARGETS if target != host)
        done = subprocess.run(
            [sys.executable, "-B", str(rehearse.ROOT / "scripts/rehearse.py"), "build", str(self.out)],
            cwd=rehearse.ROOT, env=dict(os.environ, GITHUB_SHA=head, GITHUB_RUN_ID="49",
                                        EXPECTED_TARGET=other),
            capture_output=True, text=True, encoding="utf-8")
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("unexpected runner architecture", done.stderr)
        self.assertFalse(self.out.exists())

    def test_only_the_approved_version_can_be_packaged(self):
        rehearse.check_version()
        rehearse.check_version("0.1.0-alpha.3")
        for version in ("0.1.0-alpha.2", "0.1.0-alpha.4", "0.1.0-alpha.30", "0.1.0", ""):
            with self.subTest(version=version), \
                    self.assertRaisesRegex(SystemExit, "may package only 0.1.0-alpha.3"):
                rehearse.check_version(version)

    def test_the_command_refuses_another_version_or_checkout_before_it_builds(self):
        """Run the script itself, from a copy whose Cargo version is wrong."""
        head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=rehearse.ROOT, check=True,
                              capture_output=True, text=True).stdout.strip()
        copy = self.root / "copy"
        for name in ("scripts/rehearse.py", "scripts/mac_app.py", "scripts/notices.py", "apps/desktop/package.py"):
            (copy / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(rehearse.ROOT / name, copy / name)
        cargo = (rehearse.ROOT / "apps/cli/Cargo.toml").read_text(encoding="utf-8")
        (copy / "apps/cli").mkdir(parents=True)
        for version, sha, reason in (
                ("0.1.0-alpha.1", head, "may package only 0.1.0-alpha.3, but Cargo says 0.1.0-alpha.1"),
                (rehearse.CANDIDATE, "b" * 40, "not the dispatched commit")):
            (copy / "apps/cli/Cargo.toml").write_text(
                cargo.replace(rehearse.CANDIDATE, version), encoding="utf-8")
            for action in ("build", "desktop", "index"):
                with self.subTest(version=version, action=action):
                    done = subprocess.run(
                        [sys.executable, "-B", str(copy / "scripts/rehearse.py"), action, str(self.out)],
                        cwd=rehearse.ROOT, env=dict(os.environ, GITHUB_SHA=sha),
                        capture_output=True, text=True, encoding="utf-8")
                    self.assertNotEqual(done.returncode, 0)
                    self.assertIn(reason, done.stderr)
                    self.assertFalse(self.out.exists())

    def test_unapproved_target_and_revision_are_rejected(self):
        for target, sha in [("unknown", self.sha), (next(iter(rehearse.TARGETS)), "main")]:
            with self.assertRaises(ValueError):
                self.package(target, sha)

    def test_each_workspace_member_has_the_release_version(self):
        manifest = rehearse.tomllib.loads((rehearse.ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        members = [path for member in manifest["workspace"]["members"]
                   for path in rehearse.ROOT.glob(f"{member}/Cargo.toml")]
        self.assertGreater(len(members), 5)
        for member in members:
            with self.subTest(member=member):
                source = member.read_text(encoding="utf-8")
                self.assertEqual(rehearse.tomllib.loads(source)["package"]["version"], rehearse.VERSION)
        desktop = (rehearse.ROOT / "apps/desktop/Cargo.toml").read_text(encoding="utf-8")
        self.assertEqual(rehearse.tomllib.loads(desktop)["package"]["version"], rehearse.VERSION)

    def test_hosted_rehearsal_keeps_executables_on_the_build_host(self):
        workflow = (rehearse.ROOT / ".github/workflows/rehearse.yml").read_text(encoding="utf-8")
        self.assertNotIn("upload-artifact", workflow)
        self.assertNotIn("download-artifact", workflow)
        self.assertNotIn("actions/cache", workflow)
        self.assertIn("scripts/rehearse.py build", workflow)
        for target in rehearse.TARGETS:
            self.assertEqual(workflow.count(f"target: {target}"), 1)

    def test_each_host_rejects_archive_changes_after_packaging(self):
        target = next(iter(rehearse.TARGETS))
        archive = self.package(target)
        archive.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "candidate mismatch"):
            rehearse.verify(self.out, target, self.sha, self.run_id)
