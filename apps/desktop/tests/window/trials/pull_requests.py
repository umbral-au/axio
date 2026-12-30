import json
import os
import subprocess
import sys
from trials import original
from voice_trials import app, verify

ORDER = 16
UNIX_ONLY = True


# A made-up gh answers for GitHub. A made-up ssh leads to a bare repository
# beside the project, so that a push reaches nothing else.
def run(ctx):
    bay, state, github = ctx.root / "bay", ctx.root / "bay-data", ctx.root / "github"
    for folder in [bay, state, github, github / "bin"]:
        folder.mkdir(mode=0o700)
    programs = github / "bin"
    page = "https://github.example/example/project"
    (programs / "view.json").write_text(json.dumps({
        "number": 12, "title": "feat: follow the tide", "state": "OPEN", "isDraft": True,
        "url": page + "/pull/12", "mergeable": "MERGEABLE", "reviewDecision": "",
        "baseRefName": "main", "headRefOid": "a" * 40, "statusCheckRollup": [
            {"name": "check", "workflowName": "ci", "status": "COMPLETED", "conclusion": "SUCCESS",
             "startedAt": "2026-12-30T01:00:00Z", "detailsUrl": page + "/runs/1"}]}))
    (programs / "home.json").write_text(json.dumps({
        "full_name": "example/project", "default_branch": "main", "private": False, "fork": False}))
    row = {"number": 12, "title": "feat: follow the tide", "state": "open", "draft": True,
           "html_url": page + "/pull/12", "base": {"ref": "main"},
           "head": {"ref": "tide-fix", "sha": "a" * 40, "user": {"login": "example"}}}
    (programs / "row.json").write_text(json.dumps(row))
    (programs / "list.json").write_text(json.dumps([row]))
    (programs / "gh").write_text("""#!/bin/sh
here="${0%/*}"
printf '%s\\n' "$*" >> "$here/asked"
# Outlasts Axio's own limit for gh, so only Axio can end it.
if [ -e "$here/slow" ]; then echo $$ > "$here/waits"; exec sleep 60; fi
case "$*" in
  --version) echo 'gh version 2.63.2 (2024-12-05)' ;;
  "auth status"*) [ -e "$here/signed-out" ] && exit 1; echo '  - Logged in to github.example account tide-keeper (keyring)' ;;
  *"--method GET"*) if [ -e "$here/sent" ]; then cat "$here/list.json"; else echo '[]'; fi ;;
  *"--method POST"*) if [ -e "$here/refuse" ]; then cat > /dev/null; echo 'gh: refused' >&2; exit 1; fi
    cat > "$here/sent"; cat "$here/row.json" ;;
  api*) cat "$here/home.json" ;;
  "pr view"*) cat "$here/view.json" ;;
  *) exit 9 ;;
esac
""")
    (programs / "ssh").write_text("""#!/bin/sh
here="${0%/*}"
for last; do :; done
case "$last" in
  *receive-pack*) git receive-pack "$here/../remote.git" ;;
  *upload-pack*) git upload-pack "$here/../remote.git" ;;
esac
""")
    for name in ["gh", "ssh"]:
        (programs / name).chmod(0o700)
    bare = github / "remote.git"
    (bay / "wave.txt").write_bytes(original)
    alone = {**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
             "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull}
    for args in [["init", "-q", "--bare", "--template=", "-b", "main", bare],
                 ["init", "-q", "--template=", "-b", "main"], ["config", "user.name", "Test"],
                 ["config", "user.email", "test@example.invalid"], ["add", "."], ["commit", "-qm", "start"],
                 ["push", "-q", bare, "main"], ["update-ref", "refs/remotes/origin/main", "main"],
                 ["remote", "add", "origin", "git@github.example:example/project.git"],
                 ["checkout", "-qb", "tide-fix"],
                 ["commit", "-q", "--allow-empty", "-m", "feat: follow the tide"]]:
        subprocess.run(["git", *args], cwd=bay, env=alone, check=True, timeout=10)
    run = subprocess.run([ctx.bin_dir / app.name, "--window-trial", bay, "--test-pull-requests"], cwd=ctx.root,
                         env=dict(ctx.env, HOME=str(state), AXIO_DIR=str(state), AXIO_TRIAL_GH=str(programs),
                                  AXIO_TRIAL_PROGRAMS=os.pathsep.join([str(programs), "/usr/bin", "/bin"])),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Pull requests passed." not in run.stdout:
        sys.exit("The pull request trial did not finish.")
