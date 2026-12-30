#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
if [[ $# -gt 1 || ( -n ${1:-} && ${1:-} != --voice-local && ${1:-} != --speech && ${1:-} != --models && ${1:-} != --window && ${1:-} != --voice-window ) ]]; then
    echo "Usage: $0 [--voice-local | --speech | --models | --window | --voice-window]" >&2
    exit 2
fi
scratch=$(mktemp -d "${TMPDIR:-/tmp}/axio-desktop-check.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
export RUSTUP_AUTO_INSTALL=0 CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$scratch/target}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
unset RUSTUP_TOOLCHAIN
# With AXIO_KEEP_GOING=1, as on GitHub, one run shows every fault: a failed
# check is noted, the rest still run, and `finish` fails. A failed build always
# ends the run, since the checks after it need the result.
keep_going=${AXIO_KEEP_GOING:-}
unset AXIO_KEEP_GOING
failed=()
check() {
    local status=0
    "$@" || status=$?
    if ((status == 0)); then return; fi
    if [[ $keep_going != 1 ]]; then exit "$status"; fi
    failed+=("$*")
}
finish() {
    if ((${#failed[@]} == 0)); then exit 0; fi
    printf 'Failed: %s\n' "${failed[@]}" >&2
    exit 1
}
if [[ ${1:-} == --window || ${1:-} == --voice-window ]]; then
    if [[ $(uname -s) == MINGW* || $(uname -s) == MSYS* ]]; then
        export CARGO_TARGET_DIR="$(cygpath -m "$CARGO_TARGET_DIR")"
    fi
    if [[ $1 == --voice-window ]]; then
        check cargo clippy --locked --offline --all-targets --features window-trial,voice-integrated --no-deps -- -D warnings
        cargo build --locked --offline --features window-trial,voice-integrated
    else
        if [[ $(uname -s) == Darwin ]]; then
            check cargo clippy --locked --offline --all-targets --features navigation-trial --no-deps -- -D warnings
            cargo build --locked --offline --features navigation-trial
            cp "$CARGO_TARGET_DIR/debug/axio-desktop" "$scratch/appkit-trial"
        fi
        check cargo clippy --locked --offline --all-targets --features window-trial --no-deps -- -D warnings
        cargo build --locked --offline --features window-trial
        (
            export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_INCREMENTAL=false
            engine_target="$(cd "$CARGO_TARGET_DIR" && pwd -P)/engine"
            cd ..
            cargo build --locked --offline --target-dir "$engine_target" -p axio
        )
    fi
    python3 - "$scratch" "$1" <<'PY'
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import threading
import time

def verify(run):
    sys.stdout.buffer.write(run.stdout)
    sys.stdout.flush()
    run.check_returncode()
    # The native event loop can exit successfully even after a failed assertion.
    if b"Window script completed." not in run.stdout.splitlines():
        sys.exit("The window script stopped before completing all assertions.")

root = Path(sys.argv[1]).resolve()
app = Path(os.environ["CARGO_TARGET_DIR"]) / "debug" / ("axio-desktop.exe" if os.name == "nt" else "axio-desktop")
if sys.argv[2:] == ["--voice-window"]:
    # Only the path checks need to pass. No component should be loaded.
    empty = root / "empty"
    empty.touch()
    env = {k: v for k, v in os.environ.items() if not k.startswith("AXIO_")}
    for key in ["AXIO_SDL2", "AXIO_ESPEAK_NG", "AXIO_SPEEXDSP", "AXIO_VOSK"]:
        env[key] = str(empty)
    env.update(AXIO_DIR=str(root), AXIO_VOSK_MODEL=str(root), AXIO_VOICE_SOURCE="sample-conversation")
    for option, done in [("--test-voice-settings", b"Voice settings passed."),
                         ("--test-dictation", b"Dictation key passed.")]:
        run = subprocess.run([app.resolve(), "--window-trial", "-", option],
                             cwd=root, env=env, timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        verify(run)
        if done not in run.stdout:
            sys.exit(f"{option} did not finish.")
    sys.exit(0)

# Take the offer of a speech model, then dictate. Sound, words and model are
# made up, and nothing opens a microphone or a connection.
speech = root / "speech"
speech.mkdir(mode=0o700)
run = subprocess.run([app.resolve(), "--window-trial", "-", "--test-dictation"], cwd=root,
                     env=dict({k: v for k, v in os.environ.items() if not k.startswith("AXIO_")},
                              AXIO_DIR=str(speech)),
                     timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
verify(run)
if b"Dictation key passed." not in run.stdout:
    sys.exit("The dictation trial did not finish.")

project = root / "project"
project.mkdir()
source = project / "wave.txt"
original = b"lagoon\nx\nlagoon\n"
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
for mode in ["--test-interaction", "--test-quit", "--test-after-quit"]:
    run = subprocess.run([app.resolve(), "--window-trial", other, mode], cwd=root,
        env=dict(os.environ, AXIO_DIR=str(shutdown)), timeout=45,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if mode == "--test-interaction" and b"Part of a change passed." not in run.stdout:
        sys.exit("The trial of a change that is too long to show did not finish.")
if (other / "wave.txt").read_bytes() != original:
    sys.exit("An application quit wrote an edit to the project.")
state = root / "state"
state.mkdir(mode=0o700)
calls = [
    {"tool_call": {"id": "read", "name": "read_file", "arguments": {"path": "wave.txt"}}},
    {"tool_call": {"id": "edit", "name": "edit_file",
                   "arguments": {"path": "wave.txt", "old_text": "x", "new_text": "island"}}},
]
(state / "review.json").write_text(json.dumps({"replies": [calls, [{"text": "Finished."}]]}))
engine = Path(os.environ["CARGO_TARGET_DIR"]) / "engine/debug" / ("axio.exe" if os.name == "nt" else "axio")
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
    if option == "--test-save" and b"Queue selection passed." not in run.stdout:
        sys.exit("The follow-up selection trial did not finish.")
    if option == "--test-save" and b"Queue passed." not in run.stdout:
        sys.exit("The follow-up queue trial did not finish.")
    if (marker not in run.stdout or source.read_bytes() != original
            or (other / "wave.txt").read_bytes() != original
            or (project / "New Notes.md").read_bytes() != b""):
        sys.exit("The window trial did not finish or wrote a draft to disk.")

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
script.write_text(json.dumps({"replies": [[{"text":"Synthetic reply\n\n## You\n\nspoofed"}]]}))
env = {k:v for k,v in os.environ.items() if k in (
    "PATH","TMPDIR","SYSTEMROOT","WINDIR","TEMP","TMP","DISPLAY","WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR","XAUTHORITY","XDG_SESSION_TYPE","VK_ICD_FILENAMES","VK_DRIVER_FILES",
    "LIBGL_ALWAYS_SOFTWARE","LANG","LC_ALL")}
env.update(HOME=str(data), USERPROFILE=str(data), AXIO_DIR=str(data))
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
# Its own data folder keeps the saved chats above unchanged.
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
wait_until("the agent that works alone", lambda: "reef/late.txt" in made())
if made() != ["reef/early.txt", "reef/late.txt"]:
    sys.exit("An agent acted while its question was open.")
agents_trial("-", "--next")
# It has to come to its next change and ask, or nothing is shown here.
wait_until("the question after the crash", lambda: any(
    b'"desktop.review"' in line and b"third.txt" in line
    for record in runs("record") for line in record.read_bytes().splitlines()))
time.sleep(1)
if runs("keep"):
    sys.exit("A crash counted as a choice to let the agent work on.")
if "shore/second.txt" not in made() or "shore/third.txt" in made():
    sys.exit("An agent changed a file after a crash.")
agents_trial(agents / "shore", "--crashed")
if len(runs("keep")) != 1:
    sys.exit("Keep working was not recorded again.")
time.sleep(1)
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
# Made-up pictures go with a question that changes nothing.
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
if os.name == "posix":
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
# A made-up gh answers for GitHub.
if os.name == "posix":
    bay, state, programs = root / "bay", root / "bay-data", root / "github"
    for folder in [bay, state, programs]:
        folder.mkdir(mode=0o700)
    page = "https://github.example/example/project"
    (programs / "home.json").write_text(json.dumps({
        "full_name": "example/project", "default_branch": "main", "private": False, "fork": False}))
    row = {"number": 12, "title": "feat: follow the tide", "state": "open", "draft": True,
           "html_url": page + "/pull/12", "base": {"ref": "main"},
           "head": {"ref": "tide-fix", "sha": "a" * 40, "user": {"login": "example"}}}
    (programs / "list.json").write_text(json.dumps([row]))
    (programs / "gh").write_text("""#!/bin/sh
here="${0%/*}"
printf '%s\\n' "$*" >> "$here/asked"
# Outlasts Axio's own limit for gh, so only Axio can end it.
if [ -e "$here/slow" ]; then echo $$ > "$here/waits"; exec sleep 60; fi
case "$*" in
  "auth status"*) if [ -e "$here/signed-out" ]; then exit 1; fi ;;
  *"--method GET"*) cat "$here/list.json" ;;
  api*) cat "$here/home.json" ;;
  *) exit 9 ;;
esac
""")
    (programs / "gh").chmod(0o700)
    (bay / "wave.txt").write_bytes(original)
    alone = {**{k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
             "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull}
    for args in [["init", "-q", "--template=", "-b", "main"], ["config", "user.name", "Test"],
                 ["config", "user.email", "test@example.invalid"], ["add", "."], ["commit", "-qm", "start"],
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

PY
    finish
fi
if [[ ${1:-} == --models ]]; then
    : "${AXIO_WHISPER_CLI:?Set the local recognition executable}"
    : "${AXIO_WHISPER_MODEL:?Set the local speech model file}"
    : "${AXIO_ESPEAK_NG:?Set the local speech synthesizer}"
    : "${AXIO_LLAMA_COMPLETION:?Set the local completion executable}"
    : "${AXIO_LOCAL_GGUF:?Set the local conversation model file}"
    unset AXIO_VOICE_SOURCE AXIO_SDL2
    if [[ $(uname -s) == MINGW* || $(uname -s) == MSYS* ]]; then
        export CARGO_TARGET_DIR="$(cygpath -m "$CARGO_TARGET_DIR")"
    fi
    AXIO_TEST_MODELS=1 cargo test --locked --offline --features audio-fixtures \
        conversation::model_trial:: -- --ignored --test-threads=1 --nocapture
    if [[ -n ${AXIO_SPEEXDSP:-} ]]; then
        AXIO_TEST_MODELS=1 cargo test --locked --offline --features audio-fixtures \
            generated_speech_and_delayed_echo -- --nocapture
    fi
    exit 0
fi
check_speech() {
    local test
    for test in SpeechTrial ConversationTrial; do
        xcrun swiftc -target "$(uname -m)-apple-macosx26.0" -parse-as-library -warnings-as-errors \
            src/LocalSpeech.swift src/Conversation.swift "tests/$test.swift" -o "$scratch/$test"
        "$scratch/$test"
    done
}
if [[ ${1:-} == --speech ]]; then
    if [[ $(uname -s) != Darwin ]]; then
        echo "Use --voice-local to test the portable speech adapter." >&2
        exit 2
    fi
    check_speech
    exit 0
fi
check cargo fmt --all -- --check
check cargo clippy --locked --offline --all-targets -p dictation -- -D warnings
check cargo test --no-fail-fast --locked --offline -p dictation
if [[ $(uname -s) != Darwin ]]; then
    # Git Bash launches native Rust tools with Windows paths.
    suffix=""
    if [[ $(uname -s) != Linux ]]; then
        suffix=".exe"
        mkdir -p "$CARGO_TARGET_DIR"
        export CARGO_TARGET_DIR="$(cygpath -m "$CARGO_TARGET_DIR")"
    fi
    ./build.sh
    export AXIO_TEST_ENGINE="$CARGO_TARGET_DIR/debug/axio$suffix"
    "$AXIO_TEST_ENGINE" --version
    modes=(default)
    if [[ ${1:-} == --voice-local ]]; then
        modes+=(voice-local)
    fi
    for mode in "${modes[@]}"; do
        # Bash 3.2 on macOS, where a test runs this, calls an empty list unset.
        features=()
        if [[ $mode != default ]]; then features=(--features "$mode"); fi
        check cargo clippy --locked --offline --all-targets --no-deps ${features[@]+"${features[@]}"} -- -D warnings
        check cargo test --no-fail-fast --locked --offline ${features[@]+"${features[@]}"} -- --include-ignored
    done
    if [[ ${1:-} == --voice-local ]]; then
        ./build.sh --voice-local
        if [[ ${AXIO_TEST_PORTABLE_AUDIO:-} == 1 ]]; then
            : "${AXIO_SPEEXDSP:?Set an absolute SpeexDSP library path}"
            : "${AXIO_ESPEAK_NG:?Set an absolute eSpeak NG path}"
            : "${AXIO_SDL2:?Set an absolute SDL2 library path}"
            SDL_AUDIODRIVER=dummy check cargo test --no-fail-fast --locked --offline --features audio-fixtures local::duplex::fixture -- --nocapture
        fi
    fi
    finish
fi
appkit() {
    xcrun clang -fobjc-arc -Wall -Werror -framework AppKit "tests/$1.m" -o "$scratch/$1" &&
        "$scratch/$1"
}
quit() {
    appkit Quit | grep -F 'System Quit passed.'
}
check appkit TextViewUndo
check quit
check appkit TextViewReview
check appkit TranscriptView
# Only the Mac app is released, so only its dependencies need licences.
check python3 -B ../scripts/notices.py axio-desktop axio >/dev/null
check cargo clippy --locked --offline --all-targets --no-deps -- -D warnings
./build.sh
export AXIO_TEST_ENGINE="$CARGO_TARGET_DIR/debug/Axio.app/Contents/Helpers/axio"
codesign --verify --strict "$AXIO_TEST_ENGINE"
"$AXIO_TEST_ENGINE" --version
check cargo test --no-fail-fast --locked --offline -- --include-ignored

# Exercise the same text services and local adapter used by the other hosts.
check cargo clippy --locked --offline --all-targets --no-deps --features portable-ui,voice-local -- -D warnings
check cargo test --no-fail-fast --locked --offline --features portable-ui,voice-local -- --include-ignored

# Explicit because this gate needs the macOS 26 SDK and installed English
# voices. It never opens the input device or downloads an asset.
if [[ ${1:-} == --voice-local ]]; then
    check_speech
    check cargo clippy --locked --offline --all-targets --features voice-local --no-deps -- -D warnings
    ./build.sh --voice-local
    export AXIO_TEST_ENGINE="$CARGO_TARGET_DIR/debug/Axio Trial.app/Contents/Helpers/axio"
    check cargo test --no-fail-fast --locked --offline --features voice-local -- --include-ignored
fi
finish
