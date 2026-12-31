import os
import sys
from voice_trials import app, run_trial, verify

ORDER = 22


# A click that was aimed at what a button has just replaced must do nothing.
def run(ctx):
    shore, state = ctx.root / "aim", ctx.root / "aim-data"
    for folder in [shore, state]:
        folder.mkdir(mode=0o700)
    for name in ["one", "two"]:
        (shore / f"{name}.txt").write_bytes(f"reef {name}\n".encode())
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", shore, "--test-aim"], cwd=ctx.root,
                    # The terminal needs the shell of whoever runs this.
                    env=dict(os.environ, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state)),
                    timeout=90)
    verify(run)
    if b"Aim passed." not in run.stdout:
        sys.exit("The trial of clicks that were aimed at something else did not finish.")
    if (shore / "one.txt").read_bytes() != b"reef one\n":
        sys.exit("A click on Save that came too early changed a file.")
