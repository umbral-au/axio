import json
import os
import sys
from voice_trials import app, run_trial, verify

ORDER = 7


# Each launch is a new process. The projects keep copies with sizes of their own.
def run(ctx):
    projects, state = ctx.root / "projects", ctx.root / "choices-data"
    failed = ctx.root / "failed-data"
    for folder in [projects, state, failed, *(projects / name for name in ["cove", "shore", "reef"])]:
        folder.mkdir(mode=0o700)

    def start(option, folder="-", state=state):
        env = dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state))
        run = run_trial([ctx.bin_dir / app.name, "--window-trial", folder, "--test-choices", option],
                        cwd=ctx.root, env=env, timeout=45)
        verify(run)
        if b"Choices passed." not in run.stdout:
            sys.exit(f"Keeping choices did not finish: {option}")
    start("--copies")
    start("--left")
    start("--first", projects / "reef")
    start("--again", projects / "cove")
    start("--reset", projects / "reef")
    if os.name != "posix":  # Windows encrypts the file.
        return
    start("--failed", projects / "cove", failed)
    file = state / "desktop/preferences/local/settings.json"
    kept = json.loads(file.read_text())
    del kept["sizes_kept"]
    kept.update(visible=False, text_percent=125, return_new_line="often", theme={"name": "Reef"})
    file.write_text(json.dumps(kept))
    start("--unknown")
    # The project showed the sidebar, which nobody chose.
    kept.update(quiet=not kept["quiet"], sizes_kept=True)
    if json.loads(file.read_text()) != kept:
        sys.exit("A choice changed more than its own setting.")
