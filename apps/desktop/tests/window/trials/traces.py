"""A Linux window trial. A second copy of this file stands in for the engine."""
import ctypes
from difflib import SequenceMatcher
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import time


ORDER = 19
LINUX_ONLY = True
CASES = {
    "stop": ["failed with queue", "stop twice", "change chat", "change project", "due", "checking", "late with queue",
             "old target", "missing folder", "stop after last word", "two returned turns"],
    "answers": [
        "direct model", "direct access", "direct web",
        "direct yes", "direct yes after switch", "plain no", "switch during press",
        "no with note", "opened command", "unsaved edit", "partial change", "remember",
    ],
    "queue": [
        "wrong grant", "right grant", "another project", "change access", "change provider",
        "web", "archive", "close", "pause", "dialog", "failed start", "recall",
        "edit queued", "direct switch", "direct edit", "direct cancel", "direct undecided",
        "direct picture", "direct during", "direct blocked",
        "failed lookup", "direct failed lookup", "change model", "direct failed start",
    ],
}


def record(data, text):
    with tempfile.NamedTemporaryFile(dir=data / "seen", delete=False) as file:
        file.write(text.encode())


def wait(path):
    until = time.monotonic() + 15
    while not path.exists():
        if time.monotonic() >= until or not path.parent.exists() or os.getppid() == 1:
            raise RuntimeError(f"waiting for {path.name}")
        time.sleep(.01)


def emit(**event):
    print(json.dumps(event), flush=True)


def questions(data, turn, case, about):
    (data / "running").touch()
    wait(data / "ask")
    if case == "partial change":
        requests = [dict(tool="write_file", path="wave.txt", part="-low\n"*400, omitted=12345)]
    elif case in ("opened command", "remember"):
        commands = ["echo bay"]
        if case == "remember" and not about["web_search"]:
            commands.extend(["echo bay", "echo reef"])
        requests = [dict(tool="shell", path="", preview=cmd) for cmd in commands]
    else:
        requests = [dict(tool="write_file", path="wave.txt",
                         preview="--- a/wave.txt\n+++ b/wave.txt\n@@ -1 +1 @@\n-low\n+high\n")]
    for n, review in enumerate(requests, 1):
        record(data, f"request {n} {review['tool']} " + (review['path'] or review['preview']))
        emit(type="desktop.review", request=n, **review)
        reply = turn / f"answer-{n}"
        wait(reply)
        record(data, reply.name + " " + reply.read_text().rstrip("\n"))
    names = sorted(p.name for p in turn.iterdir() if p.name.startswith("answer-") or p.name in ("stop", "keep"))
    record(data, "published: " + " ".join(names))


