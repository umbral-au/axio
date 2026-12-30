"""Run check.sh with stand-ins for Cargo, Xcode and the build."""
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tomllib
import unittest

DESKTOP = Path(__file__).resolve().parents[1]
# The packages under crates/ that the app names. Cargo tests only those of its
# own workspace unless they are named.
SHARED = set(re.findall(r'(?m)^[\w-]+ = \{ path = "(?:\.\./)+crates/([\w-]+)"',
                        (DESKTOP / "Cargo.toml").read_text("utf-8"))) - {"axio-term"}
# Only axio-term needs the root workspace for its test dependencies.
TERM_TEST = "cargo test --no-fail-fast --locked --offline --manifest-path=../../Cargo.toml -p axio-term"
CARGO = """#!/bin/bash
if [[ $1 == metadata ]]; then
    printf '{"target_directory":"%s","build_directory":"%s"}' "$CARGO_TARGET_DIR" "${ELSEWHERE:-$CARGO_TARGET_DIR}"
    exit
fi
echo "cargo $*" >> "$CALLS"
echo "$CARGO_TARGET_DIR" >> "$CALLS.folders"
echo "$1 ${TEMP:-} ${TMP:-}" >> "$CALLS.temporary"
mkdir -p "$CARGO_TARGET_DIR"
[[ -z ${AXIO_KEEP_GOING:-} ]] || echo "The setting reached Cargo." >> "$CALLS"
if [[ -n ${FAIL:-} && $* == $FAIL ]]; then exit 7; fi
if [[ $1 == test ]]; then
    echo "test result: ok. 0 passed; 0 failed"
    if [[ -z ${EMPTY:-} || $* != *"$EMPTY"* ]]; then
        echo "test result: ok. 2 passed; 0 failed"
    fi
fi
"""
BUILD = """#!/bin/bash
echo "build $*" >> "$CALLS"
if [[ -n ${FAIL_BUILD:-} ]]; then exit 9; fi
for folder in debug debug/Axio.app/Contents/Helpers; do
    mkdir -p "$CARGO_TARGET_DIR/$folder"
    for name in axio axio.exe; do
        printf '#!/bin/sh\\n' > "$CARGO_TARGET_DIR/$folder/$name"
        chmod 755 "$CARGO_TARGET_DIR/$folder/$name"
    done
done
"""
NATIVE = ("Quit.m", "TextViewReview.m", "TextViewUndo.m", "TranscriptView.m",
          "SpeechTrial.swift", "ConversationTrial.swift")
XCRUN = """#!/bin/bash
source=${*: -3:1}
echo "xcrun $source" >> "$CALLS"
name=${source##*/}
name=${name%.*}
if [[ $name == "${FAIL_NATIVE:-}" ]]; then exit 5; fi
case $source in
    tests/Quit.m) line="System Quit passed." ;;
    *.swift) line="$name passed." ;;
    *) line="$name passed" ;;
esac
printf '#!/bin/sh\\necho "%s"\\nexit %s\\n' "${OUTPUT-$line}" "${STATUS:-0}" > "${*: -1}"
chmod 755 "${*: -1}"
"""
# Stands in for the two scripts that drive the app.
TRIALS = """
import os, sys
from pathlib import Path
name = Path(__file__).name
with open(os.environ["CALLS"], "a") as calls:
    calls.write(f"{name} {Path(sys.argv[1]).is_dir()} {sys.argv[2:]} {sys.stdin.read()!r}\\n")
sys.exit(os.environ.get("FAIL_TRIALS"))
"""


class BuildTests(unittest.TestCase):
    def test_every_native_source_and_header_is_watched(self):
        build = (DESKTOP / "build.rs").read_text("utf-8")
        watched = set(re.findall(r'cargo:rerun-if-changed=(src/[^"]+\.[mh])"', build))
        views = re.search(r'for name in \[([^]]+)\] \{\s*compile_view\(name, &format!\("src/\{name\}\.m"\)\);', build)
        self.assertIsNotNone(views)
        watched.update(f"src/{name}.m" for name in re.findall(r'"([^"]+)"', views[1]))
        files = {path.relative_to(DESKTOP).as_posix() for path in (DESKTOP / "src").rglob("*")
                 if path.suffix in (".m", ".h")}
        self.assertEqual(watched, files)


