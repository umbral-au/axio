import os
import subprocess
import sys
from trials import original
from voice_trials import app, run_trial, verify

ORDER = 2


def run(ctx):
    for backend, binary in [("portable", app), ("appkit", ctx.root / "appkit-trial")]:
        if backend == "appkit" and sys.platform != "darwin":
            continue
        folder = ctx.root / backend
        folder.mkdir()
        # The next start must not begin with what this one chose.
        state = ctx.root / f"{backend}-data"
        state.mkdir(mode=0o700)
        def local_git(*args):
            env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
            env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
            subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                            *args], cwd=folder, env=env, check=True, timeout=15)

        local_git("init", "-q", "--template=", "-b", "shore-main")
        local_git("config", "user.name", "Test")
        local_git("config", "user.email", "test@example.invalid")
        local_git("commit", "--allow-empty", "-qm", "start")
        local_git("worktree", "add", "-q", "-b", "reef-branch", str(ctx.root / (backend + "-linked")))
        (folder / "wave.txt").write_bytes(original)
        local_git("add", "wave.txt")
        local_git("commit", "-qm", "record coast")
        (folder / "domain.rs").write_bytes(b"ocean")
        (folder / "main.rs").write_bytes(b"one\nfind me\nthree")
        (folder / "island").mkdir()
        (folder / "island/other.txt").write_bytes(b"three")
        run = run_trial([binary.resolve(), "--window-trial", folder, "--test-navigation"], cwd=ctx.root,
                        env=dict(os.environ, AXIO_DIR=str(state)), timeout=120)
        verify(run)
        if (b"Picker pages passed." not in run.stdout or b"Conversation reading passed." not in run.stdout
                or b"Confirmations passed." not in run.stdout
                or b"Insert path passed." not in run.stdout
                or b"File drop passed." not in run.stdout
                or b"Move draft passed." not in run.stdout
                or b"Precise Find passed." not in run.stdout
                or b"Line commands passed." not in run.stdout
                or b"Project replacement passed." not in run.stdout
                or b"Keys after clicks passed." not in run.stdout
                or b"Worktree switching passed." not in run.stdout
                or b"Worktree chats passed." not in run.stdout
                or (backend == "portable"
                    and b"Closing a project with its worktrees passed." not in run.stdout)
                or b"Branch review passed." not in run.stdout
                or b"Rights passed." not in run.stdout
                or b"Commit history passed." not in run.stdout
                or b"Long patch review passed." not in run.stdout
                or (backend == "portable" and b"New task worktree passed." not in run.stdout)
                or (backend == "portable" and b"Local Git review passed." not in run.stdout)
                or b"Symbol navigation passed." not in run.stdout
                or b"Filtered project search passed." not in run.stdout
                or b"Separate edits passed." not in run.stdout
                or b"Terminal tabs passed." not in run.stdout
                or b"Terminal panes passed." not in run.stdout
                or b"Terminal excerpt passed." not in run.stdout
                or b"Terminal location passed." not in run.stdout
                or b"Diagnostic clicks passed." not in run.stdout
                or (folder / "wave.txt").read_bytes() != original):
            sys.exit(f"The {backend} navigation trial did not finish or saved an edit.")
        if backend == "portable":
            folder = ctx.root / "new-tide"
            local_git("diff", "--quiet", "--cached")
            local_git("diff", "--quiet", "HEAD", "--", "entry.txt")
            local_git("rev-parse", "--verify", "HEAD:entry.txt")
            assert (folder / "entry.txt").read_bytes() == b"reviewed\n"
