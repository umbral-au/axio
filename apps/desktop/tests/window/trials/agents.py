import os
import shutil
import subprocess
import sys
import threading
import time
from voice_trials import app, show

ORDER = 8


# Leave agents at work and start again, in each way the app can end.
def run(ctx):
    agents, state = ctx.root / "agents", ctx.root / "agents-data"
    for folder in [agents, state, agents / "shore", agents / "reef"]:
        folder.mkdir(mode=0o700)
    turn = state / "turn.json"
    found = dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state), AXIO_DEV_SCRIPT=str(turn))
    made = lambda: sorted(str(p.relative_to(agents).as_posix()) for p in agents.rglob("*.txt"))
    def runs(name):
        return [p / name for p in sorted((state / "runs").iterdir()) if (p / name).exists()]
    def wait_until(what, ready):
        end = time.monotonic() + 10
        while not ready():
            if time.monotonic() > end:
                sys.exit(f"Waited too long for {what}.")
            time.sleep(0.05)
    def at_work():
        return len(subprocess.run([ctx.engine.resolve(), "runs", "--json"], env=found, stdin=subprocess.DEVNULL,
                                  stdout=subprocess.PIPE, check=True, timeout=15).stdout.splitlines())
    held = []
    def agents_trial(start, *options):
        trial = subprocess.Popen([ctx.bin_dir / app.name, "--window-trial", start, "--test-agents", *options],
                                 cwd=ctx.root, env=found, bufsize=0, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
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
            trial.wait()
            raise
        finally:
            # The output ends with the app, unless an agent it left at work has it too.
            reader.join(timeout=5)
            if reader.is_alive():
                held.append(options)
            output = b"".join(parts)
            show(output)
        # Closing the window can end the app before the script does, which counts as 1.
        if trial.returncode not in (0, 1):
            sys.exit(f"The app ended with {trial.returncode}: {options}")
        for line in [b"Agents passed.", b"Window script completed."]:
            if line not in output.splitlines() or b"panicked" in output:
                sys.exit(f"Leaving agents at work did not finish: {options}")
    agents_trial("-", "--keep")
    if len(runs("keep")) != 2 or runs("stop"):
        sys.exit("Keep working was not recorded for both agents.")
    # An update replaces both programs while the turns that they started go on.
    for program in [ctx.bin_dir / app.name, ctx.helpers / ctx.engine.name]:
        newer = program.with_name("newer")
        shutil.copy2(program, newer)
        if os.name == "nt":
            # A running program can be renamed there, but not replaced.
            program.rename(program.with_name("older-" + program.name))
        os.replace(newer, program)
    # Its last file comes before its end, for which a slow computer can need seconds.
    wait_until("the end of the agent that works alone", lambda: at_work() == 1)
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
    # The app only asks it to stop, and the next start says how it stands by then.
    wait_until("the end of the agent that was told to stop", lambda: at_work() == 0)
    agents_trial("-", "--after", "--again")
    if made() != ["reef/early.txt", "reef/late.txt", "shore/last.txt", "shore/made.txt",
                  "shore/more.txt", "shore/second.txt", "shore/third.txt"]:
        sys.exit("An agent changed a file that nobody approved.")
    if list((state / "runs").iterdir()):
        sys.exit("Turns that were listed left folders behind.")
    agents_trial(agents / "shore", "--commands")
    # Nobody has seen a turn that ended while Axio asked about closing.
    state = ctx.root / "ends-data"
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
        state = ctx.root / f"quit-data{len(option)}"
        state.mkdir(mode=0o700)
        found.update(HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state), AXIO_DEV_SCRIPT=str(state / "turn.json"))
        agents_trial("-", "--quit", *option)
        if len(list((state / "runs").iterdir())) != 1:
            sys.exit("Keep and quit forgot a turn that ended while Axio asked.")
        agents_trial("-", "--back")
        if list((state / "runs").iterdir()):
            sys.exit("Turns that were listed left folders behind.")
    # A folder that takes no new file, which Windows has no such rights for.
    for options in [] if os.name == "nt" else [[], ["unknown"], ["several"]]:
        state = ctx.root / "-".join(["unheard-data", *options])
        state.mkdir(mode=0o700)
        found.update(HOME=str(state), AXIO_DIR=str(state), AXIO_DEV_SCRIPT=str(state / "turn.json"))
        try:
            agents_trial("-", "--unheard", *options)
        finally:
            for turn in (state / "runs").iterdir():
                turn.chmod(0o700)
        if runs("stop") or len(runs("record")) != 1 + 2 * ("several" in options):
            sys.exit("Closing anyway lost a turn that Axio could not stop.")
    if held:
        sys.exit(f"An agent held the output of the app that started it: {held}")
