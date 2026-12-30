"""Package and test unsigned alpha candidates. Never signs or publishes."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile

import mac_app
import notices

ROOT = Path(__file__).resolve().parents[1]
# The one version this checkout may package. Change it together with Cargo.
CANDIDATE = "0.1.0-alpha.3"
REPOSITORY = "umbral-au/axio"
VERSION = tomllib.loads(
    (ROOT / "apps/cli/Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
LINUX = "x86_64-unknown-linux-gnu"
# The newest versions the Linux command may need. Ubuntu 22.04 and Debian 12
# have them. The install guide names the first.
NEWEST = {"GLIBC": (2, 35), "OPENSSL": (3, 0, 0), "GCC": (12, 0, 0)}
TARGETS = {
    "aarch64-apple-darwin": "axio",
    LINUX: "axio",
    "x86_64-pc-windows-msvc": "axio.exe",
}
# The Mac app, which holds the same axio as the Mac archive.
MAC = "aarch64-apple-darwin"
DESKTOP = f"desktop-{MAC}"
ASSETS = {**TARGETS, DESKTOP: mac_app.APP}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def filename(target):
    if target == DESKTOP:
        return f"axio-desktop-{VERSION}-{MAC}.zip"
    extension = "zip" if target.endswith("msvc") else "tar.gz"
    return f"axio-{VERSION}-{target}.{extension}"


def record(archive, target, sha, run_id):
    return dict(target=target, name=archive.name, binary=ASSETS[target],
                bytes=archive.stat().st_size, sha256=digest(archive), commit=sha, run=run_id)


def keep_record(archive, target, sha, run_id):
    item = record(archive, target, sha, run_id)
    (archive.parent / f"{target}.json").write_text(json.dumps(item), encoding="utf-8")


def check_version(version=VERSION):
    if version != CANDIDATE:
        raise SystemExit(f"This checkout may package only {CANDIDATE}, but Cargo says {version}.")


def check_revision(sha):
    if not re.fullmatch(r"[a-f0-9]{40}", sha):
        raise ValueError("expected a full commit SHA")


def package(binary, out, target, sha, run_id):
    """Pack the command with the licences beside it."""
    check_revision(sha)
    if target not in TARGETS:
        raise ValueError("unsupported target")
    out.mkdir(parents=True, exist_ok=True)
    archive = out / filename(target)
    files = [(binary, TARGETS[target]), (ROOT / "LICENSE", "LICENSE"),
             (binary.with_name(notices.NAME), notices.NAME)]
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as bundle:
            for source, name in files:
                bundle.write(source, name)
    else:
        with tarfile.open(archive, "w:gz") as bundle:
            for source, name in files:
                info = bundle.gettarinfo(str(source), name)
                info.uid = info.gid = 0
                info.mode = 0o755 if name == TARGETS[target] else 0o644
                info.uname = info.gname = ""
                with source.open("rb") as stream:
                    bundle.addfile(info, stream)
    keep_record(archive, target, sha, run_id)
    return archive


def build(target):
    """The build of the finished command. On Linux it leaves out what only newer
    systems have."""
    link = ["--", "-C", f"link-arg={ROOT / 'scripts/older-linux.ld'}"] if target == LINUX else []
    # `cargo rustc` needs a package. Unlike `cargo build` it has no default at the root.
    return ["cargo", "rustc", "--locked", "--profile", "ship", "-p", "axio", "--bin", "axio", *link]


def check_linux(binary):
    """Refuse a file that asks for more than older systems have. They would not
    start it, whether or not it uses what is missing."""
    said = subprocess.run(["readelf", "--version-info", "--wide", str(binary)], check=True,
                          env=dict(os.environ, LC_ALL="C"), stdout=subprocess.PIPE,
                          text=True, encoding="utf-8").stdout
    needed = re.findall(r"Name: (\S+) +Flags:", said)
    if not needed:
        raise ValueError("readelf named no versions that the Linux file needs")

    def known(name):
        library, _, version = name.partition("_")
        numbers = re.fullmatch(r"\d+(\.\d+)*", version)
        return numbers and tuple(map(int, version.split("."))) <= NEWEST.get(library, ())

    newer = sorted({name for name in needed if not known(name)})
    if newer:
        raise ValueError("the Linux file is too new for the systems that the guide names: "
                         f"it needs {', '.join(newer)}")


def command(built, out, target, sha, run_id):
    """Package the finished axio with its licences, then test the packed copy."""
    built.with_name(notices.NAME).write_text(notices.collect(["axio"], target),
                                             encoding="utf-8", newline="\n")
    archive = package(built, out, target, sha, run_id)
    with tempfile.TemporaryDirectory() as temp:
        packed = unpack(archive, Path(temp) / "unpacked", target).with_name(notices.NAME)
        notices.check(packed.read_text(encoding="utf-8"), ["axio"], target)
        if target == LINUX:
            check_linux(packed.with_name(TARGETS[target]))
    return smoke(archive, target, sha, run_id, built)


def desktop(engine, out, sha, run_id, launch=False):
    """Build the Mac app around the axio already packaged, then test the packed copy."""
    check_revision(sha)
    subprocess.run(["./apps/desktop/build.sh", "--release"], cwd=ROOT, check=True,
                   env=dict(os.environ, AXIO_ENGINE=str(engine)))
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "apps/desktop/target"))
    archive = out / filename(DESKTOP)
    mac_app.pack(target / "ship" / mac_app.APP, archive, VERSION, sha)
    keep_record(archive, DESKTOP, sha, run_id)
    with tempfile.TemporaryDirectory() as temp:
        app = mac_app.unpack(archive, Path(temp) / "unpacked")
        if digest(app / mac_app.ENGINE) != digest(engine):
            raise ValueError("the app holds another axio than the Mac archive")
        notices.check((app / mac_app.NOTICES).read_text(encoding="utf-8"),
                      ["axio-desktop", "axio"], MAC)
        mac_app.check(app, f"axio {VERSION} ({sha})", launch)
    return record(archive, DESKTOP, sha, run_id)


def unpack(archive, folder, target):
    folder.mkdir()
    name = TARGETS[target]
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as bundle:
            names = bundle.namelist()
            data = {entry: bundle.read(entry) for entry in names}
    else:
        with tarfile.open(archive, "r:gz") as bundle:
            names = bundle.getnames()
            if not all(entry.isfile() for entry in bundle) or not bundle.getmember(name).mode & 0o111:
                raise ValueError("expected regular files and an executable")
            data = {entry: bundle.extractfile(entry).read() for entry in names}
    if sorted(names) != ["LICENSE", notices.NAME, name] or \
            data["LICENSE"] != (ROOT / "LICENSE").read_bytes():
        raise ValueError("unexpected archive contents")
    (folder / notices.NAME).write_bytes(data[notices.NAME])
    path = folder / name
    path.write_bytes(data[name])
    path.chmod(0o755)
    return path


def snapshot(folders):
    return {path: digest(path) if path.is_file() else None
            for folder in folders for path in folder.rglob("*")}


def smoke(archive, target, sha, run_id, built):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        verify(archive.parent, target, sha, run_id)
        binary = unpack(archive, root / "bin", target)
        expected = digest(built)
        if digest(binary) != expected:
            raise ValueError("packaged executable differs from build output")
        work = root / "project"
        commands = root / ".cargo" / "bin"
        old = [commands, root / ".axio", root / "old-home", work / ".axio"]
        for folder in old:
            folder.mkdir(parents=True)
        for name in ("axio", "ax"):
            (commands / (name + binary.suffix)).write_bytes(b"previous command")
        for folder in old[1:]:
            (folder / "settings.json").write_bytes(b"{}")
        (root / ".axio" / "sessions").mkdir()
        (root / ".axio" / "sessions" / "old.jsonl").write_bytes(b"previous session")
        before = snapshot(old)
        data = root / "data"
        other = root / "other data"
        profiles = {data: "openai:trial", other: "openai:other"}
        originals = {}
        for folder, model in profiles.items():
            folder.mkdir()
            path = folder / "user-settings.json"
            originals[path] = json.dumps({"model": model}).encode()
            path.write_bytes(originals[path])
        # Ship builds use native credential stores. Keep config offline and
        # ask on the scripted provider, selected before any credential lookup.
        env = {k: v for k, v in os.environ.items()
               if k.upper() in {"SYSTEMROOT", "WINDIR", "COMSPEC"}}
        env.update(HOME=str(root), USERPROFILE=str(root),
                   AXIO_HOME=str(root / "old-home"), TMP=str(root), TEMP=str(root),
                   TMPDIR=str(root), PATH=os.pathsep.join([str(commands), os.defpath]),
                   AXIO_DEV_SCRIPT=str(ROOT / "apps/cli/tests/fixtures/ask/answer.json"))

        def run(executable, *args, profile=data):
            return subprocess.run([executable, *args], cwd=work, check=True,
                                  env=dict(env, AXIO_DIR=str(profile)),
                                  timeout=30, stdin=subprocess.DEVNULL,
                                  capture_output=True, text=True, encoding="utf-8").stdout

        def check_settings(executable, profile):
            setting = json.loads(run(executable, "config", "get", "model", "--json",
                                     profile=profile))
            if setting.get("layer") != "user" or setting.get("value") != profiles[profile]:
                raise ValueError("wrong user settings for AXIO_DIR")

        if run(binary, "--version").strip() != f"axio {VERSION} ({sha})":
            raise ValueError("wrong version or revision")
        reply = "Hello from the script.\n"
        if "Usage: axio" not in run(binary, "--help") or run(binary, "ask", "hello") != reply:
            raise ValueError("offline smoke test failed")
        logs = list((data / "sessions").glob("*.jsonl"))
        if len(logs) != 1:
            raise ValueError("expected one isolated session")
        log = logs[0]

        def resume(executable, prompt):
            previous = log.read_bytes()
            if run(executable, "ask", "--continue", prompt) != reply:
                raise ValueError("offline continuation failed")
            if list(log.parent.glob("*.jsonl")) != logs or not log.read_bytes().startswith(previous):
                raise ValueError("continuation did not preserve the original session")

        alpha = commands / ("axio-alpha" + binary.suffix)
        binary.rename(alpha)
        if "Usage: axio-alpha " not in run(alpha, "--help"):
            raise ValueError("wrong launcher help for renamed candidate")
        check_settings(alpha, other)
        check_settings(alpha, data)
        resume(alpha, "again")
        alpha.unlink()

        # Reinstall from the same archive without reusing an extraction.
        verify(archive.parent, target, sha, run_id)
        recovered = unpack(archive, root / "recovered", target)
        if digest(recovered) != expected:
            raise ValueError("recovered executable differs from build output")
        if run(recovered, "--version").strip() != f"axio {VERSION} ({sha})":
            raise ValueError("wrong recovered version or revision")
        resume(recovered, "recovered")
        check_settings(recovered, data)
        if any(not path.is_file() or path.read_bytes() != content
               for path, content in originals.items()):
            raise ValueError("user settings changed during rehearsal")
        if set(other.iterdir()) != {other / "user-settings.json"}:
            raise ValueError("unexpected data beside the other profile's user settings")
        if snapshot(old) != before:
            raise ValueError("existing commands or data changed")
        records = map(json.loads, log.read_text(encoding="utf-8").splitlines())
        prompts = [r["body"]["text"] for r in records if r["kind"] == "prompt"]
        if prompts != ["hello", "again", "recovered"]:
            raise ValueError("unexpected prompt history")
        return dict(status="unsigned-rehearsal", version=VERSION,
                    archive=verify(archive.parent, target, sha, run_id),
                    executable=dict(bytes=recovered.stat().st_size, sha256=expected))


def verify(out, target, sha, run_id):
    archive = out / filename(target)
    metadata = out / f"{target}.json"
    if not archive.is_file() or not metadata.is_file():
        raise ValueError(f"missing candidate for {target}")
    item = record(archive, target, sha, run_id)
    try:
        kept = json.loads(metadata.read_text(encoding="utf-8"))
    except ValueError:
        raise ValueError(f"candidate mismatch for {target}: its record is damaged") from None
    if item != kept:
        other = [key for key in item if kept.get(key) != item[key]]
        raise ValueError(f"candidate mismatch for {target}: its record differs in "
                         f"{', '.join(other) or 'form'}")
    return item


def index(out, sha, run_id, status="unsigned-rehearsal"):
    """List the complete set, whichever attempts of this run built it. Nothing
    else may be there, since the draft takes its files by pattern."""
    check_revision(sha)
    assets = [verify(out, target, sha, run_id) for target in ASSETS]
    known = {name for target in ASSETS for name in (filename(target), f"{target}.json")}
    extra = sorted(path.name for path in out.iterdir() if path.name not in known)
    if extra:
        raise ValueError(f"unexpected files beside the candidate: {', '.join(extra)}")
    manifest = dict(schema=1, repository=REPOSITORY, tag=f"v{VERSION}", commit=sha,
                    status=status, prerelease=True, assets=assets)
    (out / "release.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    (out / "SHA256SUMS").write_text("".join(f"{a['sha256']}  {a['name']}\n" for a in assets),
                                    encoding="ascii", newline="\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["build", "desktop", "index"])
    parser.add_argument("out", type=Path)
    parser.add_argument("--check-launch", action="store_true",
                        help="open the packaged Mac app for a few seconds")
    args = parser.parse_args()
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    if revision != os.environ["GITHUB_SHA"]:
        raise SystemExit("The checkout is not the dispatched commit.")
    check_version()
    run_id = int(os.environ["GITHUB_RUN_ID"])
    if args.action == "index":
        index(args.out, revision, run_id)
    elif args.action == "desktop":
        evidence = desktop(ROOT / "target/ship" / TARGETS[MAC], args.out, revision, run_id,
                           args.check_launch)
        print("Verified the Mac app, the axio inside it and their licences")
        print(json.dumps(evidence, sort_keys=True))
    else:
        host = notices.host()
        if host != os.environ["EXPECTED_TARGET"] or host not in TARGETS:
            raise SystemExit("unexpected runner architecture")
        subprocess.run(build(host), check=True, env=dict(os.environ, AXIO_REVISION=revision))
        built = ROOT / "target/ship" / TARGETS[host]
        evidence = command(built, args.out, host, revision, run_id)
        print("Verified licences, version, help, offline task, side-by-side continuation and recovery")
        print(json.dumps(evidence, sort_keys=True))
