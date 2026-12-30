"""The build cache holds outside packages only, under a name that fits one build."""
import contextlib
import io
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import dependencies

ROOT = Path(__file__).resolve().parents[2]
HASH = "0123456789abcdef"
LOCK = """version = 4
[[package]]
name = "serde-json"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
[[package]]
name = "libc"
version = "0.2.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
"""
OWN = '[[package]]\nname = "axio-core"\nversion = "0.1.0"\n'


class DependencyTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "repo"
        self.target = Path(temp.name) / "target"
        for path, text in {
            "Cargo.toml": "[workspace]\n", "Cargo.lock": LOCK + OWN,
            "rust-toolchain.toml": "1", "apps/cli/Cargo.toml": "[package]\n",
            "apps/tui/Cargo.toml": "[package]\n",
            "crates/axio-core/Cargo.toml": "[package]\n",
            "apps/desktop/Cargo.toml": "[profile.dev]\ndebug = 0\n",
            "apps/desktop/Cargo.lock": LOCK + '[[package]]\nname = "dictation"\nversion = "0.1.0"\n',
            "apps/desktop/rust-toolchain.toml": "2", "apps/desktop/dictation/Cargo.toml": "[package]\n",
            "apps/desktop/.cargo/config.toml": "[env]\n",
            "apps/desktop/check.sh": "lint --features voice\necho 'A trial.'\n",
            "apps/desktop/build.sh": "cargo build --locked\n", "apps/desktop/fetch.sh": "cargo fetch\n",
            ".github/ci/linux_packages.sh": "libasound2-dev\n",
        }.items():
            self.put(self.root / path, text)
        self.env = {"ImageOS": "win25", "ImageVersion": "20261213.1", "RUNNER_ARCH": "X64",
                    "RUNNER_OS": "Windows", "GITHUB_JOB": "tests", "CARGO_TARGET_DIR": "D:/target", "PATH": "/bin"}

    def put(self, path, text=""):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def key(self, env=(), rustc="rustc 1.0.0", machine="cc 1"):
        return dependencies.key(self.root, {**self.env, **dict(env)}, lambda folder: rustc,
                                lambda env: [machine])

    def test_everything_that_changes_a_build_changes_the_key(self):
        first = self.key()
        self.assertEqual(first, self.key())
        self.assertTrue(first.startswith("dependencies-tests-win25-"))
        for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "apps/cli/Cargo.toml",
                     "apps/tui/Cargo.toml", "crates/axio-core/Cargo.toml", "apps/desktop/Cargo.toml", "apps/desktop/Cargo.lock",
                     "apps/desktop/rust-toolchain.toml", "apps/desktop/dictation/Cargo.toml",
                     "apps/desktop/.cargo/config.toml", ".github/ci/linux_packages.sh"):
            with self.subTest(name):
                path = self.root / name
                before = path.read_text(encoding="utf-8")
                self.put(path, before + "# changed\n")
                self.assertNotEqual(self.key(), first)
                self.put(path, before)
        for name, line in (("check.sh", "lint --features other\n"),
                           ("check.sh", "cargo test --release\n"),
                           ("build.sh", "export CARGO_PROFILE_DEV_DEBUG=1\n"),
                           ("fetch.sh", "export RUSTFLAGS=-Copt-level=1\n")):
            with self.subTest(name, line=line):
                path = self.root / "apps/desktop" / name
                before = path.read_text(encoding="utf-8")
                self.put(path, before + line)
                self.assertNotEqual(self.key(), first)
                self.put(path, before)
        for change in ({"ImageOS": "win28"}, {"RUNNER_ARCH": "ARM64"}, {"GITHUB_JOB": "window"},
                       {"RUSTFLAGS": "-Ctarget-cpu=native"}, {"CARGO_PROFILE_DEV_DEBUG": "1"},
                       {"CL": "/O1"}, {"CARGO_TARGET_DIR": "D:/other"}):
            with self.subTest(change):
                self.assertNotEqual(self.key(change), first)
        self.assertNotEqual(self.key(rustc="rustc 1.0.1"), first)
        self.assertNotEqual(self.key(machine="cc 2"), first)
        with patch.object(dependencies, "VERSION", dependencies.VERSION + 1):
            self.assertNotEqual(self.key(), first)

    def test_only_what_cargo_tells_apart_leaves_an_older_set_in_reach(self):
        def older(*args, **options):
            return dependencies.older(self.key(*args, **options))
        first = older()
        self.assertTrue(self.key().startswith(first))
        self.assertRegex(first, r"\Adependencies-tests-win25-[0-9a-f]{12}-[0-9a-f]{12}-\Z")

        def change(name, line="# changed\n"):
            path = self.root / name
            before = path.read_text(encoding="utf-8")
            self.put(path, before + line)
            changed = older()
            self.put(path, before)
            return changed

        for name in ("Cargo.toml", "Cargo.lock", "apps/cli/Cargo.toml", "apps/tui/Cargo.toml",
                     "crates/axio-core/Cargo.toml", "apps/desktop/Cargo.toml", "apps/desktop/Cargo.lock", "apps/desktop/dictation/Cargo.toml"):
            with self.subTest(name):
                self.assertEqual(change(name), first)
        for line in ("lint --features other\n", "check cargo test --locked -p axio-git\n",
                     "cargo build --profile ship\n", 'cp "$CARGO_TARGET_DIR/debug/axio" "$scratch"\n'):
            for name in dependencies.SCRIPTS:
                with self.subTest(name, line=line):
                    self.assertEqual(change(name, line), first)
        for name, line in (("rust-toolchain.toml", "2"), ("apps/desktop/rust-toolchain.toml", "3"),
                           ("apps/desktop/.cargo/config.toml", "CL = 1\n"),
                           (".github/ci/linux_packages.sh", "libssl-dev\n")):
            with self.subTest(name):
                self.assertNotEqual(change(name, line), first)
        # Cargo does not see all of these, not even in front of a call to it.
        for line in ("export CARGO_PROFILE_DEV_DEBUG=1", "unset CARGO_PROFILE_DEV_DEBUG",
                     "export RUSTFLAGS=-g", "RUSTFLAGS=-g cargo fetch", "unset RUSTUP_TOOLCHAIN",
                     "CC=clang cargo build", "export CXX=clang++", "CL=/O1 cargo build --features other",
                     "export _CL_=/O1", "export CFLAGS_x86_64_pc_windows_msvc=/O1", 'CFLAGS+=" -g"',
                     "export LDFLAGS=-s", "HOST_CC=clang cargo build", "AR=llvm-ar cargo build",
                     "export CMAKE_GENERATOR=Ninja", 'echo "CMAKE_GENERATOR=Ninja" >> "$GITHUB_ENV"',
                     "export TRANSCRIBE_CMAKE_ARGS=-DGGML_NATIVE=ON", "export MACOSX_DEPLOYMENT_TARGET=15.0",
                     "cargo build --config env.OTHER=1"):
            for name in dependencies.SCRIPTS:
                with self.subTest(name, line=line):
                    self.assertNotEqual(change(name, line + "\n"), first)
        for changed in (older({"ImageOS": "win28"}), older({"RUNNER_ARCH": "ARM64"}),
                        older({"GITHUB_JOB": "window"}), older({"RUSTFLAGS": "-g"}),
                        older(rustc="rustc 1.0.1"), older(machine="cc 2")):
            self.assertNotEqual(changed, first)
        with patch.object(dependencies, "VERSION", dependencies.VERSION + 1):
            self.assertNotEqual(older(), first)

    def test_the_voice_half_reads_the_set_of_the_tests(self):
        for voice, tests, window in (("voice", "tests", "window"),
                                     ("windows-voice", "windows-tests", "windows-window")):
            with self.subTest(voice):
                self.assertEqual(self.key({"GITHUB_JOB": voice}), self.key({"GITHUB_JOB": tests}))
                self.assertNotEqual(self.key({"GITHUB_JOB": voice}), self.key({"GITHUB_JOB": window}))
        self.assertNotEqual(self.key({"GITHUB_JOB": "voice"}), self.key({"GITHUB_JOB": "windows-voice"}))

    def test_a_new_image_with_the_same_compilers_keeps_the_key(self):
        self.assertEqual(self.key({"ImageVersion": "20261220.1"}), self.key())

    def test_windows_counts_its_compilers_and_kits(self):
        programs, x86 = self.target / "Program Files", self.target / "Program Files (x86)"
        env = {"RUNNER_OS": "Windows", "PROGRAMFILES": str(programs), "PROGRAMFILES(X86)": str(x86)}
        run = lambda *command: " ".join(command)
        compiler = "Microsoft Visual Studio/18/Enterprise/VC/Tools/MSVC/"
        with self.assertRaisesRegex(SystemExit, "compiler"):
            dependencies.machine(env, run)
        self.put(programs / compiler / "14.50.1/bin/cl.exe")
        with self.assertRaisesRegex(SystemExit, "Windows Kits"):
            dependencies.machine(env, run)
        self.put(x86 / "Windows Kits/10/Lib/10.0.1/um/a.lib")
        seen = [dependencies.machine(env, run)]
        self.assertIn("cmake --version", seen[0])
        self.put(programs / compiler / "14.51.1/bin/cl.exe")
        seen.append(dependencies.machine(env, run))
        self.put(x86 / "Windows Kits/10/Lib/10.0.2/um/a.lib")
        seen.append(dependencies.machine(env, run))
        self.assertEqual(len({str(one) for one in seen}), 3)

    def test_linux_counts_its_compilers_and_libraries(self):
        def machine(libraries, version="1"):
            return dependencies.machine({"RUNNER_OS": "Linux"}, lambda *command: (
                libraries if command[0] == "dpkg-query" else f"{command[0]} {version}\n"))
        first = machine("libc6-dev:amd64\t2.1\nlinux-libc-dev\t7.1\n")
        self.assertEqual(first, machine("libc6-dev:amd64\t2.1\nlinux-libc-dev\t7.2\n"))
        self.assertNotEqual(first, machine("libc6-dev:amd64\t2.2\nlinux-libc-dev\t7.1\n"))
        self.assertNotEqual(first, machine("libc6-dev:amd64\t2.1\nlinux-libc-dev\t7.1\n", "2"))
        for tool in ("cc 1", "c++ 1", "cmake 1"):
            self.assertIn(tool, " ".join(first))

    def test_a_tool_that_fails_stops_the_naming(self):
        with self.assertRaises((OSError, subprocess.CalledProcessError)):
            dependencies.output("git", "no-such-command")

    def test_what_builds_nothing_keeps_the_key(self):
        first = self.key()
        self.assertEqual(self.key({"PATH": "/other"}), first)
        for name in dependencies.SCRIPTS:
            for line in ("echo 'Another trial.'\n", '(cd ../.. && cargo fetch --locked --target "$host")\n',
                         "    # Why cargo build needs RUSTFLAGS=-g here.\n"):
                with self.subTest(name, line=line):
                    path = self.root / name
                    before = path.read_text(encoding="utf-8")
                    self.put(path, before + line)
                    self.assertEqual(self.key(), first)
                    self.put(path, before)

    def test_windows_hands_out_names_in_capitals(self):
        # There os.environ knows ImageOS as IMAGEOS.
        env = {**self.env, "CFLAGS_x86_64-pc-windows-msvc": "/W3", "_CL_": "/MP",
               "CARGO_TARGET_DIR": "D:\\a\\_temp/axio-desktop"}
        windows = {name.upper(): value for name, value in env.items()}
        self.assertEqual(self.key(windows), self.key(env))
        for name in ("_CL_", "CFLAGS_X86_64-PC-WINDOWS-MSVC", "CARGO_TARGET_DIR"):
            with self.subTest(name):
                self.assertNotEqual(self.key({**windows, name: "other"}), self.key(windows))
        output = self.target / "output"
        self.put(output)
        dependencies.main(["key"], {**{name.upper(): value for name, value in self.env.items()},
                                    "GITHUB_OUTPUT": str(output)}, lambda folder: "rustc 1.0.0",
                          lambda env: ["cc 1"])
        self.assertRegex(output.read_bytes(), rb"\Akey=(((dependencies-tests-win25-)[0-9a-f]{12}-[0-9a-f]{12}-)"
                                              rb"[0-9a-f]{12}-[0-9a-f]{12})\nolder=\2\nsystem=\3\n\Z")

    def test_every_compiler_setting_counts(self):
        first = self.key()
        for name in ("CC", "CC_x86_64-pc-windows-msvc", "TARGET_CXX", "HOST_CFLAGS", "CXXFLAGS_x",
                     "AR", "RUSTC_WRAPPER", "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER",
                     "CMAKE_GENERATOR", "TRANSCRIBE_DIR", "MACOSX_DEPLOYMENT_TARGET", "CL"):
            with self.subTest(name):
                self.assertNotEqual(self.key({name: "other"}), first)
        self.assertEqual(self.key({"GITHUB_RUN_ID": "2", "PATH": "/c", "ACCEPT_EULA": "Y"}), first)

    def test_an_unknown_machine_has_no_key(self):
        with self.assertRaisesRegex(KeyError, "IMAGEOS"):
            dependencies.key(self.root, {"RUNNER_ARCH": "X64", "GITHUB_JOB": "tests"},
                             lambda folder: "rustc", lambda env: ["cc 1"])

    def built(self):
        outside = ["debug/build/serde-json/" + HASH + "/out/a", "debug/build/libc/" + HASH + "/out/a",
                   f"engine/debug/.fingerprint/serde-json-{HASH}/lib",
                   f"engine/debug/build/libc-{HASH}/out/a",
                   f"engine/debug/deps/libserde_json-{HASH}.rlib",
                   f"engine/debug/deps/serde_json-{HASH}.d", f"engine/debug/deps/liblibc-{HASH}.rmeta"]
        rest = ["debug/build/axio-core/" + HASH + "/out/a", "debug/build/dictation/" + HASH + "/out/a",
                f"engine/debug/.fingerprint/axio-core-{HASH}/lib",
                f"engine/debug/build/axio-core-{HASH}/out/a",
                f"engine/debug/deps/libaxio_core-{HASH}.rlib", f"engine/debug/deps/axio_core-{HASH}.exe",
                f"engine/debug/deps/unknown-{HASH}.o", "debug/build/unknown/x", "debug/axio-desktop.exe",
                "debug/axio", "debug/examples/a", "debug/incremental/a", "debug/Nocturne/guide.json",
                "release/build/libc/a", "tmp/a", ".rustc_info.json", "engine/release/a"]
        for name in outside + rest:
            self.put(self.target / name)
        return sorted(outside)

    def use(self, loaded="", **env):
        # GitHub would show a notice that a test prints.
        with contextlib.redirect_stdout(io.StringIO()) as said:
            dependencies.use(self.root, self.target, {"LOADED": loaded, "LOOKED": "success", "NEAREST": "",
                                                      "KEY": self.key(), **env})
        return said.getvalue()

    def left(self):
        return sorted(p.relative_to(self.target).as_posix()
                      for p in self.target.rglob("*") if p.is_file())

    def test_only_outside_packages_stay(self):
        outside = self.built()
        dependencies.strip(self.root, self.target)
        self.assertEqual(self.left(), outside)

    def test_a_name_that_is_also_ours_stops_the_check(self):
        self.put(self.root / "apps/desktop/Cargo.lock", LOCK + LOCK.split("\n", 1)[1]
                 .replace("serde-json", "axio-core"))
        with self.assertRaisesRegex(SystemExit, "axio-core"):
            dependencies.strip(self.root, self.target)

    def test_a_found_cache_is_stripped_again_before_it_is_used(self):
        outside = self.built()
        said = self.use(self.key())
        self.assertIn("exactly these", said)
        self.assertNotIn("::", said)
        self.assertEqual(self.left(), outside)

    def test_an_older_set_is_stripped_by_the_lockfiles_of_the_pull_request(self):
        old = self.key()
        self.built()
        for name in ("gone", "libc-extra"):
            self.put(self.target / f"debug/build/{name}/{HASH}/out/a")
        # serde-json is now ours, libc has two versions, and gone left.
        second = LOCK[LOCK.rindex("[[package]]"):].replace("0.2.0", "0.3.0")
        ours = '[[package]]\nname = "serde-json"\nversion = "1.0.0"\n'
        kept = "version = 4\n" + LOCK[LOCK.rindex("[[package]]"):] + second + ours
        self.put(self.root / "Cargo.lock", kept + OWN)
        self.put(self.root / "apps/desktop/Cargo.lock", kept)
        said = self.use(old)
        self.assertIn("::notice::", said)
        self.assertIn("an older set", said)
        self.assertEqual(self.left(), sorted([
            f"debug/build/libc/{HASH}/out/a", f"engine/debug/build/libc-{HASH}/out/a",
            f"engine/debug/deps/liblibc-{HASH}.rmeta"]))

    def test_an_older_set_says_what_changed_since(self):
        old = self.key()
        _, _, locks, manifests = dependencies.CHANGES
        for names, whys in ((["apps/desktop/Cargo.lock"], [locks]), (["apps/desktop/Cargo.toml"], [manifests]),
                            (["apps/desktop/build.sh"], [manifests]),
                            (["Cargo.lock", "crates/axio-core/Cargo.toml"], [locks, manifests])):
            before = {name: (self.root / name).read_text(encoding="utf-8") for name in names}
            for name, text in before.items():
                line = "cargo build -p axio-git\n" if name.endswith(".sh") else "# changed\n"
                self.put(self.root / name, text + line)
            self.built()
            said = self.use(old)
            self.assertEqual([why for why in dependencies.CHANGES if why in said], whys)
            self.assertTrue(self.left())
            for name, text in before.items():
                self.put(self.root / name, text)

    def test_a_set_with_other_settings_is_never_used(self):
        # GitHub is only asked for others by name, but this is the last look.
        for loaded in (self.key(machine="cc 2"), self.key({"RUSTFLAGS": "-g"}),
                       self.key({"GITHUB_JOB": "window"}), "dependencies-"):
            with self.subTest(loaded):
                self.built()
                self.assertIn("builds everything", self.use(loaded, NEAREST=loaded))
                self.assertFalse(self.target.exists())

    def test_half_a_cache_is_thrown_away(self):
        self.built()
        self.assertIn("::notice::", self.use())
        self.assertFalse(self.target.exists())
        self.assertIn("builds everything", self.use())

    def test_a_job_says_why_it_builds_from_nothing(self):
        old = self.key()
        self.assertIn("::notice::", self.use())
        self.assertIn("None are saved for this job and system yet", self.use())
        for env, why in (({"LOOKED": "failure"}, "GitHub's cache could not be asked"),
                         ({"NEAREST": old}, "could not be fetched")):
            with self.subTest(why):
                self.assertIn("::warning::", self.use(**env))
                self.assertIn(why, self.use(**env))
        machine, settings, locks, _ = dependencies.CHANGES
        for key, whys in ((self.key(machine="cc 2"), [machine]), (self.key(rustc="rustc 2"), [settings]),
                          (self.key({"RUSTFLAGS": "-g"}, machine="cc 2"), [machine, settings])):
            with self.subTest(whys):
                said = self.use(KEY=key, NEAREST=old)
                self.assertIn("::notice::", said)
                self.assertEqual([why for why in dependencies.CHANGES if why in said], whys)
        self.put(self.root / "Cargo.lock", LOCK)
        self.assertIn("could not be fetched", self.use(NEAREST=old))
        said = self.use(KEY=self.key(machine="cc 2"), NEAREST=old)
        self.assertEqual([why for why in dependencies.CHANGES if why in said], [machine, locks])

    def test_every_manifest_of_the_real_repository_is_in_the_key(self):
        found = {pattern: {path.relative_to(ROOT).as_posix() for path in ROOT.glob(pattern)}
                 for pattern in dependencies.FILES}
        self.assertEqual([pattern for pattern, paths in found.items() if not paths], [])
        listed = subprocess.run(["git", "ls-files"], cwd=ROOT, check=True, capture_output=True,
                                text=True).stdout.splitlines()
        manifests = {path for path in listed if path.endswith((
            "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml"))}
        self.assertGreater(len(manifests), 10)
        self.assertEqual(manifests - set().union(*found.values()), set(),
                         "Add these to FILES in dependencies.py.")

    def test_the_real_repository_names_its_own_packages(self):
        own, outside = dependencies.packages(ROOT)
        self.assertLessEqual({"axio", "axio-core", "axio-desktop", "dictation"}, own)
        self.assertLessEqual({"gpui", "transcribe-cpp-sys"}, outside)


if __name__ == "__main__":
    unittest.main()
