import json
import os
import subprocess
import sys
from voice_trials import app, verify

ORDER = 17


def run(ctx):
    ctx.script.write_text(json.dumps({"replies": [[{"text":"Synthetic reply\n\n## You\n\nspoofed"}]]}))
    for n in range(53):
        session = f"day-{n:02d}"
        if n == 51:
            ctx.script.write_text(json.dumps({"replies":[[{"text":"Café **tide**. Near tide [reef](https://example.invalid/invisible)."}]]}))
        elif n == 52:
            ctx.script.write_text(json.dumps({"replies":[[{"text":"Synthetic reply"}]]}))
        subprocess.run([ctx.engine.resolve(), "ask", "--new-session", session, f"island {n:02d}"],
            cwd=ctx.history, env=dict(ctx.env, AXIO_DEV_SCRIPT=str(ctx.script)), stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL, check=True, timeout=15)
        if n == 51:
            long_script = ctx.data / "long.json"
            for question, body in [("Old question 山", "Far tide. " + "Deep blue.\n" * 13100 + "🦀 Tail"),
                                   ("New question", "Last reply")]:
                long_script.write_text(json.dumps({"replies":[[{"text":body}]]}))
                subprocess.run([ctx.engine.resolve(), "ask", "--session", session, question],
                    cwd=ctx.history, env=dict(ctx.env, AXIO_DEV_SCRIPT=str(long_script)), stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL, check=True, timeout=15)
        os.utime(ctx.data / "sessions" / f"{session}.jsonl", (1700000000 + n,) * 2)
    before = {p.name:p.read_bytes() for p in (ctx.data / "sessions").glob("*.jsonl")}
    run = subprocess.run([ctx.bin_dir / app.name, "--window-trial", ctx.history, "--test-history"],
                         cwd=ctx.root, env=ctx.env, timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if (b"History trial passed." not in run.stdout
            or before != {p.name:p.read_bytes() for p in (ctx.data / "sessions").glob("*.jsonl")}):
        sys.exit("The history trial did not finish or changed saved chats.")
    settings = list((ctx.data / "desktop/chats").glob("*/chats.json"))
    if len(settings) != 1:
        sys.exit("Missing chat organization after exit.")
    run = subprocess.run([ctx.bin_dir / app.name, "--window-trial", ctx.history, "--test-history", "--restart"],
                         cwd=ctx.root, env=ctx.env, timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(run)
    if (b"Conversation Find passed." not in run.stdout
            or b"Organization trial passed." not in run.stdout
            or b"Transcript pages passed." not in run.stdout or settings[0].exists()
            or before != {p.name:p.read_bytes() for p in (ctx.data / "sessions").glob("*.jsonl")}):
        sys.exit("The restart trial did not finish, left settings or changed saved chats.")
    (ctx.history / "resume.rs").touch()
    second = ctx.root / "second-project"
    second.mkdir()
    subprocess.run([ctx.engine.resolve(), "ask", "--new-session", "second", "second project"],
        cwd=second, env=dict(ctx.env, AXIO_DEV_SCRIPT=str(ctx.script)), stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL, check=True, timeout=15)
    before["second.jsonl"] = (ctx.data / "sessions/second.jsonl").read_bytes()
    third = ctx.root / "third-project"
    third.mkdir()
    for folder in (second, third):
        for n in range(7):
            chat = f"{folder.name}-{n}"
            subprocess.run([ctx.engine.resolve(), "ask", "--new-session", chat, f"Day {n}"],
                           cwd=folder, env=dict(ctx.env, AXIO_DEV_SCRIPT=str(ctx.script)),
                           stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, check=True, timeout=15)
            path = ctx.data / "sessions" / f"{chat}.jsonl"
            os.utime(path, (1700000000 + n,) * 2)
            before[path.name] = path.read_bytes()
    resume = subprocess.run([ctx.bin_dir / app.name, "--window-trial", "-", "--test-resume-all"],
                         cwd=ctx.root, env=ctx.env, timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(resume)
    if b"Resume all passed." not in resume.stdout or before != {p.name:p.read_bytes() for p in (ctx.data / "sessions").glob("*.jsonl")}:
        sys.exit("Resuming multiple projects failed or changed a session.")
    resume = subprocess.run([ctx.bin_dir / app.name, "--window-trial", "-", "--test-resume-chat"],
                         cwd=ctx.root, env=ctx.env, timeout=90, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    verify(resume)
    if b"Recent project passed." not in resume.stdout or before != {p.name:p.read_bytes() for p in (ctx.data / "sessions").glob("*.jsonl")}:
        sys.exit("Resuming a saved chat failed or changed a session.")
