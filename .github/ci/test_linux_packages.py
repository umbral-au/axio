"""Run linux_packages.sh with stand-ins, so nothing is downloaded or installed."""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("linux_packages.sh")
TOOLS = {
    # The first FAILURES downloads fail, as one that ran out of time does.
    "timeout": """#!/bin/bash
echo "timeout $*" >> "$CALLS"
count=$(grep -c '^timeout' "$CALLS")
if ((count <= FAILURES)); then exit 124; fi
while [[ $1 == --* ]]; do shift; done
shift
exec "$@"
""",
    "sudo": '#!/bin/bash\nexec "$@"\n',
    "apt-get": """#!/bin/bash
echo "apt-get $*" >> "$CALLS"
if [[ $* == *--no-download* ]]; then exit "${INSTALL:-0}"; fi
""",
}


@unittest.skipUnless(os.name == "posix", "requires Unix shell scripts")
class LinuxPackageTests(unittest.TestCase):
    def install(self, failures, **extra):
        with tempfile.TemporaryDirectory() as home:
            for name, text in TOOLS.items():
                (Path(home) / name).write_text(text)
                (Path(home) / name).chmod(0o755)
            calls = Path(home) / "calls"
            env = dict(os.environ, PATH=home + os.pathsep + os.environ["PATH"],
                       CALLS=str(calls), FAILURES=str(failures), **extra)
            run = subprocess.run([str(SCRIPT)], env=env, capture_output=True, text=True)
            return run.returncode, calls.read_text().splitlines()

    def test_packages_are_downloaded_within_three_minutes_and_then_installed(self):
        status, calls = self.install(0)
        self.assertEqual(status, 0)
        self.assertEqual([call.split()[0] for call in calls],
                         ["timeout", "apt-get", "apt-get", "apt-get"])
        self.assertRegex(calls[0], r"^timeout (--\S+ )*180 ")
        self.assertEqual(calls[1], "apt-get update")
        self.assertIn("--download-only", calls[2])
        self.assertIn("--no-download", calls[3])
        for package in ("libasound2-dev", "mesa-vulkan-drivers", "xvfb", "espeak-ng",
                        "libspeexdsp1", "libsdl2-2.0-0"):
            for call in calls[2:]:
                self.assertIn(f" {package}", call)

    def test_a_slow_download_is_tried_once_more(self):
        status, calls = self.install(1)
        self.assertEqual(status, 0)
        self.assertEqual(sum(call.startswith("timeout") for call in calls), 2)
        self.assertIn("--no-download", calls[-1])

    def test_a_second_slow_download_fails_without_installing(self):
        status, calls = self.install(2)
        self.assertEqual(status, 124)
        self.assertEqual(sum(call.startswith("timeout") for call in calls), 2)
        self.assertFalse(any("--no-download" in call for call in calls))

    def test_a_failed_installation_fails(self):
        self.assertEqual(self.install(0, INSTALL="100")[0], 100)
