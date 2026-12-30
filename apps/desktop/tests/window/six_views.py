"""Pictures of the app as macOS shows it, for a hosted runner.

    python3 -B six_views.py APP ENGINE PICTURES

Makes a project and starts APP on it with scripted replies, twice. The first
start presses Return in the message box in many ways and writes a line for
each to `return.txt`. The second one saves
`1-project`, `2-answer`, `3-changes`, `4-file`, `5-picker`, `6-approval`,
`7-question-file`, `8-question-terminal` and `9-latest`.
APP is built with the feature `navigation-trial`: the feature `window-trial`
swaps the native text views of macOS for the portable ones. Ends with an
error if a press of Return did anything wrong or a picture is missing.
"""
import os
from pathlib import Path
import selectors
import shutil
import subprocess
import sys
import tempfile
import time

VIEWS = ["1-project", "2-answer", "3-changes", "4-file", "5-picker", "6-approval",
         "7-question-file", "8-question-terminal", "9-latest"]
# For each start, by its option: its log, its last line, and its time in seconds.
RETURN, PICTURES = "--test-real-return", "--test-six-views"
STARTS = {RETURN: ("return.txt", b"Return finished", 150), PICTURES: ("log.txt", b"Views finished", 330)}

TIDE = """//! Works out when a boat can cross the bar.

/// The height of the water, in centimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Height(pub i32);

pub struct Tide {
    pub low: Height,
    pub high: Height,
}

impl Tide {
    /// Whether a boat with this draught can cross at `now`.
    pub fn can_cross(&self, now: Height, draught: i32) -> bool {
        now.0 - draught > 20
    }

    pub fn range(&self) -> i32 {
        self.high.0 - self.low.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deep_boat_waits() {
        let tide = Tide { low: Height(40), high: Height(320) };
        assert!(!tide.can_cross(Height(120), 140));
        assert_eq!(tide.range(), 280);
    }
}
"""
EDITED = TIDE.replace("now.0 - draught > 20", "now.0 - draught >= self.margin()").replace(
    "    pub fn range", """    /// Kept clear under the keel, in centimetres.
    fn margin(&self) -> i32 {
        20 + self.range() / 20
    }

    pub fn range""")


def step(line):
    print(f"[script] {line}", flush=True)


def harbour(project):
    (project / "src").mkdir(parents=True)
    (project / "docs").mkdir()
    for name, text in {
        "src/tide.rs": TIDE,
        "src/main.rs": 'mod tide;\n\nfn main() {\n    println!("Harbour");\n}\n',
        "README.md": "# Harbour\n\nA small tide table for one harbour.\n",
        "docs/office.md": "# Opening times\n\nThe office opens at eight.\n",
        "Cargo.toml": '[package]\nname = "harbour"\nversion = "0.1.0"\nedition = "2021"\n',
    }.items():
        (project / name).write_text(text, encoding="utf-8")
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    git = ["git", "-c", "user.name=Sample", "-c", "user.email=sample@example.invalid"]
    for args in [["init", "-q", "--template=", "-b", "main"], ["add", "."],
                 ["commit", "-qm", "Start the tide table"]]:
        subprocess.run([*git, *args], cwd=project, env=env, check=True, timeout=30)
    (project / "src/tide.rs").write_text(EDITED, encoding="utf-8")
    (project / "docs/office.md").write_text(
        "# Opening times\n\nThe office opens at seven in summer.\n", encoding="utf-8")


def follow(app, log, last, limit):
    """Shows and keeps what the app says, until it ends or its time is up."""
    deadline = time.monotonic() + limit
    ready = selectors.DefaultSelector()
    ready.register(app.stdout, selectors.EVENT_READ)
    while (left := deadline - time.monotonic()) > 0:
        if not ready.select(min(left, 1)):
            continue
        # Not a whole line: a program that stops in the middle of one must
        # not hold this up.
        said = os.read(app.stdout.fileno(), 65536)
        if not said:
            step(f"the app ended with {app.wait(15)}")
            return
        log.write(said)
        log.flush()
        sys.stdout.buffer.write(said)
        sys.stdout.flush()
        if last in said:
            deadline = min(deadline, time.monotonic() + 15)
    step("the app is still open, so it is closed now")


def start(option, app, engine, pictures):
    """Runs the app once, with a project and data of its own."""
    name, last, limit = STARTS[option]
    root = Path(tempfile.mkdtemp(prefix="six-views-")).resolve()
    project, data = root / "Harbour", root / "data"
    data.mkdir(mode=0o700)
    harbour(project)
    step("made the project")

    # The app looks for its engine in the folder beside its own.
    bundle = root / "app"
    for source, folder in [(app, "MacOS"), (engine, "Helpers")]:
        (bundle / folder).mkdir(parents=True)
        shutil.copy2(source, bundle / folder)
    script = root / "replies.json"
    script.write_text('{"replies":[]}', encoding="utf-8")
    env = {k: v for k, v in os.environ.items() if k in ("PATH", "TMPDIR", "LANG", "LC_ALL")}
    env.update(HOME=str(data), AXIO_DIR=str(data), AXIO_DEV_SCRIPT=str(script),
               AXIO_SIX_VIEWS=str(pictures), RUST_BACKTRACE="1")
    step(f"start the app with {option}")
    started = subprocess.Popen(
        [bundle / "MacOS" / Path(app).name, "--window-trial", project, option],
        cwd=root, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT)
    try:
        with open(pictures / name, "wb") as log:
            follow(started, log, last, limit)
    finally:
        started.kill()
        started.wait(15)
        shutil.rmtree(root, ignore_errors=True)
    return (pictures / name).read_bytes()


def main(app, engine, pictures):
    if os.environ.get("GITHUB_ACTIONS") != "true":
        sys.exit("This opens a window and takes the front. Run it on a hosted runner only.")
    pictures = Path(pictures).resolve()
    (pictures / "parts").mkdir(parents=True, exist_ok=True)

    # A Mac with a trackpad shows its scroll bars only while scrolling.
    subprocess.run(["defaults", "write", "-g", "AppleShowScrollBars", "-string", "WhenScrolling"],
                   check=False, timeout=30)
    awake = subprocess.Popen(["caffeinate", "-d", "-u", "-t", "600"])
    wrong = []
    try:
        # Without its last line, no case counts.
        if b"Return finished: ok" not in start(RETURN, app, engine, pictures):
            wrong.append("Return did something wrong or was not tried to the end")
        start(PICTURES, app, engine, pictures)
    finally:
        awake.kill()
        awake.wait(15)

    for path in sorted(pictures.rglob("*.png")):
        step(f"{path.relative_to(pictures)}: {path.stat().st_size} bytes")
    missing = [view for view in VIEWS if not (pictures / f"{view}.png").is_file()]
    if missing:
        wrong.append(f"missing pictures: {', '.join(missing)}")
    if wrong:
        sys.exit("WRONG: " + "; ".join(wrong))
    step("Return is right and all pictures are there")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
