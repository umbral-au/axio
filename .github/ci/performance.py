"""Run commands and check out revisions for the size and allocation reports."""

import os
import re
import subprocess
import sys
from contextlib import contextmanager
from pathlib import Path


def command(*args, cwd=None, **env):
    child_env = os.environ.copy()
    child_env.update({key: str(value) for key, value in env.items()})
    result = subprocess.run(
        args, cwd=cwd, env=child_env, capture_output=True,
        encoding="utf-8", errors="replace",
    )
    if result.returncode:
        for line in (result.stdout + "\n" + result.stderr).splitlines():
            if re.match(r"^(error\b|fatal:|thread .* panicked|assertion |\s*(left|right):)", line):
                for path in (os.environ["RUNNER_TEMP"], str(Path.cwd()), str(Path.home())):
                    line = line.replace(path, "<dir>").replace(path.replace("\\", "/"), "<dir>")
                print(line, file=sys.stderr)
        raise RuntimeError(f"{args[0]} {args[1]} failed with status {result.returncode}")
    return result.stdout.strip()


@contextmanager
def checkout(path, sha):
    command("git", "worktree", "add", "--detach", path, sha)
    try:
        if command("git", "rev-parse", "HEAD", cwd=path) != sha:
            raise RuntimeError("Unexpected source revision")
        yield
    finally:
        command("git", "worktree", "remove", "--force", path)
