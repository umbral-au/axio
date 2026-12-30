"""Drive the voice controls of the app in a real window, for `check.sh --voice-window`.

trials.py takes `app` and `verify` from here, so a change to either is checked
with both scripts.
"""
import os
from pathlib import Path
import subprocess
import sys

app = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug" / ("axio-desktop.exe" if os.name == "nt" else "axio-desktop")


def verify(run):
    sys.stdout.buffer.write(run.stdout)
    sys.stdout.flush()
    run.check_returncode()
    # The native event loop can exit successfully even after a failed assertion.
    if b"Window script completed." not in run.stdout.splitlines():
        sys.exit("The window script stopped before completing all assertions.")


def main(root):
    # Only the path checks need to pass. No component should be loaded.
    empty = root / "empty"
    empty.touch()
    env = {k: v for k, v in os.environ.items() if not k.startswith("AXIO_")}
    for key in ["AXIO_SDL2", "AXIO_ESPEAK_NG", "AXIO_SPEEXDSP", "AXIO_VOSK"]:
        env[key] = str(empty)
    env.update(AXIO_DIR=str(root), AXIO_VOSK_MODEL=str(root), AXIO_VOICE_SOURCE="sample-conversation")
    for option, done in [("--test-voice-settings", b"Voice settings passed."),
                         ("--test-dictation", b"Dictation key passed.")]:
        run = subprocess.run([app.resolve(), "--window-trial", "-", option],
                             cwd=root, env=env, timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        verify(run)
        if done not in run.stdout:
            sys.exit(f"{option} did not finish.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
