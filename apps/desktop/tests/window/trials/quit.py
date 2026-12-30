import os
import sys
from trials import original
from voice_trials import app, run_trial, verify

ORDER = 3


def run(ctx):
    runs = [(app, "--test-interaction"), (app, "--test-presses"),
            # The questions also stand beside the Mac's own text.
            (ctx.root / "appkit-trial", "--test-presses"),
            (app, "--test-quit"), (app, "--test-after-quit")]
    for program, mode in runs:
        if program != app and sys.platform != "darwin":
            continue
        run = run_trial([program.resolve(), "--window-trial", ctx.other, mode], cwd=ctx.root,
                        # A question has to stand for 0.7 s before an answer counts. The
                        # presses wait for that about 70 times.
                        env=dict(os.environ, AXIO_DIR=str(ctx.shutdown)),
                        timeout=180 if mode == "--test-presses" else 90)
        verify(run)
        if mode == "--test-interaction" and b"Part of a change passed." not in run.stdout:
            sys.exit("The trial of a change that is too long to show did not finish.")
        if mode == "--test-interaction" and b"Another agent passed." not in run.stdout:
            sys.exit("The trial of another agent's turn did not finish.")
        if mode == "--test-presses" and b"Presses passed." not in run.stdout:
            sys.exit("The trial of which press answers a question did not finish.")
        if mode == "--test-interaction" and b"Notifications passed." not in run.stdout:
            sys.exit("The trial of notifications did not finish.")
    if (ctx.other / "wave.txt").read_bytes() != original:
        sys.exit("An application quit wrote an edit to the project.")
