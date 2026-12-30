"""shipped.py against real Cargo, in a made-up workspace without outside packages."""
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import shipped

PACKAGE = '[package]\nname = "{}"\nversion = "0.1.0"\nedition = "2024"\n'
# The program uses a door, which uses a lock. The lock has the switch.
DOOR = '[dependencies]\nlock = { path = "../lock" }\n'
LOCK = "[features]\ntrial = []\n"
PROGRAM = '[dependencies]\ndoor = { path = "../door" }\n'
ASKS = 'lock = { path = "../lock", features = ["trial"] }\n'


class ShippedTests(unittest.TestCase):
    def switches(self, program=PROGRAM, door=DOOR, lock=LOCK):
        with tempfile.TemporaryDirectory() as home:
            home = Path(home)
            (home / "Cargo.toml").write_text(
                '[workspace]\nresolver = "3"\nmembers = ["program", "door", "lock"]\n')
            for name, rest in (("program", program), ("door", door), ("lock", lock)):
                (home / name / "src").mkdir(parents=True)
                (home / name / "Cargo.toml").write_text(PACKAGE.format(name) + rest)
                (home / name / "src/lib.rs").touch()
            subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=home, check=True,
                           capture_output=True)
            return shipped.switches("program", home)

    def test_a_program_without_a_switch_passes(self):
        self.assertEqual(self.switches(), [])

    def test_tests_may_ask_for_it(self):
        asks = "[dev-dependencies]\n" + ASKS
        self.assertEqual(self.switches(program=PROGRAM + asks), [])
        self.assertEqual(self.switches(door=DOOR + asks), [])

    def test_a_switch_that_reaches_the_program_is_found(self):
        for change in (
            dict(program=PROGRAM + ASKS),
            dict(door="[dependencies]\n" + ASKS),
            dict(program=PROGRAM + "[target.'cfg(windows)'.dependencies]\n" + ASKS),
            dict(program=PROGRAM + "[target.'cfg(target_os = \"macos\")'.dependencies]\n" + ASKS),
            dict(lock='[features]\ndefault = ["trial"]\ntrial = []\n'),
            dict(door=DOOR + '[features]\ndefault = ["fast"]\nfast = ["lock/trial"]\n'),
        ):
            with self.subTest(change=change):
                self.assertEqual(self.switches(**change), ["lock/trial"])

    def test_the_apps_window_trials_count_too(self):
        self.assertEqual(self.switches(
            lock='[features]\ndefault = ["window-trial"]\nwindow-trial = []\n'),
            ["lock/window-trial"])

    def test_no_answer_is_not_a_pass(self):
        with patch("subprocess.run") as run:
            run.return_value.stdout = "door v0.1.0 (/door)|\n"
            with self.assertRaises(SystemExit):
                shipped.switches("program", shipped.ROOT)

    def test_a_switch_stops_the_check(self):
        with patch.object(shipped, "switches", return_value=["lock/trial"]):
            with self.assertRaisesRegex(SystemExit, "axio would ship with lock/trial"):
                shipped.main(["axio"])


if __name__ == "__main__":
    unittest.main()
