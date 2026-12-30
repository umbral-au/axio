import os
import sys
from trials import original
from voice_trials import app, run_trial, verify

ORDER = 3


def run(ctx):
    for mode in ["--test-interaction", "--test-keyboard", "--test-quit", "--test-after-quit"]:
        run = run_trial([app.resolve(), "--window-trial", ctx.other, mode], cwd=ctx.root,
                        # A question has to stand for 0.7 s before an answer counts.
                        env=dict(os.environ, AXIO_DIR=str(ctx.shutdown)), timeout=90)
        verify(run)
        if mode == "--test-interaction" and b"Part of a change passed." not in run.stdout:
            sys.exit("The trial of a change that is too long to show did not finish.")
        if mode == "--test-interaction" and b"Another agent passed." not in run.stdout:
            sys.exit("The trial of another agent's turn did not finish.")
        if mode == "--test-interaction" and b"Notifications passed." not in run.stdout:
            sys.exit("The trial of notifications did not finish.")
        if mode == "--test-keyboard" and b"Keyboard after questions passed." not in run.stdout:
            sys.exit("The trial of the keyboard after a question did not finish.")
    if (ctx.other / "wave.txt").read_bytes() != original:
        sys.exit("An application quit wrote an edit to the project.")
