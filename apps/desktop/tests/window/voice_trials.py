"""Drive the voice controls of the app in a real window, for `check.sh --voice-window`.

Both scripts share the program, timeout diagnostics and completion check.
"""
import os
from pathlib import Path
import subprocess
import sys

app = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug" / ("axio-desktop.exe" if os.name == "nt" else "axio-desktop")


def show(output):
    sys.stdout.buffer.write(output or b"")
    sys.stdout.flush()


def short_prompt(home):
    """Gives the shells of a trial a prompt that is as long on every machine.

    A system's own can hold the machine's name. If the typed line then ends in the
    last column, zsh adds a space when it draws the line again.
    """
    for name in [".zshrc", ".bash_profile"]:
        if not (home / name).exists():
            (home / name).write_text("PS1='reef> '\n")


def run_trial(command, *, cwd, env, timeout, stdin=None):
    if os.name == "posix":
        # The app takes this folder for the home of its shells.
        short_prompt(Path(env["AXIO_DIR"]))
    try:
        return subprocess.run(command, cwd=cwd, env=env, timeout=timeout, stdin=stdin,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    except subprocess.TimeoutExpired as error:
        # run kills and waits for the app, collecting the reader's output on Windows.
        show(error.stdout)
        raise


def verify(run):
    show(run.stdout)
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
        run = run_trial([app.resolve(), "--window-trial", "-", option],
                        cwd=root, env=env, timeout=90)
        verify(run)
        if done not in run.stdout:
            sys.exit(f"{option} did not finish.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
