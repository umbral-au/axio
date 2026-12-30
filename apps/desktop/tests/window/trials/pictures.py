import json
import sys
from voice_trials import app, run_trial, verify

ORDER = 13


# Made-up pictures go with a question that changes nothing.
def run(ctx):
    gallery, state = ctx.root / "gallery", ctx.root / "gallery-data"
    for folder in [gallery, state]:
        folder.mkdir(mode=0o700)
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies":[[{"text":"A bay."}]]}))
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", gallery, "--test-pictures"], cwd=ctx.root,
                    env=dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                             AXIO_DEV_SCRIPT=str(turn)),
                    timeout=90)
    verify(run)
    if b"Pictures passed." not in run.stdout or len(list((state / "blobs").iterdir())) != 2:
        sys.exit("The pictures trial did not finish or kept something else.")
