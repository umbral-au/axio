import json
import os
import subprocess
import sys
from trials import original
from voice_trials import app, run_trial, verify

ORDER = 12
UNIX_ONLY = True


# New worktrees get a file that Git ignores and run a command. One of them
# goes again after a cancel, so it leaves a branch without a folder.
def run(ctx):
    cove = ctx.root / "cove"
    harbour, state, trash = cove / "main", ctx.root / "cove-data", ctx.root / "cove-trash"
    for folder in [cove, harbour, state, trash]:
        folder.mkdir(mode=0o700)
    (harbour / "wave.txt").write_bytes(original)
    (harbour / ".gitignore").write_text("*.local\nseen.txt\n")
    clean = {**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
             "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull}
    for args in [["init", "-q", "--template=", "-b", "shore-main"], ["add", "."],
                 ["commit", "-qm", "record coast"]]:
        subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", *args],
                       cwd=harbour, env=clean, check=True, timeout=15)
    (harbour / ".env.local").write_text("TIDE=low\n")
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies":[
        [{"tool_call":{"id":"w","name":"write_file","arguments":{"path":"made.txt","content":"tide\n"}}}],
        [{"text":"Finished."}]]}))
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", harbour, "--test-worktree-setup"], cwd=ctx.root,
                    env=dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                             AXIO_DEV_SCRIPT=str(turn), AXIO_TRIAL_TRASH=str(trash)),
                    timeout=90)
    verify(run)
    # These two only come if copying a file was too fast for the trial.
    again = {"coil-the-ropes", "swab-the-deck"}
    left = sorted(p.name for p in cove.iterdir() if p.name not in again)
    if b"Worktree set-up passed." not in run.stdout or left != [
            "bail-the-skiff", "chart-the-cove", "count-the-gulls", "follow-the-pilot", "furl-the-sails",
            "grease-the-winch", "main", "mend-the-nets", "sound-the-horn", "watch-the-seals"]:
        sys.exit("The worktree set-up trial did not finish or left the wrong folders.")
