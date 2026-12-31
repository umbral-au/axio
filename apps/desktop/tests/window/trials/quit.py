import os
import sys
from trials import original
from voice_trials import app, run_trial, verify

ORDER = 3


def run(ctx):
    runs = [(app, "--test-interaction"),
            (app, "--test-keyboard"), (app, "--test-keyboard-presses"),
            (app, "--test-question-moves"),
            # The questions also stand beside the Mac's own text.
            (ctx.root / "appkit-trial", "--test-question-moves"),
            (app, "--test-question-presses"), (app, "--test-question-keys"),
            (app, "--test-quit"), (app, "--test-after-quit")]
    for program, mode in runs:
        if program != app and sys.platform != "darwin":
            continue
        run = run_trial([program.resolve(), "--window-trial", ctx.other, mode], cwd=ctx.root,
                        # A question has to stand for 0.7 s before an answer counts.
                        env=dict(os.environ, AXIO_DIR=str(ctx.shutdown)), timeout=90)
        verify(run)
        if mode == "--test-interaction" and b"Part of a change passed." not in run.stdout:
            sys.exit("The trial of a change that is too long to show did not finish.")
        if mode.startswith("--test-keyboard") and b"Keyboard after questions passed." not in run.stdout:
            sys.exit("The trial of the keyboard after a question did not finish.")
        if mode == "--test-question-moves" and b"Questions that move passed." not in run.stdout:
            sys.exit("The trial of questions whose buttons move did not finish.")
        if mode == "--test-question-presses" and b"Presses on questions passed." not in run.stdout:
            sys.exit("The trial of which press answers a question did not finish.")
        if mode == "--test-question-keys" and b"Keys after early presses passed." not in run.stdout:
            sys.exit("The trial of the keys after a press that came too early did not finish.")
    if (ctx.other / "wave.txt").read_bytes() != original:
        sys.exit("An application quit wrote an edit to the project.")
