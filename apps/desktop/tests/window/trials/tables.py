"""The made-up project whose window `tables.rs` writes down."""
import json
import os
import subprocess
import sys

from voice_trials import app

ORDER = 18
FILES = {"chart.txt": b"shoal\nreef\nharbour\n", "tide.rs": b"fn high() {}\nfn low() {}\n",
         "docs/notes.txt": b"gulls\n"}


def run(ctx):
    root, program, env = ctx.root, ctx.bin_dir / app.name, ctx.env
    lagoon, state = root / "lagoon-tables", root / "tables-data"
    for folder in [lagoon, state, lagoon / "docs"]:
        folder.mkdir(mode=0o700)
    for name, text in FILES.items():
        (lagoon / name).write_bytes(text)
    alone = {**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
             "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull}
    for args in [["init", "-q", "--template=", "-b", "shore-main"], ["config", "user.name", "Test"],
                 ["config", "user.email", "test@example.invalid"], ["add", "."], ["commit", "-qm", "start"]]:
        subprocess.run(["git", *args], cwd=lagoon, env=alone, check=True, timeout=15)
    # One staged change, to commit and to read line by line.
    FILES["docs/notes.txt"] += b"terns\n"
    (lagoon / "docs/notes.txt").write_bytes(FILES["docs/notes.txt"])
    subprocess.run(["git", "add", "."], cwd=lagoon, env=alone, check=True, timeout=15)
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies": [[{"text": "Never asked for."}]]}))
    own = dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state))
    if folder := os.environ.get("AXIO_TABLES_OUT"):
        own["AXIO_TABLES_OUT"] = folder
    modes = [("--rows", {}), ("--lists", {})]
    # Every system runs the same code after a key, but the keys themselves and
    # what they are for in the prompt differ.
    if sys.platform == "linux":
        modes.append(("--act", {"AXIO_DEV_SCRIPT": str(turn)}))
    # With a script there is no choice of a model, so the others go without. All
    # run even if the first finds a difference, so that one run shows them all.
    trials = [subprocess.run([program, "--window-trial", lagoon, "--test-tables", mode], cwd=root,
                             env=dict(own, **more), timeout=300,
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
              for mode, more in modes]
    for trial in trials:
        sys.stdout.buffer.write(trial.stdout)
    sys.stdout.flush()
    for trial in trials:
        lines = trial.stdout.splitlines()
        if trial.returncode or b"Tables passed." not in lines or b"Window script completed." not in lines:
            sys.exit("The tables trial did not finish, or a table differs.")
    if any((lagoon / name).read_bytes() != text for name, text in FILES.items()):
        sys.exit("The tables trial changed a file.")