def engine():
    import fcntl
    os.umask(0o077)
    data = Path(os.environ["AXIO_DIR"])
    case = os.environ["AXIO_TRACE_CASE"]
    args = sys.argv[1:]
    folder = Path.cwd().relative_to(data.parent)
    if data != Path(__file__).parent / "data" or Path.home() != data or "AXIO_DEV_SCRIPT" in os.environ:
        raise RuntimeError("unexpected engine environment")
    if sys.stdin.buffer.read(1):
        record(data, "unexpected engine input")
        raise RuntimeError("unexpected engine input")
    if args == ["models", "--json"]:
        record(data, f"{folder} models --json")
        (data / "listing").touch()
        wait(data / "release")
        if case in ("failed lookup", "direct failed lookup"):
            sys.exit(1)
        for spec in ("bay:green", "reef:blue", "bay:red"):
            emit(spec=spec, credentials="none", default=spec == "bay:green" and case != "direct undecided",
                 pictures=True, web_search=True)
        return
    if args == ["config", "get", "reasoning", "--json"]:
        record(data, f"{folder} config get reasoning --json")
        if case in ("failed start", "direct failed start"):
            Path(sys.argv[0]).chmod(0o600)
        emit(key="reasoning", value=None)
        return
    if args == ["sessions", "--json", "--limit", "51", "--offset", "0"]:
        return  # No saved chats. The window asks at a moment of its own, so this has no place in the record.
    if "--desktop-run" not in args:
        record(data, "unexpected engine invocation")
        raise RuntimeError("unexpected engine invocation")

    at = args.index("--desktop-run") + 1
    turn = data / "runs" / args[at]
    args[at] = "@" + turn.name
    record(data, f"{folder} {' '.join(args)}")
    about = json.loads((turn / "about").read_bytes())
    assert Path(about["project"]) == Path.cwd()
    for i, picture in enumerate(about["pictures"], 1):
        picture_bytes = (turn / f"picture-{i}").read_bytes()
        assert picture.pop("sha256") == hashlib.sha256(picture_bytes).hexdigest()
        picture["file"] = f"picture-{i}"
    files = " ".join(sorted(file.name for file in turn.iterdir()))
    record(data, f"  {files}")
    del about["started"], about["project"]
    record(data, "  " + json.dumps(about, sort_keys=True, ensure_ascii=False))
    with (turn / "lock").open("xb") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        lock.write(b"working\n")
        lock.flush()
        session = about["session"] or "new"
        emit(type="turn.started", session=session, version=1)
        last_word = case == "stop after last word" and about["prompt"] == "A message"
        if last_word:
            emit(type="item.completed", id=1, item={"type": "message", "text": "done"})
        if os.environ["AXIO_TRACE_AREA"] == "stop":
            again = about["prompt"] == "next turn" or about["session"] == "B" and case == "two returned turns"
            (data / ("second" if again else "running")).touch()
            wait(data / ("finish second" if again else "finish"))
            assert not (turn / "keep").exists() and not list(turn.glob("answer-*"))
            if (turn / "stop").exists():
                assert not (turn / "stop").read_bytes()
                record(data, "stop: empty file")
                if not last_word:
                    emit(type="turn.ended", outcome="interrupted")
                    emit(type="result", session=session, version=1, outcome="interrupted",
                         turn_outcome="interrupted", exit_code=130, cleanup="complete")
                    return
            else:
                record(data, "finish without stop")
            if case == "failed with queue" and about["prompt"] == "A message":
                emit(type="turn.ended", outcome="failed")
                emit(type="result", session=session, version=1, outcome="failed",
                     turn_outcome="failed", exit_code=1, cleanup="complete")
                return
        if os.environ["AXIO_TRACE_AREA"] == "answers" and not case.startswith("direct "):
            questions(data, turn, case, about)
        if case in ("direct during", "direct blocked") and about["prompt"] == "A message":
            (data / "running").touch()
            wait(data / "finish")
            if case == "direct blocked":
                emit(type="turn.ended", outcome="failed")
                emit(type="result", session=session, version=1, outcome="failed",
                     turn_outcome="failed", exit_code=1, cleanup="complete")
                return
        if not last_word:
            emit(type="item.completed", id=1, item={"type": "message", "text": "done"})
        emit(type="turn.ended", outcome="completed")
        emit(type="result", session=session, version=1, outcome="completed",
             turn_outcome="completed", exit_code=0, cleanup="complete")


# One kernel event queue orders the engine's observations with the app's
# renames and removals, even for a turn created and discarded in one callback.
class Effects:
    def __init__(self, data):
        desktop = data / "desktop"
        for path in (desktop, desktop / "queues", desktop / "drafts"):
            path.mkdir(mode=0o700)
        libc = ctypes.CDLL(None, use_errno=True)
        self.watches = {}
        self.names = {}
        project = hashlib.sha256(os.fsencode(data.parent / "shore")).hexdigest()
        paths = (data / "runs", data / "seen",
                 desktop / "queues" / project, desktop / "drafts" / project)
        for path in paths:
            path.mkdir(mode=0o700)
        self.fd = libc.inotify_init1(os.O_NONBLOCK | os.O_CLOEXEC)
        if self.fd == -1:
            raise OSError(ctypes.get_errno(), "cannot watch the trial")
        for path in paths:
            # IN_MOVED_TO, IN_CREATE, IN_DELETE
            wd = libc.inotify_add_watch(self.fd, os.fsencode(path), 0x80 | 0x100 | 0x200)
            if wd == -1:
                os.close(self.fd)
                raise OSError(ctypes.get_errno(), "cannot watch the trial")
            self.watches[wd] = path

    def lines(self):
        while True:
            try:
                events = os.read(self.fd, 65536)
            except BlockingIOError:
                return
            at = 0
            while at < len(events):
                wd, mask, _, size = struct.unpack_from("iIII", events, at)
                at += 16
                name = os.fsdecode(events[at:at + size].rstrip(b"\0"))
                at += size
                path = self.watches[wd]
                if path.name == "seen":
                    text = (path / name).read_text()
                    for key, label in self.names.items():
                        text = text.replace("@" + key, label)
                    yield text
                elif path.name == "runs":
                    if mask & 0x100:
                        self.names[name] = f"turn {len(self.names) + 1}"
                    yield ("remove " if mask & 0x200 else "prepare ") + self.names[name]
                elif name in ("queues.json", "drafts.json"):
                    yield ("remove " if mask & 0x200 else "save ") + name


