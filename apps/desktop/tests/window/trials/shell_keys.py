import os
import sys
from voice_trials import app, run_trial, verify

ORDER = 21


# Holds Return in the shells of two projects.
def run(ctx):
    # The prompt on Windows names the folder, and the line has to fit beside it.
    shore, cove, state = (ctx.root / name for name in ["keys", "keys2", "keys-data"])
    for folder in [shore, cove, state]:
        folder.mkdir(mode=0o700)
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", shore, "--test-shell-keys"], cwd=ctx.root,
                    # The terminal needs the shell of whoever runs this.
                    env=dict(os.environ, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                             AXIO_TRIAL_OTHER=str(cove)),
                    timeout=90)
    verify(run)
    if b"Keys in the shell passed." not in run.stdout:
        sys.exit("The trial of keys that are held in the shell did not finish.")
