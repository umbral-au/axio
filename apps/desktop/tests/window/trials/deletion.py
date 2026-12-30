import json
import subprocess
import sys
from voice_trials import app, verify

ORDER = 14


# Deleting works on chats of its own, and has to leave nothing of them.
def run(ctx):
    shelf, state = ctx.root / "shelf", ctx.root / "shelf-data"
    for folder in [shelf, state]:
        folder.mkdir(mode=0o700)
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies":[[{"text":"A bay."}]]}))
    own = dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state), AXIO_DEV_SCRIPT=str(turn))
    # One was cut off in another folder before the app starts.
    subprocess.run([ctx.engine.resolve(), "ask", "--new-session", "cut", "Off?"], cwd=state, env=own,
                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, check=True, timeout=15)
    (state / "sessions/cut.jsonl").rename(state / "sessions/cut.deleting")
    run = subprocess.run([ctx.bin_dir / app.name, "--window-trial", shelf, "--test-deletion"], cwd=ctx.root, env=own,
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if (b"Deletion passed." not in run.stdout or list((state / "sessions").glob("[!.]*"))
            or list((state / "blobs").iterdir())):
        sys.exit("The deletion trial did not finish or left something of a chat.")
