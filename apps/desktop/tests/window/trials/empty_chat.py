import sys
from voice_trials import app, run_trial, verify

ORDER = 20


# The greeting of an empty chat beside messages, in small windows and large text.
def run(ctx):
    shoal, state = ctx.root / "empty-chat", ctx.root / "empty-chat-data"
    for folder in [shoal, state]:
        folder.mkdir(mode=0o700)
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", shoal, "--test-empty-chat"], cwd=ctx.root,
                    env=dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state)),
                    timeout=60)
    verify(run)
    if b"The empty chat passed." not in run.stdout:
        sys.exit("The trial of an empty chat did not finish.")
