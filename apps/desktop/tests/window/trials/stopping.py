import json
import os
import sys
from voice_trials import app, run_trial, verify

ORDER = 21


# Clicks on Stop and presses keys after its shortcut.
def run(ctx):
    shore, state = ctx.root / "stopping", ctx.root / "stopping-data"
    for folder in [shore, state]:
        folder.mkdir(mode=0o700)
    (shore / "tide.txt").write_text("Not a chat")
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies":[[{"text":"A bay."}]]}))
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", shore, "--test-stopping"], cwd=ctx.root,
                    # The terminal needs the shell of whoever runs this.
                    env=dict(os.environ, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                             AXIO_DEV_SCRIPT=str(turn)),
                    timeout=150)
    verify(run)
    if b"Stopping passed." not in run.stdout:
        sys.exit("The trial of Stop and its shortcut did not finish.")
    if (shore / "tide.txt").read_text() != "Not a chat" or (shore / "new.txt").exists():
        sys.exit("A key or a click that was meant for Stop changed a file.")
