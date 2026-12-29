"""Run check.sh with stand-ins for Cargo and the build, as if on Linux."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

DESKTOP = Path(__file__).resolve().parents[1]
CARGO = """#!/bin/bash
echo "cargo $*" >> "$CALLS"
[[ -z ${AXIO_KEEP_GOING:-} ]] || echo "The setting reached Cargo." >> "$CALLS"
if [[ -n ${FAIL:-} && $* == $FAIL ]]; then exit 7; fi
"""
BUILD = """#!/bin/bash
echo "build $*" >> "$CALLS"
if [[ -n ${FAIL_BUILD:-} ]]; then exit 9; fi
mkdir -p "$CARGO_TARGET_DIR/debug"
printf '#!/bin/sh\\n' > "$CARGO_TARGET_DIR/debug/axio"
chmod 755 "$CARGO_TARGET_DIR/debug/axio"
"""


@unittest.skipUnless(os.name == "posix", "requires Unix shell scripts")
class CheckTests(unittest.TestCase):
    def check(self, **extra):
        with tempfile.TemporaryDirectory() as home:
            home = Path(home)
            tools = home / "tools"
            tools.mkdir()
            shutil.copy2(DESKTOP / "check.sh", home)
            for path, text in ((tools / "cargo", CARGO), (home / "build.sh", BUILD),
                               (tools / "uname", "#!/bin/sh\necho Linux\n")):
                path.write_text(text)
                path.chmod(0o755)
            env = {k: v for k, v in os.environ.items() if not k.startswith(("AXIO_", "CARGO_"))}
            env.update(PATH=f"{tools}{os.pathsep}{os.environ['PATH']}", TMPDIR=str(home),
                       CALLS=str(home / "calls"), **extra)
            run = subprocess.run(["bash", str(home / "check.sh"), "--voice-local"], env=env,
                                 capture_output=True, text=True)
            return run, (home / "calls").read_text().splitlines()

    def test_every_check_runs_and_passes(self):
        run, calls = self.check()
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual([call.split()[:2] for call in calls], [
            ["cargo", "fmt"], ["cargo", "clippy"], ["cargo", "test"], ["build"],
            ["cargo", "clippy"], ["cargo", "test"], ["cargo", "clippy"], ["cargo", "test"],
            ["build", "--voice-local"],
        ])
        for call in calls:
            if call.startswith("cargo test"):
                self.assertIn("--no-fail-fast", call)

    def test_a_person_sees_the_first_fault_at_once(self):
        run, calls = self.check(FAIL="clippy*")
        self.assertEqual(run.returncode, 7)
        self.assertEqual(len(calls), 2)

    def test_a_hosted_run_shows_every_fault_and_still_fails(self):
        passing = self.check()[1]
        for fail in ("fmt*", "clippy*", "test*", "*voice-local*"):
            with self.subTest(fail=fail):
                run, calls = self.check(FAIL=fail, AXIO_KEEP_GOING="1")
                self.assertEqual(calls, passing)
                self.assertEqual(run.returncode, 1)
                self.assertIn("Failed: cargo ", run.stderr)

    def test_a_hosted_run_that_passes_is_green(self):
        run, _ = self.check(AXIO_KEEP_GOING="1")
        self.assertEqual(run.returncode, 0, run.stderr)

    def test_a_failed_build_ends_every_run(self):
        run, calls = self.check(FAIL_BUILD="1", AXIO_KEEP_GOING="1")
        self.assertEqual(run.returncode, 9)
        self.assertEqual(calls[-1], "build ")


if __name__ == "__main__":
    unittest.main()
