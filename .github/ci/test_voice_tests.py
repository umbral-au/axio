import re
import subprocess
import unittest
from pathlib import Path

from voice_tests import APP, UNSEEN, changed, tests

ROOT = Path(__file__).resolve().parents[2]
SOURCES = APP.removesuffix("main.rs")
VOICE = '#[cfg(feature = "voice-local")]\n'


def repository():
    listed = subprocess.run(["git", "ls-files", "-z", "--", "apps/desktop/*.rs", "crates/*.rs"], cwd=ROOT,
                            check=True, capture_output=True).stdout.decode()
    return {path: (ROOT / path).read_text(encoding="utf-8") for path in listed.split("\0")
            if path and (ROOT / path).is_file()}


def chosen():
    """The parts of names that the check of local voice gives to Cargo, which runs what holds one."""
    script = (ROOT / "apps/desktop/check.sh").read_text(encoding="utf-8")
    return re.search(r"(?ms)^voice_tests=\((.+?)^\)$", script)[1].split()


def left_out(files):
    return [name for name, needed in tests(files).items() if needed and not any(part in name for part in chosen())]


class VoiceTestTests(unittest.TestCase):
    def needed(self, main, **others):
        files = {APP: main} | {f"{SOURCES}{name}.rs": text for name, text in others.items()}
        return sorted(name for name, needed in tests(files).items() if needed)

    def test_no_test_that_needs_local_voice_is_left_out(self):
        found = tests(repository())
        self.assertGreater(len(found), 1000)
        self.assertGreater(sum(found.values()), 60)
        self.assertEqual(left_out(repository()), [], "Without local voice these don't run or expect something else. "
                                                     "Put each in a module `voice` or name it in voice_tests in check.sh.")
        for part in chosen():
            with self.subTest(part=part):
                self.assertTrue([name for name, needed in found.items() if needed and part in name],
                                "No test that needs local voice has this in its name.")

    def test_a_new_test_in_any_file_of_the_app_is_noticed(self):
        files = repository()
        test = f"\n{VOICE}#[test]\nfn a_reef_hums() {{}}\n"
        for path, name in (("keys", "keys"), ("ui/turn", "ui::turn"), ("agent/tests", "agent::tests"),
                           ("activity/page", "ui::activity"), ("main", "")):
            with self.subTest(path=path):
                path = f"{SOURCES}{path}.rs"
                self.assertEqual(left_out(files | {path: files[path] + test}),
                                 [f"{name}::a_reef_hums".removeprefix("::")])

    def test_a_test_with_the_feature_in_it_or_around_it_needs_local_voice(self):
        for main in (f"mod reef {{ {VOICE} #[test] fn hums() {{}} #[test] fn rests() {{}} }}",
                     f"mod reef {{ #[test] {VOICE} fn hums() {{}} }}",
                     '#[cfg(all(test, feature = "voice-local"))] mod reef { #[test] fn hums() {} }',
                     '#[cfg(all(test, feature = "audio-fixtures"))] mod reef { #[test] fn hums() {} }',
                     '#[cfg(test)] mod reef { #[test] fn hums() { if cfg!(feature = "voice-local") {} } '
                     '#[test] fn rests() {} }',
                     f"mod reef {{ #[test] fn hums() {{ let tide = [1, {VOICE} 2]; }} #[test] fn rests() {{}} }}"):
            with self.subTest(main=main):
                self.assertEqual(self.needed(main), ["reef::hums"])

    def test_code_beside_the_tests_counts_for_their_whole_module(self):
        tide = f"{VOICE} const TIDE: u8 = 1;"
        both = "#[test] fn hums() {} #[test] fn rests() {}"
        self.assertEqual(self.needed(f"#[cfg(test)] mod reef {{ {tide} {both} }} #[test] fn alone() {{}}"),
                         ["reef::hums", "reef::rests"])
        self.assertEqual(self.needed("#[cfg(test)] mod reef;", reef=tide + both), ["reef::hums", "reef::rests"])
        self.assertEqual(self.needed("#[cfg(test)] mod reef;", **{
            "reef/mod": "mod tide; mod life;", "reef/tide": tide, "reef/life": both}),
            ["reef::life::hums", "reef::life::rests"])

    def test_a_module_in_a_file_of_its_own_is_followed(self):
        test = "#[test] fn hums() {}"
        for main, others, name in (
            (f"{VOICE} mod reef;", {"reef": test}, "reef::hums"),
            (f"{VOICE} mod reef;", {"reef": "mod life;", "reef/life": test}, "reef::life::hums"),
            (f'{VOICE} #[path = "deep/sea.rs"] mod reef;', {"deep/sea": "mod life;", "deep/life": test},
             "reef::life::hums"),
        ):
            with self.subTest(main=main, others=others):
                self.assertEqual(self.needed(main, **others), [name])
        with self.assertRaises(KeyError):
            self.needed("mod reef;")

    def test_what_a_file_or_module_says_about_itself_counts_for_all_of_it(self):
        inner = '#![cfg(all(test, windows, feature = "voice-local"))]\n'
        both = "#[test] fn hums() {} #[test] fn rests() {}"
        for main, others in (
            ("mod reef;", {"reef": f"{inner} use tide::Tide; {both}"}),
            ("mod reef;", {"reef": f"// The reef.\n#![allow(dead_code)]\n{inner}{both}"}),
            (f"mod reef {{ {inner}{both} }} #[test] fn alone() {{}}", {}),
            # Code beside the tests, in a file that says itself that it is only for tests.
            ("mod reef;", {"reef": f"#![cfg(test)] {VOICE} const TIDE: u8 = 1; {both}"}),
        ):
            with self.subTest(main=main, others=others):
                self.assertEqual(self.needed(main, **others), ["reef::hums", "reef::rests"])
        self.assertEqual(self.needed("mod reef;", reef=f"{inner} mod life;", **{"reef/life": both}),
                         ["reef::life::hums", "reef::life::rests"])
        self.assertEqual(self.needed("mod reef;", reef=f'#![cfg(any(test, feature = "voice-local"))] {both}'), [])

    def test_a_file_that_nothing_leads_to_cannot_be_judged(self):
        test = "#[test] fn hums() {}"
        with self.assertRaisesRegex(ValueError, "sea.rs"):
            self.needed("", sea=VOICE + test)

    def test_a_test_that_names_what_local_voice_changes_needs_it(self):
        both = "#[test] fn hums() { tide(); } #[test] fn rests() {}"
        for changes in (f"fn tide() {{ {VOICE} wave(); }}",
                        f"pub const fn tide(of: [u8; 2]) {{ {VOICE} wave(); }}",
                        f'{VOICE} fn tide() {{}} #[cfg(not(feature = "voice-local"))] fn tide() {{}}',
                        'const tide: [bool; 1] = [cfg!(feature = "voice-local")];',
                        f"static tide: &[&'static str] = &[{VOICE} WAVE];",
                        # An attribute that names the feature doesn't have to take the function away.
                        'pub fn tide(Clip { count }: Clip) -> usize { count + usize::from(cfg!(feature = "voice-local")) }',
                        'fn tide<T: Fn(u8)>(wave: T, Size { width, .. }: Size) { if cfg!(feature = "voice-local") {} }',
                        '#[cfg_attr(feature = "voice-local", inline)] fn tide() { if cfg!(feature = "voice-local") {} }',
                        '#[cfg(any(test, feature = "voice-local"))] fn tide() { if cfg!(feature = "voice-local") {} }',
                        '#[cfg(any(windows, feature = "voice-local"))] fn tide() {}'):
            with self.subTest(changes=changes):
                self.assertEqual(self.needed(f"{changes} mod reef {{ {both} }}"), ["reef::hums"])
                self.assertEqual(self.needed("mod sea; mod reef;", sea=changes, reef=both), ["reef::hums"])
                # A helper beside the tests counts for all of them.
                self.assertEqual(self.needed(f"{changes} #[cfg(test)] mod reef {{ fn wet() {{ tide(); }} "
                                             "#[test] fn hums() { wet(); } #[test] fn rests() {} }"),
                                 ["reef::hums", "reef::rests"])

    def test_what_local_voice_changes_unseen_is_still_there(self):
        unseen = {(path, name) for path, names in UNSEEN.items() for name in names}
        self.assertEqual(unseen - changed(repository()), set(), "Take these out of UNSEEN.")

    def test_a_test_on_one_system_only_is_a_test(self):
        for attribute in ("cfg_attr(windows, test)", "cfg_attr(all(unix, not(miri)), tokio::test)"):
            with self.subTest(attribute=attribute):
                self.assertEqual(tests({APP: f"#[{attribute}] fn hums() {{}}"}), {"hums": False})
                self.assertEqual(self.needed(f"{VOICE} #[{attribute}] fn hums() {{}}"), ["hums"])
        for attribute in ("cfg_attr(not(test), allow(dead_code))", "cfg_attr(all(unix, test), allow(dead_code))"):
            with self.subTest(attribute=attribute):
                self.assertEqual(tests({APP: f"#[{attribute}] fn hums() {{}}"}), {})

    def test_other_tests_are_left_to_the_job_beside(self):
        for main in ("#[test] fn hums() {}",
                     f"{VOICE} fn tide() {{}} #[test] fn hums() {{}}",
                     f"{VOICE} use reef::Tide; #[test] fn hums() {{}}",
                     '#[cfg(any(test, feature = "voice-local"))] mod reef { #[test] fn hums() {} }',
                     '#[test] fn hums() { /* feature = "voice-local" */ }',
                     '#[test] fn hums() { "feature = \\"voice-local\\""; }',
                     '#[cfg(feature = "window-trial")] #[test] fn hums() {}',
                     f"{VOICE} fn tide() {{}} #[test] fn hums() {{ reef.tide(); }}",
                     f"fn tide() {{ {VOICE} wave(); }} #[test] fn hums() {{ /* tide() */ }} #[test] fn tide() {{}}"):
            with self.subTest(main=main):
                self.assertEqual(self.needed(main), [])


if __name__ == "__main__":
    unittest.main()
