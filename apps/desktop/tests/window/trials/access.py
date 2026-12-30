import json
import os
import subprocess
import sys
from voice_trials import app, verify

ORDER = 5


def run(ctx):
    # Its own data folder keeps the saved chats of the history trial unchanged.
    work = ctx.root / "work"
    state = ctx.root / "work-data"
    for folder in [work, state]:
        folder.mkdir(mode=0o700)
    # The app starts with only the system folders, as from Finder. The command
    # needs a tool that only this user's startup files can find.
    found = dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state))
    copy = "type"
    if os.name == "posix":
        copy = "tide-copy"
        found["PATH"] = "/usr/bin:/bin:/usr/sbin:/sbin"
        (state / "tools").mkdir()
        (state / "tools/tide-copy").write_text('#!/bin/sh\n[ -z "$TIDE_SECRET" ] && exec cat "$@"\n')
        (state / "tools/tide-copy").chmod(0o755)
        for name in [".zshrc", ".bash_profile"]:
            (state / name).write_text("[ -t 0 ] || sleep 2\nexport TIDE_SECRET=1\n"
                                      "export PATH=~/tools:$PATH\nPS1='reef> '\n")
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies":[
        [{"tool_call":{"id":"w","name":"write_file","arguments":{"path":"made.txt","content":"tide\n"}}},
         {"tool_call":{"id":"s","name":"shell","arguments":{"command":copy + " made.txt > seen.txt"}}}],
        [{"text":"Finished."}]]}))
    run = subprocess.run([ctx.bin_dir / app.name, "--window-trial", work, "--test-access"], cwd=ctx.root,
                         env=dict(found, AXIO_DEV_SCRIPT=str(turn)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Access passed." not in run.stdout:
        sys.exit("The access trial did not finish.")
    if b"Queued sends passed." not in run.stdout:
        sys.exit("The queued sends trial did not finish.")
    if os.name == "posix" and b"Startup files passed." not in run.stdout:
        sys.exit("The terminal startup trial did not finish.")
