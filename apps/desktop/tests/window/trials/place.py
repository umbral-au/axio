import subprocess
import sys
from voice_trials import app, run_trial, verify

ORDER = 7


# Quit and start again with two projects. Each launch is a new process.
def run(ctx):
    place, state = ctx.root / "place", ctx.root / "place-data"
    for folder in [place, state, place / "shore", place / "reef"]:
        folder.mkdir(mode=0o700)
    (place / "shore/wave.txt").write_bytes(b"high\n")
    (place / "shore/tide.txt").write_bytes(b"low\n")
    def place_trial(option, start="-"):
        run = run_trial([ctx.bin_dir / app.name, "--window-trial", start, "--test-place", option],
                        cwd=ctx.root, env=found, timeout=45)
        verify(run)
        if b"Place passed." not in run.stdout:
            sys.exit("Opening where the last window stopped did not finish.")
    # Someone who never turned it on is offered it when closing would lose work.
    state = ctx.root / "kept-data"
    state.mkdir(mode=0o700)
    found = dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state))
    place_trial("--keep")
    place_trial("--kept")
    state = ctx.root / "place-data"
    found = dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state))
    for session, prompt in [("low-tide", "when is it?"), ("spring-tide", "how high is it?")]:
        subprocess.run([ctx.engine.resolve(), "ask", "--new-session", session, prompt],
            cwd=place / "reef", env=dict(found, AXIO_DEV_SCRIPT=str(ctx.script)), stdin=subprocess.DEVNULL,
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
    restarts(ctx)


# A chat that can't be read, then a project that is removed just before a crash.
def restarts(ctx):
    place, state = ctx.root / "restarts", ctx.root / "restarts-data"
    for folder in [place, state, place / "shore", place / "reef"]:
        folder.mkdir(mode=0o700)
    own = dict(ctx.env, HOME=str(state), USERPROFILE=str(state), AXIO_DIR=str(state))
    subprocess.run([ctx.engine.resolve(), "ask", "--new-session", "low-tide", "when is it?"], cwd=place / "reef",
                   env=dict(own, AXIO_DEV_SCRIPT=str(ctx.script)), stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, check=True, timeout=15)
    for mode in ["--begin", "--unread", "--remove", "--removed"]:
        # The saved chat is away at the start of this launch, and comes back in it.
        if mode == "--unread":
            (state / "sessions/low-tide.jsonl").rename(state / "low-tide.jsonl")
        run = run_trial([ctx.bin_dir / app.name, "--window-trial", "-", "--test-place", mode],
                        cwd=ctx.root, env=own, timeout=45)
        verify(run)
        if b"Place passed." not in run.stdout:
            sys.exit(f"The trial of restarts stopped at {mode}.")
