import unittest
from pathlib import Path

import mac

ROOT = Path(__file__).resolve().parents[2]


class MacTests(unittest.TestCase):
    def reason(self, text, marked="//!", path="src/tide.rs", files=None):
        """The reason for the lines that end with the mark, or for every line without one."""
        lines = text.split("\n")
        changed = [index for index, line in enumerate(lines, 1) if line.endswith(marked)]
        changed = changed or range(1, len(lines) + 1)
        return mac.reason(path, text, changed, (files or {}).get)

    def test_code_that_only_a_mac_builds_is_found(self):
        for text in (
            '#[cfg(target_os = "macos")]\nfn f() {\n    say(1); //!\n}',
            '#[cfg(target_os = "macos")]\n#[allow(dead_code)]\nfn f() {\n    say(1); //!\n}',
            '#[cfg(all(target_os = "macos", not(test)))]\nmod a {\n    fn f() {} //!\n}',
            '#[cfg(all(unix, not(target_os = "linux")))]\nfn f() {\n    say(1); //!\n}',
            '#[cfg(not(any(windows, target_os = "linux")))]\nfn f() {\n    say(1); //!\n}',
            '#[cfg(target_vendor = "apple")]\nfn f() {\n    say(1); //!\n}',
            '#[cfg(any(axio_appkit, axio_apple_voice))]\nfn f() {\n    say(1); //!\n}',
            '#[cfg(all(axio_appkit, feature = "tide"))]\nfn f() {\n    say(1); //!\n}',
            # Built elsewhere too, but only for tests.
            '#[cfg(any(test, target_os = "macos"))]\nfn f() {\n    say(1); //!\n}',
            '#[cfg(any(\n    target_os = "macos",\n))]\nfn f() {\n    say(1); //!\n}',
            '#![cfg(target_os = "macos")]\nfn f() {\n    say(1); //!\n}',
            'fn f() {\n    if cfg!(target_os = "macos") {\n        say(1); //!\n    }\n}',
            '#[cfg(target_os = "macos")]\nfn f() {\n    say("\n    a word //!\n"); }',
        ):
            with self.subTest(text=text):
                self.assertIn("`src/tide.rs` has code for the Mac in line", self.reason(text) or "")

    def test_a_condition_that_sets_the_mac_apart_is_found_either_way_round(self):
        for line in (
            '#[cfg(target_os = "macos")]', '#[cfg(not(target_os = "macos"))]',
            '#[cfg(any(windows, target_os = "linux"))]', '#[cfg(not(axio_appkit))]',
            'let tall = cfg!(target_os = "macos");', '#[cfg_attr(target_os = "macos", ignore)]',
            '    not(target_os = "macos"),', '    target_os = "macos",',
            '#[cfg(any(axio_appkit, //!\n    unix))]',
            '#[cfg(any(test, feature = "navigation-trial"))]',
        ):
            with self.subTest(line=line):
                self.assertIsNotNone(self.reason(line))

    def test_code_beside_it_is_not(self):
        gate = '#[cfg(target_os = "macos")]\n'
        for text in (
            f"{gate}fn f() {{ say(1); }}\nfn g() {{}} //!",
            f"fn g() {{}} //!\n{gate}mod a;",
            f'{gate}const A: &str = "}}";\nfn g() {{}} //!',
            f"fn f() {{\n    {gate}    say(1);\n    say(2); //!\n}}",
            'fn f() {\n    if cfg!(target_os = "macos") {\n        say(1);\n    }\n    say(2); //!\n}',
            '#[cfg(not(target_os = "macos"))]\nfn f() {\n    say(1); //!\n}',
        ):
            with self.subTest(text=text):
                self.assertIsNone(self.reason(text))
        for line in (
            "#[cfg(unix)]", "#[cfg(windows)]", "#[cfg(test)]", '#[cfg(feature = "tide")]',
            '#[cfg(any(target_os = "linux", target_os = "macos"))]',
            '#[cfg(any(feature = "navigation-trial", feature = "window-trial"))]',
            '// #[cfg(target_os = "macos")]', '/* target_os = "macos" */', "", "say(1);",
        ):
            with self.subTest(line=line):
                self.assertIsNone(self.reason(line))

    def test_a_comment_in_mac_code_is_not_code(self):
        text = '#[cfg(target_os = "macos")]\nfn f() {\n    // A word. //!\n\n    say(1);\n}'
        self.assertIsNone(self.reason(text))

    def test_a_module_that_only_a_mac_has_is_found_with_all_below_it(self):
        gate = '#[cfg(axio_appkit)]\n'
        for path, parent, text in (
            ("src/wave.rs", "src/main.rs", gate + "mod wave;"),
            ("src/wave/mod.rs", "src/lib.rs", gate + "pub(crate) mod wave;"),
            ("src/wave/deep/a.rs", "src/main.rs", gate + "mod wave;"),
            ("src/tide/wave.rs", "src/tide.rs", gate + "mod wave;"),
            ("src/tide/wave.rs", "src/tide/mod.rs", gate + "mod wave;"),
            ("src/tide/mac.rs", "src/tide.rs", gate + '#[path = "tide/mac.rs"]\nmod wave;'),
        ):
            with self.subTest(path=path, parent=parent):
                self.assertEqual(self.reason("fn f() {}", path=path, files={parent: text}),
                                 f"Only a Mac builds `{path}`.")
                other = text.replace(gate, "")
                self.assertIsNone(self.reason("fn f() {}", path=path, files={parent: other}))
        self.assertIsNone(self.reason("fn f() {}", path="src/waves.rs",
                                      files={"src/main.rs": gate + "mod wave;"}))

    def test_a_statement_that_starts_or_ends_a_program_is_found(self):
        for text in (
            'fn f() {\n    let a = Command::new("tide") //!\n        .spawn();\n}',
            'fn f() {\n    let a = Command::new("tide")\n        .arg("high") //!\n        .spawn();\n}',
            "fn f() {\n    runtime.run_process(Spec {\n        name, //!\n    })?;\n}",
            "fn f() {\n    child.kill()?; //!\n}", "fn f() {\n    libc::kill(pid, 9); //!\n}",
        ):
            with self.subTest(text=text):
                self.assertIn("starts or ends a program", self.reason(text) or "")
                self.assertIsNone(self.reason(text, path="tests/tide.rs"))
                self.assertIsNone(self.reason(f"#[cfg(test)]\nmod tests {{\n{text}\n}}"))
        for text in (
            'fn f() {\n    say(1); //!\n    Command::new("tide").spawn();\n    say(2); //!\n}',
            "fn f() {\n    if child.kill().is_ok() {\n        say(1); //!\n    }\n}",
            "fn f() {\n    fs::remove_file(path)?; //!\n}",
        ):
            with self.subTest(text=text):
                self.assertIsNone(self.reason(text))

    def test_a_manifest_counts_unless_it_only_names_and_versions(self):
        for line in (
            'serde = { version = "1", features = ["derive"] }', "[target.'cfg(unix)'.dependencies]",
            "[features]", 'tide = []', "default-features = false", "opt-level = 3",
        ):
            with self.subTest(line=line):
                self.assertIsNotNone(self.reason(line, path="crates/tide/Cargo.toml"))
        for line in (
            "[package]", 'version = "0.2.0"', 'tide = { path = "../tide" }', 'serde_json = "1"',
            'members = ["crates/tide"]', '    "crates/tide",', "# A word.", "publish = false", "",
            "edition.workspace = true",
        ):
            with self.subTest(line=line):
                self.assertIsNone(self.reason(line, path="crates/tide/Cargo.toml"))

    def test_a_lockfile_counts_only_for_outside_packages(self):
        for line in ('checksum = "00"', 'source = "registry+https://example.com"'):
            self.assertEqual(self.reason(line, path="Cargo.lock"),
                             "`Cargo.lock` changes an outside package.")
        self.assertIsNone(self.reason('[[package]]\nname = "tide"\nversion = "2"\n "wave",',
                                      path="Cargo.lock"))

    def test_scripts_and_workflows_count_where_they_name_or_run_on_a_mac(self):
        jobs = ("jobs:\n  linux:\n    runs-on: ubuntu-latest\n    steps:\n      - run: tide{}\n"
                "  mac:\n    # A word.\n    runs-on: macos-latest\n    steps:\n      - run: tide{}\n")
        path = ".github/workflows/tide.yml"
        self.assertIsNone(self.reason(jobs.format("#!", ""), "#!", path))
        self.assertEqual(self.reason(jobs.format("", "#!"), "#!", path),
                         f"`{path}` changes a job on a Mac in line 10.")
        for line, found in (('if [ "$(uname)" = Darwin ]', True), ("xcrun swiftc a", True),
                            ("tide", False), ("# On macOS.", False), ("machine", False)):
            with self.subTest(line=line):
                self.assertEqual(bool(self.reason(line, path="scripts/tide.sh")), found)
        line = 'os = "macos-latest"'
        self.assertIsNotNone(self.reason(line, path=".github/ci/verify.py"))
        for path in (".github/ci/changes.py", ".github/ci/test_tide.py", "docs/tide.txt"):
            self.assertIsNone(self.reason(line, path=path))

    def test_a_condition_that_cannot_be_read_is_an_error(self):
        # changes.py then asks for everything.
        with self.assertRaises(ValueError):
            self.reason('fn f() {} //!\n#[cfg(any(target_os = "macos", ?))]\nfn g() {}')

    def test_the_scripts_that_stay_on_linux_exist(self):
        for path in mac.LINUX_SCRIPTS:
            self.assertTrue((ROOT / path).is_file(), path)

    def test_the_mac_code_of_this_repository_is_found(self):
        def read(path):
            file = ROOT / path
            return file.read_text(encoding="utf-8") if file.is_file() else None

        for path in ("desktop/src/editor.rs", "crates/axio-runtime/src/credentials/keychain.rs"):
            with self.subTest(path=path):
                self.assertTrue(mac.in_mac_module(path, read))
        for path in ("desktop/src/portable.rs", "desktop/src/files.rs", "src/usage.rs"):
            with self.subTest(path=path):
                self.assertFalse(mac.in_mac_module(path, read))
        self.assertTrue(mac.regions("desktop/src/keys.rs", read("desktop/src/keys.rs"))[0])
        # Every condition can be read, so no file asks for everything by mistake.
        for folder in ("crates", "desktop", "src", "tests"):
            for file in (ROOT / folder).rglob("*.rs"):
                path = file.relative_to(ROOT).as_posix()
                if "/target/" not in path:
                    mac.regions(path, read(path))


if __name__ == "__main__":
    unittest.main()
