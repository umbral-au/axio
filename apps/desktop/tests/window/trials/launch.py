import json
import os
import subprocess
import sys
from trials import original
from voice_trials import app, verify

ORDER = 9


# New worktrees go beside the project, so it gets a folder of its own.
def run(ctx):
    shore = ctx.root / "shore"
    launch = shore / "main"
    state = ctx.root / "launch-data"
    for folder in [shore, launch, state]:
        folder.mkdir(mode=0o700)
    (launch / "wave.txt").write_bytes(original)
    for args in [["init", "-q", "--template=", "-b", "shore-main"], ["add", "."],
                 ["commit", "-qm", "record coast"]]:
        subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", *args],
                       cwd=launch, env={**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
                                        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull},
                       check=True, timeout=15)
    (launch / "wave.txt").write_bytes(b"uncommitted\n")
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies":[
        [{"tool_call":{"id":"w","name":"write_file","arguments":{"path":"made.txt","content":"tide\n"}}}],
        [{"text":"Finished."}]]}))
    run = subprocess.run([ctx.bin_dir / app.name, "--window-trial", launch, "--test-launch"], cwd=ctx.root,
                         env=dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                                  AXIO_DEV_SCRIPT=str(turn)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Worktree send passed." not in run.stdout or b"Worktree send kept every prompt." not in run.stdout:
        sys.exit("The worktree send trial did not finish.")
