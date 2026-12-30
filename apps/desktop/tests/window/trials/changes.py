import os
import subprocess
import sys
from trials import original
from voice_trials import app, verify

ORDER = 6


# An agent changes files while Changes is open.
def run(ctx):
    view, state = ctx.root / "view", ctx.root / "view-data"
    for folder in [view, state]:
        folder.mkdir(mode=0o700)
    (view / "wave.txt").write_bytes(original)
    (view / "chart.txt").write_bytes(b"".join(b"mark %d\n" % n for n in range(1, 3001)))
    for args in [["init", "-q", "--template=", "-b", "shore-main"], ["config", "user.name", "Test"],
                 ["config", "user.email", "test@example.invalid"], ["add", "."], ["commit", "-qm", "start"]]:
        subprocess.run(["git", *args],
            cwd=view, env={**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
                           "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull},
            check=True, timeout=10)
    run = subprocess.run([ctx.bin_dir / app.name, "--window-trial", view, "--test-changes"], cwd=ctx.root,
        env=dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                 AXIO_DEV_SCRIPT=str(state / "turn.json")),
        timeout=60, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Live changes passed." not in run.stdout:
        sys.exit("The live changes trial did not finish.")
