import subprocess
import sys
import time
from voice_trials import app, verify

ORDER = 15
UNIX_ONLY = True


# Signing in starts from the app. This stands in for the tool that opens the
# browser, and waits as that does until told or until the app lets go.
def run(ctx):
    reef, state, tool = ctx.root / "reef", ctx.root / "reef-data", ctx.root / "sign-in/tool"
    for folder in [reef, state, tool.parent]:
        folder.mkdir(mode=0o700)
    tool.write_text(f"#!{sys.executable}\n" + """
import os, select, sys
from pathlib import Path
here = Path(__file__).parent
assert os.read(0, 5) == b"open\\n"
with open(here / "asked", "a") as log:
    log.write(" ".join(sys.argv[1:]) + "\\n")
while True:
    if select.select([0], [], [], 0.02)[0] and not os.read(0, 64):
        with open(here / "let-go", "a") as log:
            log.write(".")
        sys.exit("Interrupted.")
    for name, said in [("approve", None), ("refuse", "ChatGPT sign-in was declined.")]:
        if (here / name).exists():
            (here / name).unlink()
            sys.exit(said)
""")
    tool.chmod(0o700)
    run = subprocess.run([ctx.bin_dir / app.name, "--window-trial", reef, "--test-sign-in"], cwd=ctx.root,
                         env=dict(ctx.env, HOME=str(state), AXIO_DIR=str(state), AXIO_TRIAL_SIGN_IN=str(tool)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Sign-in passed." not in run.stdout:
        sys.exit("The sign-in trial did not finish.")
    # One was called off, and the last one was still open when the app ended.
    let_go, end = tool.with_name("let-go"), time.monotonic() + 10
    while len(let_go.read_text()) < 2:
        if time.monotonic() > end:
            sys.exit("A sign-in outlived the app.")
        time.sleep(0.05)
