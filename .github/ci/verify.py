"""Run the same offline checks in CI and release rehearsal.

A failed check does not stop the next, so one run shows every fault.
"""
import os
import pathlib
import subprocess
import sys
import tempfile

failed = []


def run(command, **kwargs):
    if subprocess.run(command, **kwargs).returncode:
        failed.append(" ".join(command))


run([sys.executable, "-B", ".github/ci/shipped.py", "axio"])
if sys.platform.startswith("linux"):
    run(["cargo", "fmt", "--all", "--", "--check"])
else:
    # Linux ran these with the other CI tests. Only here is there the zsh or
    # the PowerShell that people paste the install steps into.
    run([sys.executable, "-B", "-m", "unittest", "discover",
         "-s", ".github/ci", "-p", "test_install.py"])
run(["cargo", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"])

with tempfile.TemporaryDirectory(dir=os.environ["RUNNER_TEMP"]) as root:
    env = dict(os.environ, TMPDIR=root, TEMP=root, TMP=root)
    before = len(failed)
    run(["cargo", "test", "--no-fail-fast", "--locked", "--workspace"], env=env)
    # The live check's offline tests, with the axio the tests built. Without
    # one there is nothing to test, and the failure above says why.
    axio = "target/debug/axio" + (".exe" if os.name == "nt" else "")
    if len(failed) == before or pathlib.Path(axio).exists():
        run([sys.executable, "-B", ".github/ci/side_by_side.py", "scripts"],
            env=dict(env, AXIO_LIVE_TEST_BINARY=axio))
    leftovers = sum(1 for _ in pathlib.Path(root).iterdir())
    if leftovers:
        failed.append(f"Test run left {leftovers} temporary entries behind.")
if failed:
    raise SystemExit("Failed:\n" + "\n".join(failed))