def observe(folder, app, env, verify, area, case):
    data = folder / "data"
    shore = folder / "shore"
    for path in (data, shore, folder / "inlet"):
        path.mkdir(mode=0o700)
    if case == "unsaved edit":
        (shore / "wave.txt").write_text("low\n")
    recorder = folder / "axio"
    recorder.write_bytes(f"#!{sys.executable}\n".encode() + Path(__file__).read_bytes())
    recorder.chmod(0o700)
    shutil.copy2(app, folder / app.name)
    clean = dict(env, AXIO_TRACE_AREA=area, AXIO_TRACE_CASE=case, AXIO_DIR=str(data), HOME=str(data),
                 USERPROFILE=str(data), GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    effects = Effects(data)
    try:
        result = subprocess.run([folder / app.name, "--window-trial", shore, "--test-traces"],
                                env=clean, cwd=folder, timeout=55, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        verify(result)
        lines = list(effects.lines())
    finally:
        os.close(effects.fd)
    lines.extend((data / "result").read_text().splitlines())
    for file in sorted(data.glob("desktop/*/*/*.json")):
        doc = json.loads(file.read_bytes())
        if file.name == "queues.json":
            for row in doc["queues"]:
                chat = next(s for s in ("A", "B", "C")
                            if hashlib.sha256(s.encode()).hexdigest() == row["chat"])
                lines.append(f"saved queue {chat}: {[i['text'] for i in row['items']]}")
        if file.name == "drafts.json":
            for key, edit in doc["edits"].items():
                lines.append(f"saved draft {key}: {edit['text']!r}")
    lines.append(f"folders left: {len(list((data / 'runs').iterdir()))}")
    return lines


def compare(area, lines):
    path = Path(__file__).parent.parent / "traces" / (area + ".txt")
    now = "\n".join(lines) + "\n"
    stored = path.read_text() if path.is_file() else ""
    out = os.environ.get("AXIO_TABLES_OUT")
    if out:
        target = Path(out) / path.name
        with target.open("x") as file:
            file.write(now)
    if stored == now:
        if out:
            print(f"Wrote {path.name} for review. Run again without AXIO_TABLES_OUT.")
            return False
        return True
    print(f"traces/{path.name} differs. Change it only if the effects should change.")
    old = stored.splitlines(keepends=True)
    new = now.splitlines(keepends=True)
    for tag, i, j, a, b in SequenceMatcher(None, old, new, autojunk=False).get_opcodes():
        if tag == "equal":
            continue
        section = next((s for s in reversed(new[:a+1]) if s.startswith("[")), "")
        print(f"  line {i+1} {section.rstrip()}")
        for label, rows in (("stored", old[i:j]), ("now   ", new[a:b])):
            for line in rows or ["<absent>"]:
                print(f"    {label}  {line.rstrip()}")
    return False


def run(ctx):
    from voice_trials import app, verify
    root, env = ctx.root, ctx.env
    passed = True
    for area, cases in CASES.items():
        lines = ["Every engine call: HOME = AXIO_DIR = trial data, AXIO_DEV_SCRIPT unset, empty stdin."]
        failed = []
        for case in cases:
            print(f"Tracing {case}", flush=True)
            with tempfile.TemporaryDirectory(dir=root) as folder:
                lines.append(f"[{case}]")
                try:
                    lines.extend(observe(Path(folder), app, env, verify, area, case))
                except (subprocess.SubprocessError, SystemExit) as error:
                    print(f"{case} failed: {error}", flush=True)
                    failed.append(case)
        if failed:
            sys.exit(f"Failed traces in {area}: {', '.join(failed)}")
        passed &= compare(area, lines)
    if not passed:
        sys.exit("Check the stored and observed traces.")
    print("Message traces passed.")


if __name__ == "__main__":
    engine()
