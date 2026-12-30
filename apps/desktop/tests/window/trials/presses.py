import sys
from voice_trials import app, run_trial, verify

ORDER = 17


# Each press that counts starts a send, which the trial takes back at once.
def run(ctx):
    shore, state = ctx.root / "presses", ctx.root / "presses-data"
    for folder in [shore, state]:
        folder.mkdir(mode=0o700)
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", shore, "--test-presses"], cwd=ctx.root,
                    env=dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state)),
                    timeout=90)
    verify(run)
    if b"Presses passed." not in run.stdout:
        sys.exit("The trial of presses that were meant for something else did not finish.")
    if list((state / "sessions").glob("*.jsonl")):
        sys.exit("The trial of presses sent a message.")
