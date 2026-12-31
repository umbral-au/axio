import sys
from voice_trials import app, run_trial, verify

ORDER = 22


# Letters meant for the chat must not reach the file beside it when the window
# gets too narrow for both.
def run(ctx):
    shore, state = ctx.root / "typing", ctx.root / "typing-data"
    for folder in [shore, state, shore / "bay"]:
        folder.mkdir(mode=0o700)
    files = {"main.rs": b"// reef\n", "one.txt": b"reef one\n", "two.txt": b"reef two\n",
             "bay/sand.txt": b"sand\n"}
    for name, text in files.items():
        (shore / name).write_bytes(text)
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", shore, "--test-typing"], cwd=ctx.root,
                    env=dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state)),
                    timeout=90)
    verify(run)
    if b"Typing beside a file passed." not in run.stdout:
        sys.exit("The trial of typing beside a file did not finish.")
    found = {path.relative_to(shore).as_posix(): path.read_bytes()
             for path in shore.rglob("*") if path.is_file()}
    if found != files:
        sys.exit("Letters meant for the chat changed a file on disk.")
