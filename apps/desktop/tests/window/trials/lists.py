import sys
from voice_trials import app, run_trial, verify

ORDER = 21


# A second Return right after a list opened must not choose what nobody has read.
def run(ctx):
    shore, state = ctx.root / "lists", ctx.root / "lists-data"
    for folder in [shore, state]:
        folder.mkdir(mode=0o700)
    files = {"main.rs": b"// reef\n", "one.txt": b"reef one\n", "two.txt": b"reef two\n"}
    for name, text in files.items():
        (shore / name).write_bytes(text)
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", shore, "--test-lists"], cwd=ctx.root,
                    env=dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state)),
                    timeout=90)
    verify(run)
    if b"Early keys in lists passed." not in run.stdout:
        sys.exit("The trial of keys that come right after a list opened did not finish.")
    if {path.name: path.read_bytes() for path in shore.iterdir()} != files:
        sys.exit("A key that came too early changed a file on disk.")
