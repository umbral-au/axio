import sys
from voice_trials import app, run_trial, verify

ORDER = 20


# A name that cannot be used, and what is said about it.
def run(ctx):
    shoal, state = ctx.root / "chat-names", ctx.root / "chat-names-data"
    for folder in [shoal, state]:
        folder.mkdir(mode=0o700)
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", shoal, "--test-chat-names"], cwd=ctx.root,
                    env=dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state)),
                    timeout=60)
    verify(run)
    if b"Chat names passed." not in run.stdout:
        sys.exit("The trial of the name of a chat did not finish.")
