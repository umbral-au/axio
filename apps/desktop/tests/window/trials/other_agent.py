import os
import sys
from trials import original
from voice_trials import app, run_trial, verify

ORDER = 3


# The made-up turn runs no engine: the trial writes its record itself.
def run(ctx):
    harbour, state = ctx.root / "harbour", ctx.root / "harbour-data"
    for folder in [harbour, state]:
        folder.mkdir(mode=0o700)
    (harbour / "wave.txt").write_bytes(original)
    run = run_trial([app.resolve(), "--window-trial", harbour, "--test-other-agent"], cwd=ctx.root,
                    # A question has to stand for 0.7 s before an answer counts.
                    env=dict(os.environ, AXIO_DIR=str(state)), timeout=90)
    verify(run)
    if b"Message box passed." not in run.stdout:
        sys.exit("The trial of the row below the draft did not finish.")
    if b"Another agent passed." not in run.stdout:
        sys.exit("The trial of another agent's turn did not finish.")
    if b"Notifications passed." not in run.stdout:
        sys.exit("The trial of notifications did not finish.")
    if (harbour / "wave.txt").read_bytes() != original:
        sys.exit("The trial of another agent's turn wrote to the project.")
