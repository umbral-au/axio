"""Check development packages with small stand-ins for the built programs."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

DESKTOP = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(DESKTOP))
import package  # noqa: E402

POSIX = unittest.skipUnless(os.name == "posix", "requires Unix programs")
# Where src/work.rs and src/main.rs look, starting from the running program.
LAYOUTS = {
    "macos": ("Axio.app/Contents/MacOS/Axio", "Axio.app/Contents/Helpers/axio", 4),
    "linux": ("app/axio-desktop", "app/axio", 1),
    "windows": ("app/axio-desktop.exe", "app/axio.exe", 1),
}
DRAWN = f"echo '{package.REPORT}'"
HELPER = "#!/bin/sh\necho 'axio 0.0.0 (synthetic)'\n"


class PackageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        # Spaces and quotes are common in download folders.
        self.root = Path(temp.name).resolve() / "a friend's folder"
        self.root.mkdir()
        self.build = self.root / "target"
        self.debug = self.build / "debug"

    def put(self, path, text, mode=0o755):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text.encode())
        path.chmod(mode)

    def built(self, system, app="#!/bin/sh\nexit 0\n", helper=HELPER):
        if system == "macos":
            contents = self.debug / "Axio.app/Contents"
            self.put(contents / "MacOS/Axio", app)
            self.put(contents / "Helpers/axio", helper)
            self.put(contents / "Info.plist", "<plist/>", 0o644)
            self.put(contents / "_CodeSignature/CodeResources", "seal", 0o644)
        else:
            suffix = ".exe" if system == "windows" else ""
            self.put(self.debug / f"axio-desktop{suffix}", app)
            self.put(self.debug / f"axio{suffix}", helper)
        # The copy beside the build belongs to the developer.
        self.put(self.debug / "Nocturne/guide.json", "private edit", 0o644)
        self.put(self.debug / "Nocturne/private.txt", "private note", 0o644)

    def make(self, system, **options):
        return package.create(self.build, system, "arm64", "0" * 40, **options)

    def unpacked(self, archive):
        folder = self.root / "unpacked"
        package.unpack(archive, folder)
        return folder / package.FOLDER

    def test_each_package_matches_the_paths_the_app_looks_up(self):
        for system, (app, helper, levels) in LAYOUTS.items():
            with self.subTest(system=system):
                self.built(system)
                top = self.unpacked(self.make(system))
                program = top / app
                self.assertTrue(program.is_file())
                self.assertEqual((top / helper).read_text(), HELPER)
                sample = ([program] + list(program.parents))[levels] / "Nocturne"
                self.assertEqual((sample / "guide.json").read_bytes(),
                                 (DESKTOP / "Nocturne/guide.json").read_bytes())
                self.assertEqual((top / "LICENSE").read_bytes(),
                                 (DESKTOP.parents[1] / "LICENSE").read_bytes())
                self.assertIn("Copyright 1993, Geoff Kuenning",
                              (top / "Spelling list.txt").read_text(encoding="utf-8"))
                licences = (top / "Speech licences.txt").read_text(encoding="utf-8")
                for owner in ("The transcribe.cpp authors", "The ggml authors", "Silero Team",
                              "Rich Geldreich", "NVIDIA Parakeet TDT 0.6B v2", "CC BY 4.0"):
                    self.assertIn(owner, licences)
                shutil.rmtree(self.root / "unpacked")

    def test_edits_to_the_local_sample_never_enter_a_package(self):
        for system in LAYOUTS:
            with self.subTest(system=system):
                self.built(system)
                top = self.unpacked(self.make(system))
                self.assertFalse(list(top.rglob("private*")))
                for path in top.rglob("*"):
                    if path.is_file():
                        self.assertNotIn(b"private", path.read_bytes())
                shutil.rmtree(self.root / "unpacked")

    def test_archives_hold_one_folder_and_keep_programs_runnable(self):
        for system, (app, helper, _) in LAYOUTS.items():
            with self.subTest(system=system):
                self.built(system)
                archive = self.make(system)
                if system == "linux":
                    with tarfile.open(archive) as bundle:
                        entries = {e.name: e.mode for e in bundle}
                        self.assertTrue(all(e.isfile() for e in bundle))
                        self.assertEqual({(e.uid, e.gid, e.uname, e.gname) for e in bundle},
                                         {(0, 0, "", "")})
                else:
                    with zipfile.ZipFile(archive) as bundle:
                        entries = {e.filename: e.external_attr >> 16 & 0o777
                                   for e in bundle.infolist()}
                self.assertEqual({name.split("/")[0] for name in entries}, {package.FOLDER})
                for name in (app, helper):
                    self.assertEqual(entries[f"{package.FOLDER}/{name}"], 0o755)
                self.assertEqual(entries[f"{package.FOLDER}/README.txt"], 0o644)

    def test_names_and_notes_identify_the_build(self):
        self.built("linux")
        plain = self.make("linux")
        self.assertEqual(plain.name, "axio-desktop-dev-linux-arm64.tar.gz")
        self.assertEqual(plain.parent, self.build / "packages")
        voice = self.make("linux", voice=True, modified=True)
        self.assertEqual(voice.name, "axio-desktop-dev-linux-arm64-voice.tar.gz")
        notes = (self.unpacked(voice) / "README.txt").read_text(encoding="utf-8")
        self.assertIn("0" * 40 + " with local changes", notes)
        self.assertIn("No speech programs or models are included", notes)

    def test_a_missing_part_or_link_leaves_the_previous_package_alone(self):
        self.built("linux")
        archive = self.make("linux")
        before = archive.read_bytes()
        helper = self.debug / "axio"
        helper.unlink()
        with self.assertRaisesRegex(SystemExit, "axio"):
            self.make("linux")
        if os.name == "posix":
            helper.symlink_to("/bin/sh")
            with self.assertRaisesRegex(SystemExit, "link"):
                self.make("linux")
        self.assertEqual(archive.read_bytes(), before)
        self.assertEqual(list(archive.parent.iterdir()), [archive])

    def test_a_changed_archive_is_rejected(self):
        self.built("windows")
        archive = self.make("windows")
        with zipfile.ZipFile(archive, "a") as bundle:
            bundle.writestr(f"{package.FOLDER}/extra", b"")
        with self.assertRaisesRegex(SystemExit, "differs"):
            package.verify(archive, self.build, "windows", "0" * 40)

    @POSIX
    def test_portable_zip_extraction_keeps_only_programs_executable(self):
        for system in ("macos", "windows"):
            with self.subTest(system=system), patch.object(sys, "platform", "linux"):
                self.built(system)
                archive = self.root / f"{system}.zip"
                files = package.contents(self.build, system, "0" * 40)
                package.write(archive, files)
                folder = self.root / system
                package.unpack(archive, folder)
                for name, (_, mode) in files.items():
                    self.assertEqual((folder / name).stat().st_mode & 0o111, mode & 0o111, name)
                package.verify(archive, self.build, system, "0" * 40)

    def test_zip_verification_rejects_changed_permissions_even_with_identical_bytes(self):
        self.built("windows")
        archive = self.root / "changed.zip"
        files = package.contents(self.build, "windows", "0" * 40)
        name = f"{package.FOLDER}/app/axio.exe"
        files[name] = (files[name][0], 0o775)
        package.write(archive, files)
        with self.assertRaisesRegex(SystemExit, "differs"):
            package.verify(archive, self.build, "windows", "0" * 40)

    def test_the_windows_launcher_reports_failures_and_forwards_arguments(self):
        self.built("windows")
        launcher = (self.unpacked(self.make("windows")) / "Axio.cmd").read_bytes()
        self.assertEqual(launcher.count(b"\n"), launcher.count(b"\r\n"))
        self.assertIn(b'"%~dp0app\\axio-desktop.exe" %*\r\n', launcher)
        # Crashes return negative codes, which `if errorlevel 1` misses.
        self.assertNotIn(b"if errorlevel", launcher)
        self.assertIn(b"exit /b %code%\r\n", launcher)

    @POSIX
    def test_the_linux_launcher_works_from_anywhere_and_through_a_link(self):
        self.built("linux", app='#!/bin/sh\nprintf "%s|" "$0" "$@"\nexit 7\n')
        top = self.unpacked(self.make("linux"))
        link = self.root / "shortcut"
        link.symlink_to(top / "Axio")
        for launcher in (top / "Axio", link):
            run = subprocess.run([launcher, "a b", "c"], cwd="/", capture_output=True, text=True)
            self.assertEqual(run.returncode, 7)
            self.assertEqual(run.stdout, f"{top}/app/axio-desktop|a b|c|")

    @POSIX
    def test_the_packaged_helper_must_run_without_the_callers_settings(self):
        self.built("linux", helper='#!/bin/sh\n[ -z "$OPENAI_API_KEY" ] && echo "axio 1"\n')
        archive = self.make("linux")
        os.environ["OPENAI_API_KEY"] = "synthetic"
        self.addCleanup(os.environ.pop, "OPENAI_API_KEY")
        with package.opened(archive) as (top, env):
            self.assertEqual(package.helper_version(top / package.HELPERS["linux"], env), "axio 1")
        self.built("linux", helper="#!/bin/sh\necho broken >&2\nexit 1\n")
        with package.opened(self.make("linux")) as (top, env):
            with self.assertRaisesRegex(SystemExit, "helper"):
                package.helper_version(top / package.HELPERS["linux"], env)

    @POSIX
    def test_a_mac_package_is_checked_with_only_finders_folders(self):
        self.built("macos", helper='#!/bin/sh\necho "axio $PATH"\n')
        with package.opened(self.make("macos"), "macos") as (top, env):
            self.assertEqual(package.helper_version(top / package.HELPERS["macos"], env),
                             "axio /usr/bin:/bin:/usr/sbin:/sbin")
        self.built("linux")
        with package.opened(self.make("linux"), "linux") as (top, env):
            self.assertEqual(env["PATH"], os.environ["PATH"])

    def launch(self, app, system="linux", seconds=30):
        """What the launch check says about a made-up app. Nothing of it may be left."""
        self.built(system, app=f'#!/bin/sh\nkeep() {{ echo "$1" >> "$HOME/started"; }}\nkeep $$\n{app}\n')
        with package.opened(self.make(system), system) as (top, env):
            private = Path(env["HOME"])
            try:
                package.check_launch(top / package.STARTS[system], system, env, seconds=seconds)
                problem = None
            except SystemExit as error:
                problem = str(error)
            # A computer that is busy may not have started a program that hangs.
            started = private / "started"
            for process in map(int, started.read_text().split() if started.exists() else ()):
                # A reaped or orphaned program disappears once its group is stopped.
                with self.assertRaises(ProcessLookupError, msg=f"{app} was left running"):
                    for _ in range(100):
                        os.kill(process, 0)
                        package.time.sleep(0.02)
        self.assertFalse(private.exists())
        return problem

    @POSIX
    def test_the_launch_check_ends_once_the_app_has_drawn_its_window(self):
        start = package.time.monotonic()
        self.assertIsNone(self.launch(f"{DRAWN}\nsleep 60", seconds=600))
        self.assertLess(package.time.monotonic() - start, 30)
        # It has to be asked, through the file that a person opens.
        self.assertIsNone(self.launch(f'[ "$*" = "{package.ASK}" ] && {DRAWN}\nsleep 60'))

    @POSIX
    def test_the_launch_check_needs_the_report_of_the_first_window(self):
        for app, seconds, reason in (
            ("sleep 60", 1, "did not draw"),
            # Half a line, and the line in the wrong place.
            (f"printf '%s' '{package.REPORT}'; sleep 60", 1, "did not draw"),
            (f"{DRAWN} >&2; sleep 60", 1, "did not draw"),
            ("echo 'Axio drew its second window.'; sleep 60", 30, "second window"),
            (f"echo shore/project; {DRAWN}; sleep 60", 30, "shore/project"),
        ):
            with self.subTest(app=app):
                self.assertIn(reason, self.launch(app, seconds=seconds) or "")

    @POSIX
    def test_the_launch_check_requires_the_app_to_stay_open(self):
        for app, reason in (("exit 0", "closed with code 0"), ("exit 1", "closed with code 1"),
                            ("echo 'no graphics device' >&2; exit 1", "no graphics device")):
            for before in ("", f"{DRAWN}; "):
                with self.subTest(app=before + app):
                    self.assertIn(reason, self.launch(before + app) or "")
        self.assertIn("closed with code -", self.launch(f"{DRAWN}; kill -SEGV $$") or "")
        # The check has seen the report by now.
        self.assertIn("right after", self.launch(f"{DRAWN}; sleep 0.3; exit 1") or "")

    @POSIX
    def test_the_launch_check_stops_what_the_app_started(self):
        child = "sleep 60 &\nkeep $!"
        self.assertIsNone(self.launch(f"{child}\n{DRAWN}\nwait"))
        self.assertIn("closed", self.launch(f"{child}\nexit 1") or "")
        self.assertIn("did not draw", self.launch(f"{child}\nwait", seconds=1) or "")

    @POSIX
    def test_the_launch_check_notices_a_mac_app_that_never_asks_for_the_users_path(self):
        self.assertIn("developer tools", self.launch(f"{DRAWN}\nsleep 60", "macos", seconds=2) or "")
        # A stand-in for the shell the app starts, which reads this file. The
        # window does not wait for it, and neither may the check end before.
        self.assertIsNone(self.launch(
            f'[ "$SHELL" = /bin/zsh ] || exit 1\n{DRAWN}\nsleep 0.5\n. "$HOME/.zshrc"\nsleep 60', "macos"))

    @POSIX
    def test_the_launch_check_knows_the_words_of_the_windows_launcher(self):
        running = "Axio is running. Closing this window also closes Axio."
        self.assertIn(f"\necho {running}\n", package.WINDOWS_LAUNCHER)
        self.assertIsNone(self.launch(f"echo '{running}'; {DRAWN}; sleep 60"))
        self.assertIn("stopped with code 3", self.launch("echo 'Axio stopped with code 3.'; sleep 60") or "")

    def test_the_app_and_the_launch_check_use_the_same_words(self):
        source = (DESKTOP / "src/first_window.rs").read_text(encoding="utf-8")
        self.assertIn(f'"{package.ASK}"', source)
        self.assertIn(f'"{package.REPORT}"', source)


@POSIX
class CommandTests(unittest.TestCase):
    """Run package.sh with a stand-in build script and no Rust tools."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve() / "check out"
        desktop = self.root / "apps/desktop"
        shutil.copytree(DESKTOP / "Nocturne", desktop / "Nocturne")
        shutil.copy2(DESKTOP.parents[1] / "LICENSE", self.root)
        shutil.copytree(DESKTOP / "dictation/src", desktop / "dictation/src")
        shutil.copy2(DESKTOP / "dictation/licences.txt", desktop / "dictation")
        for name in ("package.sh", "package.py"):
            shutil.copy2(DESKTOP / name, desktop)
        tools = self.root / "tools"
        tools.mkdir()
        # Pretend to be Linux so the test never needs a signed bundle.
        (tools / "uname").write_text("#!/bin/sh\necho Linux\n")
        (desktop / "build.sh").write_text(
            '#!/bin/bash\nset -eu\necho "build $*" >> "$CALLS"\n'
            '[ -z "${FAIL:-}" ] || exit 9\nmkdir -p "$CARGO_TARGET_DIR/debug"\n'
            "for name in axio axio-desktop; do\n"
            """  printf '#!/bin/sh\\necho axio 1\\n' > "$CARGO_TARGET_DIR/debug/$name"\n"""
            '  chmod 755 "$CARGO_TARGET_DIR/debug/$name"\ndone\n')
        for tool in (tools / "uname", desktop / "build.sh"):
            tool.chmod(0o755)
        for args in (["init", "-q", "--template="], ["add", "-A"],
                     ["-c", "user.name=t", "-c", "user.email=t@example.invalid",
                      "-c", "commit.gpgsign=false", "commit", "-qm", "synthetic"]):
            subprocess.run(["git", *args], cwd=self.root, check=True, env=self.env())

    def env(self, **extra):
        env = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "CARGO_"))}
        env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1",
                   PYTHONDONTWRITEBYTECODE="1", CALLS=str(self.root.parent / "calls"),
                   CARGO_TARGET_DIR=str(self.root.parent / "output"),
                   PATH=f"{self.root / 'tools'}{os.pathsep}{os.environ['PATH']}", **extra)
        return env

    def run_script(self, *args, **extra):
        return subprocess.run(["bash", str(self.root / "apps/desktop/package.sh"), *args],
                              cwd="/", env=self.env(**extra), capture_output=True, text=True)

    def calls(self):
        path = self.root.parent / "calls"
        return path.read_text().splitlines() if path.exists() else []

    def packages(self):
        return sorted(p.name for p in (self.root.parent / "output").glob("packages/*"))

    def test_builds_then_packages_the_same_checkout(self):
        run = self.run_script()
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(self.calls(), ["build "])
        self.assertEqual(len(self.packages()), 1)
        self.assertIn(self.packages()[0], run.stdout)

    def test_voice_uses_the_matching_build_and_name(self):
        run = self.run_script("--with-voice")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(self.calls(), ["build --with-voice"])
        self.assertTrue(self.packages()[0].endswith("-voice.tar.gz"))

    def test_the_launch_check_can_fail_the_command(self):
        run = self.run_script("--check-launch")
        self.assertNotEqual(run.returncode, 0)
        # It says something and ends. Either is noticed first.
        self.assertIn("The packaged app ", run.stderr)

    def test_a_failed_build_packages_nothing(self):
        run = self.run_script(FAIL="1")
        self.assertEqual(run.returncode, 9)
        self.assertEqual(self.packages(), [])

    def test_unknown_options_stop_before_building(self):
        for args in (["--release"], ["--with-voice", "--upload"]):
            with self.subTest(args=args):
                run = self.run_script(*args)
                self.assertEqual(run.returncode, 2)
                self.assertIn("Usage:", run.stderr)
        self.assertEqual(self.calls(), [])


if __name__ == "__main__":
    unittest.main()
