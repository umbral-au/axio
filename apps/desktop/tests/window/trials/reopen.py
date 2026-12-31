import json
import os
import subprocess
import sys
from trials import original
from voice_trials import app, run_trial, verify

ORDER = 4


# Edit and send, start again from the recent projects and open what was left.
def run(ctx):
    state = ctx.root / "state"
    state.mkdir(mode=0o700)
    calls = [
        {"tool_call": {"id": "read", "name": "read_file", "arguments": {"path": "wave.txt"}}},
        {"tool_call": {"id": "edit", "name": "edit_file",
                       "arguments": {"path": "wave.txt", "old_text": "x", "new_text": "island"}}},
    ]
    (state / "review.json").write_text(json.dumps({"replies": [calls, [{"text": "Finished."}]]}))
    for option, marker in [("--test-save", b"Window trial passed."),
                           ("--test-reopen", b"Reopen trial passed.")]:
        if option == "--test-reopen":
            (ctx.project / "docs").mkdir()
            (ctx.project / "docs" / "tide.md").write_bytes(b"low tide")
            subprocess.run(["git", "add", "--", "docs/tide.md"], cwd=ctx.project,
                           env={**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
                                "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull},
                           check=True, timeout=10)
            for n in range(100):
                (ctx.project / f"note-{n}.txt").touch()
        run = run_trial([app.resolve(), "--window-trial", ctx.project, option], cwd=ctx.root,
                        env=dict(os.environ, AXIO_DIR=str(state), AXIO_TEST_ENGINE=str(ctx.engine.resolve())),
                        timeout=90)
        verify(run)
        if option == "--test-save":
            # Sizes come back with the project only for somebody who never chose any.
            (state / "desktop/preferences/local/settings.json").unlink()
            resume = run_trial([app.resolve(), "--window-trial", "-", "--test-resume"], cwd=ctx.root,
                               env=dict(os.environ, AXIO_DIR=str(state), AXIO_TEST_ENGINE=str(ctx.engine.resolve())),
                               timeout=45)
            verify(resume)
            if b"Recent project passed." not in resume.stdout:
                sys.exit("Missing recent workspace recovery.")
        if option == "--test-reopen" and b"Files refresh passed." not in run.stdout:
            sys.exit("The file tree refresh trial did not finish.")
        if option == "--test-reopen" and b"Project results passed." not in run.stdout:
            sys.exit("The project results trial did not finish.")
        if option == "--test-reopen" and b"Quick switch passed." not in run.stdout:
            sys.exit("The Quick Open trial did not finish.")
        if option == "--test-reopen" and b"Editor locations passed." not in run.stdout:
            sys.exit("The editor navigation trial did not finish.")
        if option == "--test-reopen" and b"Go to line passed." not in run.stdout:
            sys.exit("The go to line trial did not finish.")
        if option == "--test-reopen" and b"Location button passed." not in run.stdout:
            sys.exit("The location button trial did not finish.")
        if option == "--test-reopen" and b"Editor refresh passed." not in run.stdout:
            sys.exit("The external editor change trial did not finish.")
        if option == "--test-reopen" and os.name == "posix" and b"Terminal refresh passed." not in run.stdout:
            sys.exit("The shell write trial did not finish.")
        if option == "--test-reopen" and b"Selection Find passed." not in run.stdout:
            sys.exit("The selected text search trial did not finish.")
        if option == "--test-reopen" and b"Turn file restore passed." not in run.stdout:
            sys.exit("The reviewed file restore trial did not finish.")
        if option == "--test-reopen" and b"Turn review passed." not in run.stdout:
            sys.exit("The changes shortcut trial did not finish.")
        if option == "--test-reopen" and b"Bulk edit passed." not in run.stdout:
            sys.exit("Bulk editing and conflict resolution did not finish.")
        if option == "--test-reopen" and b"Replace and close passed." not in run.stdout:
            sys.exit("Replace, undo and closing edited files did not finish.")
        if option == "--test-save" and b"Line feedback passed." not in run.stdout:
            sys.exit("Line feedback trial did not finish.")
        if option == "--test-save" and b"Shortcuts passed." not in run.stdout:
            sys.exit("The keyboard shortcut trial did not finish.")
        if option == "--test-save" and b"Activity page passed." not in run.stdout:
            sys.exit("The Activity page trial did not finish.")
        if option == "--test-save" and b"Queue selection passed." not in run.stdout:
            sys.exit("The follow-up selection trial did not finish.")
        if option == "--test-save" and b"Queue passed." not in run.stdout:
            sys.exit("The follow-up queue trial did not finish.")
        if (marker not in run.stdout or ctx.source.read_bytes() != original
                or (ctx.other / "wave.txt").read_bytes() != original
                or (ctx.project / "New Notes.md").read_bytes() != b""):
            sys.exit("The window trial did not finish or wrote a draft to disk.")
