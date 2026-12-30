"""The build cache holds outside packages only, under a name that fits one build."""
import contextlib
import io
from pathlib import Path
import tempfile
import unittest

import dependencies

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
            "rust-toolchain.toml": "1", "crates/axio-core/Cargo.toml": "[package]\n",
            "desktop/Cargo.toml": "[profile.dev]\ndebug = 0\n",
            "desktop/Cargo.lock": LOCK + '[[package]]\nname = "dictation"\nversion = "0.1.0"\n',
            "desktop/rust-toolchain.toml": "2", "desktop/dictation/Cargo.toml": "[package]\n",
            "desktop/.cargo/config.toml": "[env]\n",
            "desktop/check.sh": "lint --features voice\necho 'A trial.'\n",
            "desktop/build.sh": "cargo build --locked\n", "desktop/fetch.sh": "cargo fetch\n",
            ".github/ci/linux_packages.sh": "libasound2-dev\n",
            ".github/ci/dependencies.py": "# this\n",
        }.items():
            self.put(self.root / path, text)
        self.env = {"ImageOS": "win25", "ImageVersion": "20261213.1", "RUNNER_ARCH": "X64",
                    "CARGO_TARGET_DIR": "D:/target", "PATH": "/bin"}

    def put(self, path, text=""):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def key(self, env=(), rustc="rustc 1.0.0"):
        return dependencies.key(self.root, {**self.env, **dict(env)}, lambda folder: rustc)

    def test_everything_that_changes_a_build_changes_the_key(self):
        first = self.key()
        self.assertEqual(first, self.key())
        self.assertTrue(first.startswith("dependencies-win25-20261213.1-"))
        for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml",
                     "crates/axio-core/Cargo.toml", "desktop/Cargo.toml", "desktop/Cargo.lock",
                     "desktop/rust-toolchain.toml", "desktop/dictation/Cargo.toml",
                     "desktop/.cargo/config.toml", ".github/ci/linux_packages.sh",
                     ".github/ci/dependencies.py"):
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
                path = self.root / "desktop" / name
                before = path.read_text(encoding="utf-8")
                self.put(path, before + line)
                self.assertNotEqual(self.key(), first)
                self.put(path, before)
        for change in ({"ImageVersion": "20261220.1"}, {"RUNNER_ARCH": "ARM64"},
                       {"RUSTFLAGS": "-Ctarget-cpu=native"}, {"CARGO_PROFILE_DEV_DEBUG": "1"},
                       {"CL": "/O1"}, {"CARGO_TARGET_DIR": "D:/other"}):
            with self.subTest(change):
                self.assertNotEqual(self.key(change), first)
        self.assertNotEqual(self.key(rustc="rustc 1.0.1"), first)

    def test_a_new_window_trial_keeps_the_key(self):
        first = self.key()
        path = self.root / "desktop/check.sh"
        self.put(path, path.read_text(encoding="utf-8") + "echo 'Another trial.'\n")
        self.assertEqual(self.key({"PATH": "/other"}), first)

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
                                    "GITHUB_OUTPUT": str(output)}, lambda folder: "rustc 1.0.0")
        self.assertRegex(output.read_bytes(), rb"\Akey=dependencies-win25-20261213\.1-[0-9a-f]{32}\n\Z")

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
            dependencies.key(self.root, {"PATH": "/bin"}, lambda folder: "rustc")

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

    def use(self, hit):
        # GitHub would show a notice that a test prints.
        with contextlib.redirect_stdout(io.StringIO()) as said:
            dependencies.use(self.root, self.target, hit)
        return said.getvalue()

    def left(self):
        return sorted(p.relative_to(self.target).as_posix()
                      for p in self.target.rglob("*") if p.is_file())

    def test_only_outside_packages_stay(self):
        outside = self.built()
        dependencies.strip(self.root, self.target)
        self.assertEqual(self.left(), outside)

    def test_a_name_that_is_also_ours_stops_the_check(self):
        self.put(self.root / "desktop/Cargo.lock", LOCK + LOCK.split("\n", 1)[1]
                 .replace("serde-json", "axio-core"))
        with self.assertRaisesRegex(SystemExit, "axio-core"):
            dependencies.strip(self.root, self.target)

    def test_a_found_cache_is_stripped_again_before_it_is_used(self):
        outside = self.built()
        self.assertNotIn("::", self.use("true"))
        self.assertEqual(self.left(), outside)

    def test_half_a_cache_is_thrown_away(self):
        for hit in ("", "false"):
            with self.subTest(hit=hit):
                self.built()
                self.assertIn("::notice::", self.use(hit))
                self.assertFalse(self.target.exists())
                self.assertIn("Building everything", self.use(hit))

    def test_the_real_repository_names_its_own_packages(self):
        own, outside = dependencies.packages(Path(__file__).resolve().parents[2])
        self.assertLessEqual({"axio", "axio-core", "axio-desktop", "dictation"}, own)
        self.assertLessEqual({"gpui", "transcribe-cpp-sys"}, outside)


if __name__ == "__main__":
    unittest.main()
