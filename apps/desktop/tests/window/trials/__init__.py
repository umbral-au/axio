"""Shared fixtures for the window trials. Listing names creates nothing."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from voice_trials import app, verify

original = b"lagoon\nx\nlagoon\n"


class Scratch:
    def __init__(self, root):
        self.root = root
        self.project = root / "project"
        self.project.mkdir()
        self.source = self.project / "wave.txt"
        self.source.write_bytes(original)
        subprocess.run(["git", "init", "--quiet", "--template=", "."], cwd=self.project,
                       env={**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
                            "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull},
                       check=True, timeout=10)
        self.other = root / "other"
        self.other.mkdir()
        (self.other / "wave.txt").write_bytes(original)
        self.shutdown = root / "shutdown"
        self.shutdown.mkdir(mode=0o700)
        self.engine = Path(os.environ["CARGO_TARGET_DIR"]) / "engine/debug" / ("axio.exe" if os.name == "nt" else "axio")
        # Use the normal helper lookup and give it only synthetic local state.
        bundle = root / "history"
        self.bin_dir = bundle / "MacOS" if sys.platform == "darwin" else bundle
        self.helpers = bundle / "Helpers" if sys.platform == "darwin" else bundle
        self.history = root / "history-project"
        self.data = root / "history-data"
        for folder in [self.bin_dir, self.helpers, self.history, self.data]:
            folder.mkdir(parents=True, mode=0o700, exist_ok=True)
        shutil.copy2(app, self.bin_dir / app.name)
        shutil.copy2(self.engine, self.helpers / self.engine.name)
        self.script = self.data / "answer.json"
        self.script.write_text(json.dumps({"replies":[[{"text":"Synthetic reply"}]]}))
        self.env = {k:v for k,v in os.environ.items() if k in (
            "PATH","TMPDIR","SYSTEMROOT","WINDIR","TEMP","TMP","DISPLAY","WAYLAND_DISPLAY",
            "XDG_RUNTIME_DIR","XAUTHORITY","XDG_SESSION_TYPE","VK_ICD_FILENAMES","VK_DRIVER_FILES",
            "LIBGL_ALWAYS_SOFTWARE","LANG","LC_ALL")}
        self.env.update(HOME=str(self.data), USERPROFILE=str(self.data), AXIO_DIR=str(self.data))

    # A repository has two worktrees, and one of them holds a file that is nowhere
    # else. Either both lost their folders, or both are there.
    def remove_worktrees(self, kind, done):
        # The trial looks for "work" in the paths, so only one may have it.
        home = self.root / f"lagoon-{kind}"
        lagoon, state, trash = home / "lagoon", home / "data", home / "trash"
        for folder in [home, lagoon, state, trash]:
            folder.mkdir(mode=0o700)
        (lagoon / "wave.txt").write_bytes(original)
        clean = {**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
                 "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull}
        git = ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid"]
        for args in [["init", "-q", "--template=", "-b", "shore-main"], ["add", "."],
                     ["commit", "-qm", "record coast"],
                     ["worktree", "add", "-q", "-b", "saved", "../lagoon-saved"],
                     ["worktree", "add", "-q", "-b", "work", "../lagoon-work"]]:
            subprocess.run([*git, *args], cwd=lagoon, env=clean, check=True, timeout=15)
        (home / "lagoon-work/new.txt").write_text("tide")
        if kind == "removal":
            subprocess.run([*git, "add", "."], cwd=home / "lagoon-work", env=clean, check=True, timeout=15)
            for name in ["lagoon-saved", "lagoon-work"]:
                (home / name).rename(home / f"{name}-away")
        run = subprocess.run([self.bin_dir / app.name, "--window-trial", lagoon, f"--test-worktree-{kind}"], cwd=self.root,
                             env=dict(self.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                                      AXIO_TRIAL_TRASH=str(trash)),
                             timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        verify(run)
        branches = subprocess.run([*git, "branch", "--format=%(refname:short)"], cwd=lagoon, env=clean,
                                  check=True, timeout=15, stdout=subprocess.PIPE).stdout.split()
        if done not in run.stdout or branches != [b"saved", b"shore-main", b"work"]:
            sys.exit(f"The worktree {kind} trial did not finish or lost a branch.")
