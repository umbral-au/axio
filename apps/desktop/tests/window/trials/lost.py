import os
import subprocess
import sys
from voice_trials import app, run_trial, verify

ORDER = 22


# The keyboard goes neither into a shell nor into a file by itself.
def run(ctx):
    shore, state = ctx.root / "lost", ctx.root / "lost-data"
    for folder in [shore, state]:
        folder.mkdir(mode=0o700)
    (shore / "tide.txt").write_bytes(b"Low tide\n")
    (shore / "notes.txt").write_bytes(b"reef\n")
    for args in [["init", "-q", "--template=", "-b", "shore-main"], ["config", "user.name", "Test"],
                 ["config", "user.email", "test@example.invalid"], ["config", "core.autocrlf", "false"],
                 ["add", "."], ["commit", "-qm", "start"]]:
        subprocess.run(["git", *args],
            cwd=shore, env={**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
                            "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull},
            check=True, timeout=10)
    run = run_trial([ctx.bin_dir / app.name, "--window-trial", shore, "--test-lost"], cwd=ctx.root,
                    # The terminal needs the shell of whoever runs this.
                    env=dict(os.environ, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state)),
                    timeout=150)
    verify(run)
    if b"Lost keyboard passed." not in run.stdout:
        sys.exit("The trial of a lost keyboard did not finish.")
    # Only "Save all" wrote something, which was one letter.
    if (shore / "tide.txt").read_bytes() != b"Low tide\n" or len((shore / "notes.txt").read_bytes()) != 6:
        sys.exit("A key that was meant for something else changed a file.")
