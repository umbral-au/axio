import sys
from voice_trials import app, run_trial, verify

ORDER = 20


# The tips of controls and the movement of the sidebar.
def run(ctx):
    harbour, state = ctx.root / "names", ctx.root / "names-data"
    for folder in [harbour, state]:
        folder.mkdir(mode=0o700)
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", harbour, "--test-names"], cwd=ctx.root,
                    env=dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state)),
                    timeout=90)
    verify(run)
    if b"Names passed." not in run.stdout:
        sys.exit("The trial of tips and movement did not finish.")
