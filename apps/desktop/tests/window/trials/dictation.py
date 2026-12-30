import os
import subprocess
import sys
from voice_trials import app, verify

ORDER = 1


# Take the offer of a speech model, then dictate. Sound, words and model are
# made up, and nothing opens a microphone or a connection.
def run(ctx):
    speech = ctx.root / "speech"
    speech.mkdir(mode=0o700)
    run = subprocess.run([app.resolve(), "--window-trial", "-", "--test-dictation"], cwd=ctx.root,
                         env=dict({k: v for k, v in os.environ.items() if not k.startswith("AXIO_")},
                                  AXIO_DIR=str(speech)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Dictation key passed." not in run.stdout:
        sys.exit("The dictation trial did not finish.")
