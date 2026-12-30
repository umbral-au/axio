"""Drive the app and its engine in a real window, for `check.sh --window`.

A new trial is a function with a name. It says "... passed." when it is done,
and this script asks for that line. All of them run in the order below, or only
the ones named after the scratch folder. `--list` says which there are.
"""
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import threading
import time

import tables
from voice_trials import app, verify

original = b"lagoon\nx\nlagoon\n"
TRIALS = {}


def trial(name, unix=False):
    """Add a trial. One for Unix needs a shell script to stand in for a program."""
    def add(run):
        if os.name == "posix" or not unix:
            TRIALS[name] = run
        return run
    return add


def chosen(names):
    """The trials with these names, or all of them, in the order of a full run."""
    for name in names:
        if name not in TRIALS:
            sys.exit(f"There is no trial `{name}` on this system. Choose from: {', '.join(TRIALS)}.")
    return [name for name in TRIALS if not names or name in names]


# Take the offer of a speech model, then dictate. Sound, words and model are
# made up, and nothing opens a microphone or a connection.
@trial("dictation")
def dictation():
    speech = root / "speech"
    speech.mkdir(mode=0o700)
    run = subprocess.run([app.resolve(), "--window-trial", "-", "--test-dictation"], cwd=root,
                         env=dict({k: v for k, v in os.environ.items() if not k.startswith("AXIO_")},
                                  AXIO_DIR=str(speech)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Dictation key passed." not in run.stdout:
        sys.exit("The dictation trial did not finish.")


@trial("navigation")
def navigation():
    for backend, binary in [("portable", app), ("appkit", root / "appkit-trial")]:
        if backend == "appkit" and sys.platform != "darwin":
            continue
        folder = root / backend
        folder.mkdir()
        def local_git(*args):
            env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
            env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
            subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                            *args], cwd=folder, env=env, check=True, timeout=15)

        local_git("init", "-q", "--template=", "-b", "shore-main")
        local_git("config", "user.name", "Test")
        local_git("config", "user.email", "test@example.invalid")
        local_git("commit", "--allow-empty", "-qm", "start")
        local_git("worktree", "add", "-q", "-b", "reef-branch", str(root / (backend + "-linked")))
        (folder / "wave.txt").write_bytes(original)
        local_git("add", "wave.txt")
        local_git("commit", "-qm", "record coast")
        (folder / "domain.rs").write_bytes(b"ocean")
        (folder / "main.rs").write_bytes(b"one\nfind me\nthree")
        (folder / "island").mkdir()
        (folder / "island/other.txt").write_bytes(b"three")
        run = subprocess.run([binary.resolve(), "--window-trial", folder, "--test-navigation"], cwd=root,
            env=dict(os.environ, AXIO_DIR=str(shutdown)), timeout=45,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        verify(run)
        if (b"Picker pages passed." not in run.stdout or b"Conversation reading passed." not in run.stdout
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
            folder = root / "new-tide"
            local_git("diff", "--quiet", "--cached")
            local_git("diff", "--quiet", "HEAD", "--", "entry.txt")
            local_git("rev-parse", "--verify", "HEAD:entry.txt")
            assert (folder / "entry.txt").read_bytes() == b"reviewed\n"


@trial("quit")
def quitting():
    for mode in ["--test-interaction", "--test-quit", "--test-after-quit"]:
        run = subprocess.run([app.resolve(), "--window-trial", other, mode], cwd=root,
            env=dict(os.environ, AXIO_DIR=str(shutdown)), timeout=45,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        verify(run)
        if mode == "--test-interaction" and b"Part of a change passed." not in run.stdout:
            sys.exit("The trial of a change that is too long to show did not finish.")
        if mode == "--test-interaction" and b"Notifications passed." not in run.stdout:
            sys.exit("The trial of notifications did not finish.")
    if (other / "wave.txt").read_bytes() != original:
        sys.exit("An application quit wrote an edit to the project.")


# Edit and send, start again from the recent projects and open what was left.
@trial("reopen")
def reopen():
    state = root / "state"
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
            (project / "docs").mkdir()
            (project / "docs" / "tide.md").write_bytes(b"low tide")
            subprocess.run(["git", "add", "--", "docs/tide.md"], cwd=project,
                           env={**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
                                "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull},
                           check=True, timeout=10)
            for n in range(100):
                (project / f"note-{n}.txt").touch()
        run = subprocess.run([app.resolve(), "--window-trial", project, option], cwd=root,
                             env=dict(os.environ, AXIO_DIR=str(state), AXIO_TEST_ENGINE=str(engine.resolve())),
                             timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        verify(run)
        if option == "--test-save":
            resume = subprocess.run([app.resolve(), "--window-trial", "-", "--test-resume"], cwd=root,
                env=dict(os.environ, AXIO_DIR=str(state), AXIO_TEST_ENGINE=str(engine.resolve())),
                timeout=45, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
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
        if (marker not in run.stdout or source.read_bytes() != original
                or (other / "wave.txt").read_bytes() != original
                or (project / "New Notes.md").read_bytes() != b""):
            sys.exit("The window trial did not finish or wrote a draft to disk.")


@trial("access")
def access():
    # Its own data folder keeps the saved chats of the history trial unchanged.
    work = root / "work"
    state = root / "work-data"
    for folder in [work, state]:
        folder.mkdir(mode=0o700)
    # The app starts with only the system folders, as from Finder. The command
    # needs a tool that only this user's startup files can find.
    found = dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state))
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
    run = subprocess.run([bin_dir / app.name, "--window-trial", work, "--test-access"], cwd=root,
                         env=dict(found, AXIO_DEV_SCRIPT=str(turn)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Access passed." not in run.stdout:
        sys.exit("The access trial did not finish.")
    if b"Queued sends passed." not in run.stdout:
        sys.exit("The queued sends trial did not finish.")
    if os.name == "posix" and b"Startup files passed." not in run.stdout:
        sys.exit("The terminal startup trial did not finish.")


# An agent changes files while Changes is open.
@trial("changes")
def changes():
    view, state = root / "view", root / "view-data"
    for folder in [view, state]:
        folder.mkdir(mode=0o700)
    (view / "wave.txt").write_bytes(original)
    (view / "chart.txt").write_bytes(b"".join(b"mark %d\n" % n for n in range(1, 3001)))
    for args in [["init", "-q", "--template=", "-b", "shore-main"], ["config", "user.name", "Test"],
                 ["config", "user.email", "test@example.invalid"], ["add", "."], ["commit", "-qm", "start"]]:
        subprocess.run(["git", *args],
            cwd=view, env={**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
                           "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull},
            check=True, timeout=10)
    run = subprocess.run([bin_dir / app.name, "--window-trial", view, "--test-changes"], cwd=root,
        env=dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                 AXIO_DEV_SCRIPT=str(state / "turn.json")),
        timeout=60, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Live changes passed." not in run.stdout:
        sys.exit("The live changes trial did not finish.")


# Quit and start again with two projects. Each launch is a new process.
@trial("place")
def places():
    place, state = root / "place", root / "place-data"
    for folder in [place, state, place / "shore", place / "reef"]:
        folder.mkdir(mode=0o700)
    (place / "shore/wave.txt").write_bytes(b"high\n")
    (place / "shore/tide.txt").write_bytes(b"low\n")
    def place_trial(option, start="-"):
        run = subprocess.run([bin_dir / app.name, "--window-trial", start, "--test-place", option],
                             cwd=root, env=found, timeout=45, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        verify(run)
        if b"Place passed." not in run.stdout:
            sys.exit("Opening where the last window stopped did not finish.")
    # Someone who never turned it on is offered it when closing would lose work.
    state = root / "kept-data"
    state.mkdir(mode=0o700)
    found = dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state))
    place_trial("--keep")
    place_trial("--kept")
    state = root / "place-data"
    found = dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state))
    for session, prompt in [("low-tide", "when is it?"), ("spring-tide", "how high is it?")]:
        subprocess.run([engine.resolve(), "ask", "--new-session", session, prompt],
            cwd=place / "reef", env=dict(found, AXIO_DEV_SCRIPT=str(script)), stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL, check=True, timeout=15)
    logs = {p.name: p.read_bytes() for p in (state / "sessions").glob("*.jsonl")}
    for option, start in [("--choose", "-"), ("--next", "-"), ("--stopped", "-"),
                          ("--gone", "-"), ("--folder", place / "reef"), ("--off", "-")]:
        if option == "--gone":
            (place / "reef").rename(place / "moved")
        elif option == "--folder":
            (place / "moved").rename(place / "reef")
        place_trial(option, start)
    if ((place / "shore/wave.txt").read_bytes() != b"high\n" or (place / "shore/tide.txt").read_bytes() != b"low\n"
            or logs != {p.name: p.read_bytes() for p in (state / "sessions").glob("*.jsonl")}
            or sorted(p.name for p in place.rglob("*")) != ["reef", "shore", "tide.txt", "wave.txt"]):
        sys.exit("Opening projects again changed a project or a saved chat.")
    # The name and pin of a chat are no copy of any work and stay.
    if [p.parent.parent.name for p in state.glob("desktop/**/*.json")] != ["chats"]:
        sys.exit("Turning it off left copies behind or lost the name of a chat.")


# Leave agents at work and start again, in each way the app can end.
@trial("agents")
def agents_at_work():
    agents, state = root / "agents", root / "agents-data"
    for folder in [agents, state, agents / "shore", agents / "reef"]:
        folder.mkdir(mode=0o700)
    turn = state / "turn.json"
    found = dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state), AXIO_DEV_SCRIPT=str(turn))
    made = lambda: sorted(str(p.relative_to(agents).as_posix()) for p in agents.rglob("*.txt"))
    def runs(name):
        return [p / name for p in sorted((state / "runs").iterdir()) if (p / name).exists()]
    def wait_until(what, ready):
        end = time.monotonic() + 10
        while not ready():
            if time.monotonic() > end:
                sys.exit(f"Waited too long for {what}.")
            time.sleep(0.05)
    held = []
    def agents_trial(start, *options):
        trial = subprocess.Popen([bin_dir / app.name, "--window-trial", start, "--test-agents", *options],
                                 cwd=root, env=found, bufsize=0, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        parts = []
        def read():
            while part := trial.stdout.read(65536):
                parts.append(part)
        reader = threading.Thread(target=read, daemon=True)
        reader.start()
        try:
            trial.wait(timeout=45)
        except subprocess.TimeoutExpired:
            trial.kill()
        # The output ends with the app, unless an agent it left at work has it too.
        reader.join(timeout=5)
        if reader.is_alive():
            held.append(options)
        output = b"".join(parts)
        sys.stdout.buffer.write(output)
        sys.stdout.flush()
        # A closed window can end the process before the script does.
        for line in [b"Agents passed.", b"Window script completed."]:
            if line not in output.splitlines() or b"panicked" in output:
                sys.exit(f"Leaving agents at work did not finish: {options}")
    agents_trial("-", "--keep")
    if len(runs("keep")) != 2 or runs("stop"):
        sys.exit("Keep working was not recorded for both agents.")
    # An update replaces both programs while the turns that they started go on.
    for program in [bin_dir / app.name, helpers / engine.name]:
        newer = program.with_name("newer")
        shutil.copy2(program, newer)
        if os.name == "nt":
            # A running program can be renamed there, but not replaced.
            program.rename(program.with_name("older-" + program.name))
        os.replace(newer, program)
    # Its last file comes before its end, for which a slow computer can need seconds.
    wait_until("the end of the agent that works alone", lambda: len(subprocess.run(
        [engine.resolve(), "runs", "--json"], env=found, stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE, check=True, timeout=15).stdout.splitlines()) == 1)
    if made() != ["reef/early.txt", "reef/late.txt"]:
        sys.exit("An agent acted while its question was open.")
    agents_trial("-", "--next")
    # It has to come to its next change and ask, or nothing is shown here.
    wait_until("the question after the crash", lambda: any(
        b'"desktop.review"' in line and b"third.txt" in line
        for record in runs("record") for line in record.read_bytes().splitlines()))
    # The next start looks again. It fails unless this question still waits, with no
    # answer and no third file.
    if runs("keep"):
        sys.exit("A crash counted as a choice to let the agent work on.")
    if "shore/second.txt" not in made() or "shore/third.txt" in made():
        sys.exit("An agent changed a file after a crash.")
    agents_trial(agents / "shore", "--crashed")
    if len(runs("keep")) != 1:
        sys.exit("Keep working was not recorded again.")
    # The next start checks that too.
    if "shore/third.txt" in made():
        sys.exit("An agent answered the question that was left for the user.")
    agents_trial("-", "--asked")
    if len(runs("keep")) != 1:
        sys.exit("Keep working was not recorded for the next agent.")
    agents_trial("-", "--place")
    if list((state / "runs").iterdir()):
        sys.exit("Stopping an agent on the way out left its turn behind.")
    agents_trial("-", "--after")
    if len(runs("stop")) != 1:
        sys.exit("The platform ended the app and left an agent at work.")
    agents_trial("-", "--after", "--again")
    if made() != ["reef/early.txt", "reef/late.txt", "shore/last.txt", "shore/made.txt",
                  "shore/more.txt", "shore/second.txt", "shore/third.txt"]:
        sys.exit("An agent changed a file that nobody approved.")
    if list((state / "runs").iterdir()):
        sys.exit("Turns that were listed left folders behind.")
    agents_trial(agents / "shore", "--commands")
    # Nobody has seen a turn that ended while Axio asked about closing.
    state = root / "ends-data"
    state.mkdir(mode=0o700)
    found.update(HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state), AXIO_DEV_SCRIPT=str(state / "turn.json"))
    agents_trial("-", "--ends")
    if len(list((state / "runs").iterdir())) != 2:
        sys.exit("A turn that ended while Axio asked about closing was forgotten.")
    agents_trial("-", "--ends", "--again")
    if list((state / "runs").iterdir()):
        sys.exit("Turns that were listed left folders behind.")
    # Keep and quit leaves such a turn too, alone or beside an agent at work.
    for option in [[], ["--beside"]]:
        state = root / f"quit-data{len(option)}"
        state.mkdir(mode=0o700)
        found.update(HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state), AXIO_DEV_SCRIPT=str(state / "turn.json"))
        agents_trial("-", "--quit", *option)
        if len(list((state / "runs").iterdir())) != 1:
            sys.exit("Keep and quit forgot a turn that ended while Axio asked.")
        agents_trial("-", "--back")
        if list((state / "runs").iterdir()):
            sys.exit("Turns that were listed left folders behind.")
    if held:
        sys.exit(f"An agent held the output of the app that started it: {held}")


# New worktrees go beside the project, so it gets a folder of its own.
@trial("launch")
def launching():
    shore = root / "shore"
    launch = shore / "main"
    state = root / "launch-data"
    for folder in [shore, launch, state]:
        folder.mkdir(mode=0o700)
    (launch / "wave.txt").write_bytes(original)
    for args in [["init", "-q", "--template=", "-b", "shore-main"], ["add", "."],
                 ["commit", "-qm", "record coast"]]:
        subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", *args],
                       cwd=launch, env={**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
                                        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull},
                       check=True, timeout=15)
    (launch / "wave.txt").write_bytes(b"uncommitted\n")
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies":[
        [{"tool_call":{"id":"w","name":"write_file","arguments":{"path":"made.txt","content":"tide\n"}}}],
        [{"text":"Finished."}]]}))
    run = subprocess.run([bin_dir / app.name, "--window-trial", launch, "--test-launch"], cwd=root,
                         env=dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                                  AXIO_DEV_SCRIPT=str(turn)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Worktree send passed." not in run.stdout or b"Worktree send kept every prompt." not in run.stdout:
        sys.exit("The worktree send trial did not finish.")


# A repository has two worktrees, and one of them holds a file that is nowhere
# else. Either both lost their folders, or both are there.
def remove_worktrees(kind, done):
    # The trial looks for "work" in the paths, so only one may have it.
    home = root / f"lagoon-{kind}"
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
    run = subprocess.run([bin_dir / app.name, "--window-trial", lagoon, f"--test-worktree-{kind}"], cwd=root,
                         env=dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                                  AXIO_TRIAL_TRASH=str(trash)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    branches = subprocess.run([*git, "branch", "--format=%(refname:short)"], cwd=lagoon, env=clean,
                              check=True, timeout=15, stdout=subprocess.PIPE).stdout.split()
    if done not in run.stdout or branches != [b"saved", b"shore-main", b"work"]:
        sys.exit(f"The worktree {kind} trial did not finish or lost a branch.")


@trial("worktree-removal")
def worktree_removal():
    remove_worktrees("removal", b"Worktree record removal passed.")


@trial("worktree-trash")
def worktree_trash():
    remove_worktrees("trash", b"Worktree removal passed.")


# New worktrees get a file that Git ignores and run a command. One of them
# goes again after a cancel, so it leaves a branch without a folder.
@trial("worktree-setup", unix=True)
def worktree_setup():
    cove = root / "cove"
    harbour, state, trash = cove / "main", root / "cove-data", root / "cove-trash"
    for folder in [cove, harbour, state, trash]:
        folder.mkdir(mode=0o700)
    (harbour / "wave.txt").write_bytes(original)
    (harbour / ".gitignore").write_text("*.local\nseen.txt\n")
    clean = {**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
             "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull}
    for args in [["init", "-q", "--template=", "-b", "shore-main"], ["add", "."],
                 ["commit", "-qm", "record coast"]]:
        subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", *args],
                       cwd=harbour, env=clean, check=True, timeout=15)
    (harbour / ".env.local").write_text("TIDE=low\n")
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies":[
        [{"tool_call":{"id":"w","name":"write_file","arguments":{"path":"made.txt","content":"tide\n"}}}],
        [{"text":"Finished."}]]}))
    run = subprocess.run([bin_dir / app.name, "--window-trial", harbour, "--test-worktree-setup"], cwd=root,
                         env=dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                                  AXIO_DEV_SCRIPT=str(turn), AXIO_TRIAL_TRASH=str(trash)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    left = sorted(p.name for p in cove.iterdir())
    if b"Worktree set-up passed." not in run.stdout or left != [
            "chart-the-cove", "count-the-gulls", "follow-the-pilot", "main", "mend-the-nets",
            "watch-the-seals"]:
        sys.exit("The worktree set-up trial did not finish or left the wrong folders.")


# Made-up pictures go with a question that changes nothing.
@trial("pictures")
def pictures():
    gallery, state = root / "gallery", root / "gallery-data"
    for folder in [gallery, state]:
        folder.mkdir(mode=0o700)
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies":[[{"text":"A bay."}]]}))
    run = subprocess.run([bin_dir / app.name, "--window-trial", gallery, "--test-pictures"], cwd=root,
                         env=dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state),
                                  AXIO_DEV_SCRIPT=str(turn)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Pictures passed." not in run.stdout or len(list((state / "blobs").iterdir())) != 2:
        sys.exit("The pictures trial did not finish or kept something else.")


# Deleting works on chats of its own, and has to leave nothing of them.
@trial("deletion")
def deletion():
    shelf, state = root / "shelf", root / "shelf-data"
    for folder in [shelf, state]:
        folder.mkdir(mode=0o700)
    turn = state / "turn.json"
    turn.write_text(json.dumps({"replies":[[{"text":"A bay."}]]}))
    own = dict(env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state), AXIO_DEV_SCRIPT=str(turn))
    # One was cut off in another folder before the app starts.
    subprocess.run([engine.resolve(), "ask", "--new-session", "cut", "Off?"], cwd=state, env=own,
                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, check=True, timeout=15)
    (state / "sessions/cut.jsonl").rename(state / "sessions/cut.deleting")
    run = subprocess.run([bin_dir / app.name, "--window-trial", shelf, "--test-deletion"], cwd=root, env=own,
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if (b"Deletion passed." not in run.stdout or list((state / "sessions").glob("[!.]*"))
            or list((state / "blobs").iterdir())):
        sys.exit("The deletion trial did not finish or left something of a chat.")


# Signing in starts from the app. This stands in for the tool that opens the
# browser, and waits as that does until told or until the app lets go.
@trial("sign-in", unix=True)
def sign_in():
    reef, state, tool = root / "reef", root / "reef-data", root / "sign-in/tool"
    for folder in [reef, state, tool.parent]:
        folder.mkdir(mode=0o700)
    tool.write_text(f"#!{sys.executable}\n" + """
import os, select, sys
from pathlib import Path
here = Path(__file__).parent
assert os.read(0, 5) == b"open\\n"
with open(here / "asked", "a") as log:
    log.write(" ".join(sys.argv[1:]) + "\\n")
while True:
    if select.select([0], [], [], 0.02)[0] and not os.read(0, 64):
        with open(here / "let-go", "a") as log:
            log.write(".")
        sys.exit("Interrupted.")
    for name, said in [("approve", None), ("refuse", "ChatGPT sign-in was declined.")]:
        if (here / name).exists():
            (here / name).unlink()
            sys.exit(said)
""")
    tool.chmod(0o700)
    run = subprocess.run([bin_dir / app.name, "--window-trial", reef, "--test-sign-in"], cwd=root,
                         env=dict(env, HOME=str(state), AXIO_DIR=str(state), AXIO_TRIAL_SIGN_IN=str(tool)),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Sign-in passed." not in run.stdout:
        sys.exit("The sign-in trial did not finish.")
    # One was called off, and the last one was still open when the app ended.
    let_go, end = tool.with_name("let-go"), time.monotonic() + 10
    while len(let_go.read_text()) < 2:
        if time.monotonic() > end:
            sys.exit("A sign-in outlived the app.")
        time.sleep(0.05)


# A made-up gh answers for GitHub. A made-up ssh leads to a bare repository
# beside the project, so that a push reaches nothing else.
@trial("pull-requests", unix=True)
def pull_requests():
    bay, state, github = root / "bay", root / "bay-data", root / "github"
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
    run = subprocess.run([bin_dir / app.name, "--window-trial", bay, "--test-pull-requests"], cwd=root,
                         env=dict(env, HOME=str(state), AXIO_DIR=str(state), AXIO_TRIAL_GH=str(programs),
                                  AXIO_TRIAL_PROGRAMS=os.pathsep.join([str(programs), "/usr/bin", "/bin"])),
                         timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if b"Pull requests passed." not in run.stdout:
        sys.exit("The pull request trial did not finish.")


@trial("history")
def history_of_chats():
    script.write_text(json.dumps({"replies": [[{"text":"Synthetic reply\n\n## You\n\nspoofed"}]]}))
    for n in range(53):
        session = f"day-{n:02d}"
        if n == 51:
            script.write_text(json.dumps({"replies":[[{"text":"Café **tide**. Near tide [reef](https://example.invalid/invisible)."}]]}))
        elif n == 52:
            script.write_text(json.dumps({"replies":[[{"text":"Synthetic reply"}]]}))
        subprocess.run([engine.resolve(), "ask", "--new-session", session, f"island {n:02d}"],
            cwd=history, env=dict(env, AXIO_DEV_SCRIPT=str(script)), stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL, check=True, timeout=15)
        if n == 51:
            long_script = data / "long.json"
            for question, body in [("Old question 山", "Far tide. " + "Deep blue.\n" * 13100 + "🦀 Tail"),
                                   ("New question", "Last reply")]:
                long_script.write_text(json.dumps({"replies":[[{"text":body}]]}))
                subprocess.run([engine.resolve(), "ask", "--session", session, question],
                    cwd=history, env=dict(env, AXIO_DEV_SCRIPT=str(long_script)), stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL, check=True, timeout=15)
        os.utime(data / "sessions" / f"{session}.jsonl", (1700000000 + n,) * 2)
    before = {p.name:p.read_bytes() for p in (data / "sessions").glob("*.jsonl")}
    run = subprocess.run([bin_dir / app.name, "--window-trial", history, "--test-history"],
                         cwd=root, env=env, timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if (b"History trial passed." not in run.stdout
            or before != {p.name:p.read_bytes() for p in (data / "sessions").glob("*.jsonl")}):
        sys.exit("The history trial did not finish or changed saved chats.")
    settings = list((data / "desktop/chats").glob("*/chats.json"))
    if len(settings) != 1:
        sys.exit("Missing chat organization after exit.")
    run = subprocess.run([bin_dir / app.name, "--window-trial", history, "--test-history", "--restart"],
                         cwd=root, env=env, timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if (b"Conversation Find passed." not in run.stdout
            or b"Organization trial passed." not in run.stdout
            or b"Transcript pages passed." not in run.stdout or settings[0].exists()
            or before != {p.name:p.read_bytes() for p in (data / "sessions").glob("*.jsonl")}):
        sys.exit("The restart trial did not finish, left settings or changed saved chats.")
    (history / "resume.rs").touch()
    second = root / "second-project"
    second.mkdir()
    subprocess.run([engine.resolve(), "ask", "--new-session", "second", "second project"],
        cwd=second, env=dict(env, AXIO_DEV_SCRIPT=str(script)), stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL, check=True, timeout=15)
    before["second.jsonl"] = (data / "sessions/second.jsonl").read_bytes()
    resume = subprocess.run([bin_dir / app.name, "--window-trial", "-", "--test-resume-all"],
                         cwd=root, env=env, timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(resume)
    if b"Resume all passed." not in resume.stdout or before != {p.name:p.read_bytes() for p in (data / "sessions").glob("*.jsonl")}:
        sys.exit("Resuming multiple projects failed or changed a session.")
    resume = subprocess.run([bin_dir / app.name, "--window-trial", "-", "--test-resume-chat"],
                         cwd=root, env=env, timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(resume)
    if b"Recent project passed." not in resume.stdout or before != {p.name:p.read_bytes() for p in (data / "sessions").glob("*.jsonl")}:
        sys.exit("Resuming a saved chat failed or changed a session.")


trial("tables")(lambda: tables.run(root, bin_dir / app.name, env))


if sys.platform == "linux":
    @trial("traces")
    def trace_messages():
        import traces
        traces.run(root, app, env, verify)


if __name__ == "__main__":
    if sys.argv[1] == "--list":
        print("\n".join(chosen(sys.argv[2:])))
        sys.exit()
    names = chosen(sys.argv[2:])
    root = Path(sys.argv[1]).resolve()
    project = root / "project"
    project.mkdir()
    source = project / "wave.txt"
    source.write_bytes(original)
    subprocess.run(["git", "init", "--quiet", "--template=", "."], cwd=project,
                   env={**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
                        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull},
                   check=True, timeout=10)
    other = root / "other"
    other.mkdir()
    (other / "wave.txt").write_bytes(original)
    shutdown = root / "shutdown"
    shutdown.mkdir(mode=0o700)
    engine = Path(os.environ["CARGO_TARGET_DIR"]) / "engine/debug" / ("axio.exe" if os.name == "nt" else "axio")
    # Use the normal helper lookup and give it only synthetic local state.
    bundle = root / "history"
    bin_dir = bundle / "MacOS" if sys.platform == "darwin" else bundle
    helpers = bundle / "Helpers" if sys.platform == "darwin" else bundle
    history = root / "history-project"
    data = root / "history-data"
    for folder in [bin_dir, helpers, history, data]:
        folder.mkdir(parents=True, mode=0o700, exist_ok=True)
    shutil.copy2(app, bin_dir / app.name)
    shutil.copy2(engine, helpers / engine.name)
    script = data / "answer.json"
    script.write_text(json.dumps({"replies":[[{"text":"Synthetic reply"}]]}))
    env = {k:v for k,v in os.environ.items() if k in (
        "PATH","TMPDIR","SYSTEMROOT","WINDIR","TEMP","TMP","DISPLAY","WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR","XAUTHORITY","XDG_SESSION_TYPE","VK_ICD_FILENAMES","VK_DRIVER_FILES",
        "LIBGL_ALWAYS_SOFTWARE","LANG","LC_ALL")}
    env.update(HOME=str(data), USERPROFILE=str(data), AXIO_DIR=str(data))
    for name in names:
        TRIALS[name]()