@unittest.skipUnless(os.name == "posix", "requires Unix shell scripts")
class CheckTests(unittest.TestCase):
    def check(self, *args, system="Linux", native=NATIVE, **extra):
        with tempfile.TemporaryDirectory() as home:
            home = Path(home).resolve()
            tools = home / "tools"
            tools.mkdir()
            desktop = home / "apps/desktop"
            desktop.mkdir(parents=True)
            shutil.copy2(DESKTOP / "check.sh", desktop)
            window = desktop / "tests/window"
            window.mkdir(parents=True)
            for name in native:
                (desktop / "tests" / name).touch()
            for name in ("trials.py", "voice_trials.py"):
                (window / name).write_text(TRIALS)
            for script in ("scripts/notices.py", ".github/ci/shipped.py"):
                (home / script).parent.mkdir(parents=True)
                (home / script).touch()
            for path, text in ((tools / "cargo", CARGO), (desktop / "build.sh", BUILD),
                               (tools / "xcrun", XCRUN), (tools / "codesign", "#!/bin/sh\n"),
                               (tools / "cygpath", '#!/bin/sh\necho "$2"\n'),
                               (tools / "uname", f"#!/bin/sh\necho {system}\n")):
                path.write_text(text)
                path.chmod(0o755)
            (desktop / "linked").symlink_to(home.parent, target_is_directory=True)
            (home / "calls").touch()
            env = {k: v for k, v in os.environ.items()
                   if not k.startswith(("AXIO_", "CARGO_", "GITHUB_"))}
            extra = {name: value.replace("HOME", str(home)) for name, value in extra.items()}
            env.update(PATH=f"{tools}{os.pathsep}{os.environ['PATH']}", TMPDIR=str(home),
                       CALLS=str(home / "calls"), **extra)
            run = subprocess.run(["bash", str(desktop / "check.sh"), *args], env=env,
                                 input="typed by a person", capture_output=True, text=True)
            temporary = home / "calls.temporary"
            self.temporary = [line.replace(str(home), "HOME").split() for line in
                              temporary.read_text().splitlines()] if temporary.exists() else []
            folders = home / "calls.folders"
            self.folders = {os.path.relpath(line, home) for line in
                            folders.read_text().splitlines()} if folders.exists() else set()
            self.kept = sorted(str(path.relative_to(home)) for name in ("target", "axio-desktop-check.*")
                               for path in home.rglob(name))
            calls = home / "calls"
            return run, calls.read_text().splitlines() if calls.exists() else []

    def test_a_local_run_keeps_what_it_built(self):
        for system in ("Linux", "Darwin"):
            for option in ((), ("--voice-local",), ("--voice-window",)):
                with self.subTest(system=system, option=option):
                    self.check(*option, system=system)
                    self.assertEqual(self.folders, {"apps/desktop/target"})
                    self.assertEqual(self.kept, ["apps/desktop/target"])

    def test_a_chosen_folder_in_the_checkout_is_used(self):
        run, _ = self.check(CARGO_TARGET_DIR="HOME/target/desktop")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(self.folders, {"target/desktop"})

    def test_a_folder_that_another_checkout_could_share_is_refused(self):
        outside = tempfile.gettempdir() + "/shared"
        for option, setting in (
            ((), dict(CARGO_TARGET_DIR=outside)), (("--window",), dict(CARGO_TARGET_DIR=outside)),
            (("--voice-window",), dict(CARGO_TARGET_DIR=outside)),
            ((), dict(CARGO_TARGET_DIR="HOME/../shared")), ((), dict(CARGO_TARGET_DIR="HOME")),
            ((), dict(CARGO_TARGET_DIR="HOME/apps/desktop/linked/shared")), ((), dict(ELSEWHERE=outside)),
        ):
            with self.subTest(setting=setting, option=option):
                run, calls = self.check(*option, **setting)
                self.assertEqual((run.returncode, calls), (1, []), run.stderr)
                self.assertIn("outside this checkout", run.stderr)
                self.assertIn("CARGO_TARGET_DIR", run.stderr)

    def test_github_builds_beside_its_only_checkout(self):
        # A hosted job has one checkout and an empty folder of its own.
        with tempfile.TemporaryDirectory() as outside:
            run, calls = self.check(CARGO_TARGET_DIR="HOME/../" + Path(outside).name,
                                    GITHUB_ACTIONS="true")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertTrue(calls)

    def test_only_a_hosted_windows_run_moves_the_files_of_its_tests(self):
        own = dict(TEMP="/slow", TMP="/slow", RUNNER_TEMP="HOME/fast", CARGO_TARGET_DIR="HOME/target/desktop")
        hosted = dict(own, GITHUB_ACTIONS="true")
        for system, args, settings, folder in (
            ("MINGW64_NT-10.0", ("--part", "plain"), hosted, "HOME/fast"),
            ("MINGW64_NT-10.0", ("--part", "voice"), hosted, "HOME/fast"),
            ("MSYS_NT-10.0", ("--shipped",), hosted, "HOME/fast"),
            ("MINGW64_NT-10.0", ("--voice-local",), own, "/slow"),
            ("MINGW64_NT-10.0", ("--window",), hosted, "/slow"),
            ("Linux", ("--part", "plain"), hosted, "/slow"), ("Darwin", ("--shipped",), hosted, "/slow"),
        ):
            with self.subTest(system=system, args=args, settings=settings):
                run, _ = self.check(*args, system=system, **settings)
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual({tuple(places) for _, *places in self.temporary}, {(folder, folder)})

    def test_every_check_runs_and_passes(self):
        run, calls = self.check("--voice-local")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual([call.split()[:2] for call in calls], [
            ["cargo", "fmt"], ["cargo", "clippy"], ["cargo", "clippy"], ["cargo", "clippy"],
            ["build"], ["cargo", "test"], ["cargo", "test"], ["cargo", "test"],
            ["cargo", "clippy"], ["cargo", "test"], ["build", "--voice-local"],
        ])
        for call in calls:
            if call.startswith("cargo test"):
                self.assertIn("--no-fail-fast", call)

    def test_every_call_shares_one_build_of_the_speech_engine(self):
        # Selected alone, a package gets other features in what it depends on,
        # and Cargo then builds the speech engine again.
        for system, *args in (("Linux",), ("Linux", "--voice-local"), ("Darwin",)):
            calls = [call for call in self.check(*args, system=system)[1]
                     if call.startswith("cargo ")]
            for call in calls:
                if call == TERM_TEST:
                    continue
                chosen = re.findall(r" (?:-p|--package|--exclude)[ =](\S+)", call)
                self.assertLessEqual(set(chosen), SHARED, call)
            first = calls[1]
            self.assertTrue(first.startswith("cargo clippy "))
            for part in ("--workspace", "--all-targets", "-D warnings"):
                self.assertIn(part, first)
            self.assertNotIn("--no-deps", first)

    def test_the_dictation_tests_run_and_leave_out_only_the_one_for_a_real_model(self):
        manual = [name for path in (DESKTOP / "dictation").rglob("*.rs") for name in
                  re.findall(r"#\[ignore[^\n]*\n(?:#\[[^\n]*\n)*\s*fn (\w+)", path.read_text("utf-8"))]
        for system, *args in (("Linux",), ("Linux", "--voice-local"), ("Darwin",)):
            tests = [call for call in self.check(*args, system=system)[1]
                     if call.startswith("cargo test") and "--workspace" in call]
            self.assertEqual(len(tests), 1)
            self.assertIn("--include-ignored", tests[0])
            self.assertIn(" --exact ", tests[0])
            self.assertEqual(re.findall(r"--skip (\S+)", tests[0]), manual)

    def test_shared_packages_are_tested_with_the_compiler_of_the_app_too(self):
        self.assertTrue(SHARED)
        for system in ("Linux", "Darwin"):
            tests = [call for call in self.check(system=system)[1] if " -p " in call]
            self.assertEqual(tests.pop(), TERM_TEST)
            self.assertEqual(len(tests), 1)
            self.assertTrue(tests[0].startswith("cargo test "))
            self.assertNotIn(" -- ", tests[0])
            self.assertEqual(set(re.findall(r" -p (\S+)", tests[0])), SHARED)

    def test_only_tests_are_built_with_what_is_only_for_tests(self):
        # In a normal dependency the feature would reach the program that people get.
        root, found = DESKTOP.parents[1], []
        for path in sorted({root / "Cargo.toml", *root.glob("apps/*/Cargo.toml"),
                            *root.glob("apps/*/*/Cargo.toml"), *root.glob("crates/*/Cargo.toml")}):
            manifest = tomllib.loads(path.read_text("utf-8"))
            for name, turns_on in manifest.get("features", {}).items():
                self.assertFalse([one for one in turns_on if one.split("/")[-1] == "trial"], (path, name))
            for part in (manifest, manifest.get("workspace", {}), *manifest.get("target", {}).values()):
                for kind in ("dependencies", "build-dependencies", "dev-dependencies"):
                    for name, wanted in part.get(kind, {}).items():
                        if isinstance(wanted, dict) and "trial" in wanted.get("features", []):
                            found.append((path.relative_to(root).as_posix(), kind, name))
        self.assertEqual(found, [("apps/desktop/Cargo.toml", "dev-dependencies", "axio-git"),
                                 ("apps/desktop/Cargo.toml", "dev-dependencies", "axio-worktrees"),
                                 ("crates/axio-providers/Cargo.toml", "dev-dependencies", "axio-io"),
                                 ("crates/axio-runtime/Cargo.toml", "dev-dependencies", "axio-io")])

    def test_every_variant_is_linted_beside_the_tests(self):
        def variants(calls):
            return {(re.search(r"--features (\S+)", call) or ["", "default"])[1]
                    for call in calls if call.startswith("cargo clippy")}

        window = {"window-trial", "window-trial,voice-integrated"}
        # An ordinary pull request leaves local voice to the run after the merge,
        # and with it the trial that this variant is for.
        self.assertEqual(variants(self.check()[1]), {"default", "window-trial"})
        self.assertEqual(variants(self.check("--voice-local")[1]),
                         window | {"default", "voice-local"})
        self.assertEqual(variants(self.check(system="Darwin")[1]),
                         window | {"default", "navigation-trial", "portable-ui,voice-local"})
        # The stand-in builds no app, so the Mac's trial ends early here.
        for system in ("Linux", "Darwin"):
            for option in ("--window", "--voice-window"):
                calls = self.check(option, system=system)[1]
                self.assertEqual(variants(calls), set())
                self.assertIn("cargo build", " ".join(calls))

    def test_the_check_of_local_voice_runs_only_the_tests_that_it_names(self):
        named = re.search(r"(?ms)^voice_tests=\((.+?)^\)$", (DESKTOP / "check.sh").read_text("utf-8"))[1].split()
        self.assertLessEqual({"voice::", "local::", "tables::"}, set(named))
        for system in ("Linux", "MINGW64_NT-10.0"):
            for args in (("--voice-local",), ("--part", "voice")):
                with self.subTest(system=system, args=args):
                    calls = self.check(*args, system=system)[1]
                    self.assertEqual([call for call in calls if call.startswith("cargo test") and "voice" in call],
                                     ["cargo test --no-fail-fast --locked --offline --features voice-local -- "
                                      "--include-ignored " + " ".join(named)])
        # The Mac's second round is the only one that runs every test with local voice.
        second = [call for call in self.check(system="Darwin")[1] if "test" in call and "voice" in call]
        self.assertEqual(second, ["cargo test --no-fail-fast --locked --offline "
                                  "--features portable-ui,voice-local -- --include-ignored"])

    def test_filtered_runs_require_a_passing_test(self):
        audio = dict(AXIO_SPEEXDSP="dummy", AXIO_ESPEAK_NG="dummy", AXIO_SDL2="dummy")
        models = dict(audio, AXIO_WHISPER_CLI="dummy", AXIO_WHISPER_MODEL="dummy",
                      AXIO_LLAMA_COMPLETION="dummy", AXIO_LOCAL_GGUF="dummy")
        portable = dict(audio, AXIO_TEST_PORTABLE_AUDIO="1", AXIO_KEEP_GOING="1")
        for option, env, name in (
            ("--models", models, "conversation::model_trial::"),
            ("--models", models, "generated_speech_and_delayed_echo"),
            ("--voice-local", portable, "local::duplex::fixture"),
            ("--voice-local", {}, "--features voice-local -- --include-ignored"),
        ):
            with self.subTest(name=name):
                run, _ = self.check(option, **env)
                self.assertEqual(run.returncode, 0, run.stderr)
                run, _ = self.check(option, EMPTY=name, **env)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("No test passed", run.stderr)
                self.assertIn(name, run.stderr)

    def test_a_filtered_cargo_failure_reaches_the_caller(self):
        run, _ = self.check("--voice-local", AXIO_TEST_PORTABLE_AUDIO="1",
                            AXIO_SPEEXDSP="dummy", AXIO_ESPEAK_NG="dummy", AXIO_SDL2="dummy",
                            FAIL="*local::duplex::fixture*")
        self.assertEqual(run.returncode, 7)

    def test_each_window_check_drives_the_app_with_its_own_script(self):
        for option, name in (("--window", "trials.py"), ("--voice-window", "voice_trials.py")):
            with self.subTest(option=option):
                run, calls = self.check(option)
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertTrue(calls[0].startswith("cargo build "))
                # It gets the scratch folder, and no program reads what a person types.
                self.assertEqual(calls[-1], f"{name} True [] ''")
                self.assertEqual(sum("trials.py" in call for call in calls), 1)
                self.assertTrue((DESKTOP / "tests/window" / name).is_file())
                for going in ({}, {"AXIO_KEEP_GOING": "1"}):
                    run, _ = self.check(option, FAIL_TRIALS="A trial did not finish.", **going)
                    self.assertNotEqual(run.returncode, 0)
                    self.assertIn("A trial did not finish.", run.stderr)

    def test_a_person_can_choose_window_trials_by_name(self):
        run, calls = self.check("--window", "agents", "pictures")
        self.assertEqual(run.returncode, 0, run.stderr)
        # A wrong name shows before the build, which takes minutes.
        self.assertEqual(calls[0], "trials.py False ['agents', 'pictures'] ''")
        self.assertEqual(calls[-1], "trials.py True ['agents', 'pictures'] ''")
        self.assertEqual([call.split()[:2] for call in calls[1:-1]], [["cargo", "build"]] * 2)
        run, calls = self.check("--window", "agent", FAIL_TRIALS="There is no trial.")
        self.assertNotEqual(run.returncode, 0)
        self.assertEqual(len(calls), 1)
        for args in (("--voice-window", "agents"), ("--voice-local", "agents"), ("agents",)):
            with self.subTest(args=args):
                run, calls = self.check(*args)
                self.assertEqual((run.returncode, calls), (2, []))

    def test_an_ordinary_run_is_the_full_one_without_local_voice(self):
        run, calls = self.check()
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(calls, [call for call in self.check("--voice-local")[1]
                                 if "voice" not in call])

    def test_the_two_halves_together_are_the_whole_check(self):
        audio = dict(AXIO_TEST_PORTABLE_AUDIO="1", AXIO_SPEEXDSP="dummy", AXIO_ESPEAK_NG="dummy",
                     AXIO_SDL2="dummy")
        _, whole = self.check("--voice-local", **audio)
        halves = {}
        for part in ("plain", "voice"):
            run, halves[part] = self.check("--part", part, **audio)
            self.assertEqual(run.returncode, 0, run.stderr)
        # Each check is in exactly one half, word for word. Only one build is in
        # neither, the app that ships: the plain half builds the engine alone, and
        # GitHub's window job builds that app and opens it.
        window = ["build "]
        self.assertEqual(sorted(halves["plain"] + halves["voice"] + window),
                         sorted(whole + ["build --engine"]))
        # The order is the same too. The voice half builds its app first, since its
        # tests need the engine.
        self.assertEqual([call for call in whole if call in halves["plain"]],
                         [call for call in halves["plain"] if call != "build --engine"])
        app, *tests = halves["voice"]
        self.assertEqual(app, "build --voice-local")
        self.assertEqual([call for call in whole if call in tests], tests)
        self.assertEqual([call.split()[1] for call in tests], ["test", "test"])

    def test_a_half_fails_as_the_whole_does_and_has_no_other_name(self):
        for part, fail in (("plain", "fmt*"), ("plain", "clippy*voice-local*"), ("plain", "test*axio-git*"),
                           ("voice", "test*voice-local*")):
            for going, status in (({}, 7), ({"AXIO_KEEP_GOING": "1"}, 1)):
                with self.subTest(part=part, fail=fail, going=going):
                    self.assertEqual(self.check("--part", part, FAIL=fail, **going)[0].returncode, status)
            self.assertEqual(self.check("--part", part, FAIL_BUILD="1", AXIO_KEEP_GOING="1")[0].returncode, 9)
        for system, *args in (("Linux", "--part"), ("Linux", "--part", "both"), ("Linux", "--part", ""),
                              ("Linux", "--part", "plain", "voice"), ("Linux", "--voice-local", "plain"),
                              ("Linux", "plain"), ("Darwin", "--part", "plain"), ("Darwin", "--part", "voice")):
            with self.subTest(system=system, args=args):
                run, calls = self.check(*args, system=system)
                self.assertEqual((run.returncode, calls), (2, []))

    def test_a_person_runs_both_rounds_on_a_mac_and_only_an_option_leaves_one_out(self):
        run, both = self.check(system="Darwin")
        self.assertEqual(run.returncode, 0, run.stderr)
        second = [call for call in both if "--features portable-ui,voice-local" in call]
        self.assertEqual([call.split()[1] for call in second], ["clippy", "test"])
        run, shipped = self.check("--shipped", system="Darwin")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(shipped, [call for call in both if call not in second])
        # The other systems test what ships unless they are asked for more. This
        # option leaves out the app, which no test starts.
        shipped, ordinary = self.check("--shipped")[1], self.check()[1]
        self.assertEqual(sorted(shipped + ["build "]), sorted(ordinary + ["build --engine"]))
        self.assertEqual([call for call in shipped if call != "build --engine"],
                         [call for call in ordinary if call != "build "])

    def test_a_person_sees_the_first_fault_at_once(self):
        run, calls = self.check("--voice-local", FAIL="clippy*")
        self.assertEqual(run.returncode, 7)
        self.assertEqual(len(calls), 2)

    def test_a_hosted_run_shows_every_fault_and_still_fails(self):
        passing = self.check("--voice-local")[1]
        for fail in ("fmt*", "clippy*", "test*", "*voice-local*"):
            with self.subTest(fail=fail):
                run, calls = self.check("--voice-local", FAIL=fail, AXIO_KEEP_GOING="1")
                self.assertEqual(calls, passing)
                self.assertEqual(run.returncode, 1)
                self.assertIn("Failed: cargo ", run.stderr)

    def test_a_hosted_run_that_passes_is_green(self):
        run, _ = self.check("--voice-local", AXIO_KEEP_GOING="1")
        self.assertEqual(run.returncode, 0, run.stderr)

    def test_the_engine_is_built_and_put_beside_the_app_without_it(self):
        for system, suffix in (("Linux", ""), ("MINGW64_NT", ".exe"), ("Darwin", None)):
            with self.subTest(system), tempfile.TemporaryDirectory() as home:
                home = Path(home).resolve()
                desktop, tools = home / "apps/desktop", home / "tools"
                for folder in (desktop, tools):
                    folder.mkdir(parents=True)
                shutil.copy2(DESKTOP / "build.sh", desktop)
                for name, text in (("uname", f"echo {system}"), ("git", "exit 1"),
                                   ("cargo", f'echo "cargo $*" >> "{home}/calls"\n'
                                             'mkdir -p "$CARGO_TARGET_DIR/engine/debug"\n'
                                             f'echo engine > "$CARGO_TARGET_DIR/engine/debug/axio{suffix}"')):
                    (tools / name).write_text(f"#!/bin/bash\n{text}\n")
                    (tools / name).chmod(0o755)
                run = subprocess.run(["bash", str(desktop / "build.sh"), "--engine"], capture_output=True, text=True,
                                     env={"PATH": f"{tools}{os.pathsep}{os.environ['PATH']}", "TMPDIR": str(home)})
                if suffix is None:
                    self.assertEqual((run.returncode, (home / "calls").exists()), (2, False))
                    continue
                self.assertEqual(run.returncode, 0, run.stderr)
                calls = (home / "calls").read_text().splitlines()
                self.assertEqual(len(calls), 1)
                self.assertTrue(calls[0].endswith(" -p axio"), calls)
                built = desktop / "target/debug"
                self.assertEqual([path.name for path in built.iterdir()], [f"axio{suffix}"])

    def test_a_failed_build_ends_every_run(self):
        run, calls = self.check("--voice-local", FAIL_BUILD="1", AXIO_KEEP_GOING="1")
        self.assertEqual(run.returncode, 9)
        self.assertEqual(calls[-1], "build ")

    def test_native_discovery_requires_a_pass_from_each_program(self):
        for option, source in (((), "Pebble.m"), ((), "Quit.m"), (("--speech",), "OceanTrial.swift")):
            with self.subTest(source=source):
                run, calls = self.check(*option, system="Darwin", native=(source, "Ignore.swift"))
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual([c for c in calls if c.startswith("xcrun")], [f"xcrun tests/{source}"])
                run, _ = self.check(*option, system="Darwin", native=())
                self.assertNotEqual(run.returncode, 0)
                for setting in (dict(OUTPUT=""), dict(OUTPUT="Skipped recognition."),
                                dict(OUTPUT="Another trial passed."), dict(STATUS="8"),
                                dict(FAIL_NATIVE=Path(source).stem)):
                    run, _ = self.check(*option, system="Darwin", native=(source,), **setting)
                    self.assertNotEqual(run.returncode, 0, setting)

    def test_every_native_program_runs_although_one_fails(self):
        for option, fail in (((), "Quit.m"), (("--speech",), "ConversationTrial.swift"),
                             (("--voice-local",), "ConversationTrial.swift")):
            with self.subTest(option=option):
                _, passing = self.check(*option, system="Darwin")
                run, calls = self.check(*option, system="Darwin", FAIL_NATIVE=Path(fail).stem)
                # A Mac can lack what a speech trial needs, and the rest works there.
                end = len(passing) if option else passing.index("xcrun tests/TranscriptView.m") + 1
                self.assertEqual(calls, passing[:end])
                self.assertEqual(run.returncode, 1)
                self.assertIn(f"Failed: native tests/{fail}\n", run.stderr)

    def test_a_hosted_mac_shows_every_fault_and_still_fails(self):
        run, passing = self.check(system="Darwin")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual([call for call in passing if call.startswith("xcrun")], [
            f"xcrun tests/{name}.m"
            for name in ("Quit", "TextViewReview", "TextViewUndo", "TranscriptView")])
        for fail in ("Quit", "TextViewReview", "TextViewUndo", "TranscriptView"):
            with self.subTest(fail=fail):
                run, calls = self.check(system="Darwin", FAIL_NATIVE=fail, AXIO_KEEP_GOING="1")
                self.assertEqual(calls, passing)
                self.assertEqual(run.returncode, 1)
                self.assertIn("Failed: ", run.stderr)
                self.assertNotEqual(self.check(system="Darwin", FAIL_NATIVE=fail)[0].returncode, 0)


if __name__ == "__main__":
    unittest.main()
