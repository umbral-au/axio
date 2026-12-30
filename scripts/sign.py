"""Sign a release's Mac files by hand, then decide whether the release is ready.

Both steps ask GitHub whether the release run built exactly these files.
`sign` uses the owner's Developer ID and saved notary login, and sends the Mac
files to Apple for approval. `ready` needs neither. It writes the final files
only if every Mac file is signed by the expected team, approved by Apple and
the same program that the release run built and tested. Neither step tags,
uploads to GitHub or publishes.
"""
import sys

if sys.version_info < (3, 11):
    raise SystemExit("Signing needs Python 3.11 or later, and this is "
                     f"{'.'.join(map(str, sys.version_info[:3]))}. Run it with a newer python3.")

import argparse
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tempfile
import time

import mac_app
import notices
import rehearse
import release

# What Apple puts in every Developer ID Application certificate.
DEVELOPER_ID = ("anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists "
                "and certificate leaf[field.1.2.840.113635.100.6.1.13] exists")
# Signing writes these. Everything else must match the release run's build.
TICKET = "Contents/CodeResources"
SEALS = {TICKET, "Contents/_CodeSignature/CodeResources"}
# The hardened runtime keeps the microphone from an app without this. Only the
# app asks for it, so the commands that `axio` runs get nothing from Axio.
ENTITLEMENTS = rehearse.ROOT / "apps/desktop/Release.entitlements"
# Apple's approval can take a while to reach the server that hands it out.
TRIES, PAUSE = 5, 30


def tool(*args):
    try:
        return subprocess.run([str(arg) for arg in args], capture_output=True, text=True,
                              encoding="utf-8", errors="replace")
    except FileNotFoundError:
        return subprocess.CompletedProcess(args, 127, "", f"{args[0]} is not installed.")


def must(reason, *args):
    done = tool(*args)
    if done.returncode:
        raise ValueError(f"{reason} {(done.stderr or done.stdout).strip()}")
    return done.stdout


def released(candidate, sha, run):
    """Refuse files unless GitHub says that the release workflow built them from
    main at this commit. Their own records come with the download, so those
    can't show where it came from."""
    for target in rehearse.ASSETS:
        rehearse.verify(candidate, target, sha, run)

    def github(*args):
        return must("GitHub did not say what the release run built.", "gh", *args)

    path = f"repos/{rehearse.REPOSITORY}/actions/runs/{run}"
    about = json.loads(github("api", path))
    wanted = dict(path=".github/workflows/release.yml", event="workflow_dispatch",
                  head_branch="main", head_sha=sha, status="completed", conclusion="success")
    jobs = json.loads(github(
        "api", f"{path}/attempts/{about.get('run_attempt')}/jobs?per_page=100"))["jobs"]
    done = {job["name"]: job["id"] for job in jobs if job["conclusion"] == "success"}
    builds = {target: done[name] for target in rehearse.TARGETS for name in done
              if name.startswith("build (") and name.endswith(f", {target})")}
    if any(about.get(key) != value for key, value in wanted.items()) or \
            about["repository"]["full_name"] != rehearse.REPOSITORY or \
            not {"preflight", "release"} <= set(done) or set(builds) != set(rehearse.TARGETS):
        raise ValueError(f"Run {run} is not a successful release run of {sha} on main.")
    logs = {target: github("run", "view", "--repo", rehearse.REPOSITORY, "--job", job, "--log")
            for target, job in builds.items()}
    for target in rehearse.ASSETS:
        ours = rehearse.verify(candidate, target, sha, run)
        log = logs[rehearse.MAC if target == rehearse.DESKTOP else target]
        built = [item for item in records(log) if item.get("name") == ours["name"]]
        if not built or any(item != ours for item in built):
            raise ValueError(f"{ours['name']} is not the file that run {run} built.")


def records(log):
    """The build records that packaging printed, one to a line."""
    for line in log.splitlines():
        try:
            item = json.loads(line[line.index("{"):])
        except ValueError:
            continue
        yield item.get("archive", item)


def unpacked(folder, sha, run, work):
    """The Mac archive's axio and the Mac app, once both match their records."""
    for target in (rehearse.MAC, rehearse.DESKTOP):
        rehearse.verify(folder, target, sha, run)
    work.mkdir()
    axio = rehearse.unpack(folder / rehearse.filename(rehearse.MAC), work / "cli", rehearse.MAC)
    return axio, mac_app.unpack(folder / rehearse.filename(rehearse.DESKTOP), work / "app")


def seal(candidate, sha, run, identity, work):
    """Sign both Mac files and pack them for Apple."""
    code = ("codesign", "--force", "--options", "runtime", "--timestamp", "--sign", identity)
    axio, app = unpacked(candidate, sha, run, work / "built")
    must("Could not sign axio.", *code, "--identifier", "au.umbral.axio", axio)
    shutil.copy2(axio, app / mac_app.ENGINE)
    must("Could not sign the app.", *code, "--entitlements", ENTITLEMENTS, app)
    # One submission covers both, since Apple approves each program in it.
    both = work / "both"
    both.mkdir()
    shutil.copy2(axio, both)
    shutil.copytree(app, both / app.name)
    must("Could not pack the submission.", "ditto", "-c", "-k", both, work / "both.zip")
    shutil.rmtree(both)


def sealed(candidate, sha, run, work):
    """What must be unchanged when signing goes on after a failure."""
    files = [work / "both.zip", *(work / "built").rglob("*")]
    return dict(candidate=[rehearse.verify(candidate, target, sha, run)
                           for target in rehearse.ASSETS],
                files={path.relative_to(work).as_posix(): rehearse.digest(path)
                       for path in files if path.is_file() and not path.as_posix().endswith(
                           f"{mac_app.APP}/{TICKET}")})


def sign(run, candidate, signed, sha, identity, profile):
    released(candidate, sha, run)
    if signed.exists():
        raise ValueError(f"{signed} already exists.")
    # Beside the result, so the last step moves it into place whole. It stays
    # after a failure, since Apple may already have these very files.
    work = signed.with_name(f"{signed.name}-unfinished")
    note = work / "state.json"
    if work.exists():
        try:
            state = json.loads(note.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            state = {}
        if "submission" not in state or state.get("sealed") != sealed(candidate, sha, run, work):
            raise ValueError(f"{work} holds other files, or they changed. Delete it to sign again.")
    else:
        with tempfile.TemporaryDirectory(prefix=".axio-sign.", dir=signed.parent) as temp:
            fresh = Path(temp) / "work"
            fresh.mkdir()
            seal(candidate, sha, run, identity, fresh)
            state = dict(sealed=sealed(candidate, sha, run, fresh), submission=None)
            (fresh / note.name).write_text(json.dumps(state), encoding="utf-8")
            fresh.rename(work)
    again = f"The signed files are kept in {work}. Run the same command again to go on."

    def notary(*args):
        answer = tool("xcrun", "notarytool", *args, "--keychain-profile", profile,
                      "--output-format", "json")
        try:
            return json.loads(answer.stdout), answer.stderr.strip()
        except ValueError:
            return {}, answer.stderr.strip()

    if not state["submission"]:
        reply, trouble = notary("submit", work / "both.zip")
        if not reply.get("id"):
            raise ValueError(f"Apple gave no submission number. {trouble} {again}")
        state["submission"] = reply["id"]
        note.write_text(json.dumps(state), encoding="utf-8")
    submission = state["submission"]
    print(f"Apple has the Mac files as submission {submission}. Waiting for its answer.")
    reply, trouble = notary("wait", submission)
    status = reply.get("status")
    if status in ("Invalid", "Rejected"):
        raise ValueError(f"Apple did not approve the Mac files. It answered {status!r}. "
                         f"xcrun notarytool log {submission} says why. "
                         f"Delete {work} before you sign again.")
    if status != "Accepted":
        raise ValueError(f"Apple gave no answer about submission {submission}. {trouble} {again}")
    axio = work / "built/cli" / rehearse.TARGETS[rehearse.MAC]
    app = work / "built/app" / mac_app.NAME / mac_app.APP
    for left in reversed(range(TRIES)):
        done = tool("xcrun", "stapler", "staple", app)
        if not done.returncode:
            break
        if not left:
            raise ValueError("Apple approved the files, but the approval could not be attached. "
                             f"{(done.stderr or done.stdout).strip()} {again}")
        time.sleep(PAUSE)
    partial = work / "signed"
    rehearse.package(axio, partial, rehearse.MAC, sha, run)
    archive = partial / rehearse.filename(rehearse.DESKTOP)
    mac_app.pack(app, archive, rehearse.VERSION, sha)
    rehearse.keep_record(archive, rehearse.DESKTOP, sha, run)
    partial.rename(signed)
    shutil.rmtree(work)


def permissions(code):
    text = must(f"Could not read what {code.name} may do.",
                "codesign", "--display", "--entitlements", "-", "--xml", code)
    return plistlib.loads(text.encode()) if text.strip() else {}


def approved(code, team):
    """Refuse code without this team's signature and Apple's approval, or with
    other permissions than Axio signs it with."""
    must(f"{code.name} has no valid Developer ID signature from the expected team.",
         "codesign", "--verify", "--strict", "--deep",
         f'-R={DEVELOPER_ID} and certificate leaf[subject.OU] = "{team}"', code)
    must(f"Apple has not approved {code.name}.",
         "codesign", "--verify", "--check-notarization", "-R=notarized", code)
    if code.suffix == ".app":
        must(f"{code.name} does not carry Apple's approval.", "xcrun", "stapler", "validate", code)
        must(f"macOS would refuse {code.name}.", "spctl", "--assess", "--type", "execute", code)
    wanted = plistlib.loads(ENTITLEMENTS.read_bytes()) if code.suffix == ".app" else {}
    if permissions(code) != wanted:
        raise ValueError(f"{code.name} was signed with other permissions. Sign it again.")


def bare(program):
    """The program's digest without its signature. A throwaway local signature
    first gives both copies the same space for one."""
    with tempfile.TemporaryDirectory(prefix="axio-bare.") as temp:
        copy = Path(temp) / "program"
        shutil.copy2(program, copy)
        must("Could not read a signature.", "codesign", "--force", "--sign", "-",
             "--timestamp=none", copy)
        must("Could not read a signature.", "codesign", "--remove-signature", copy)
        return rehearse.digest(copy)


def contents(axio, app):
    found = {"axio": bare(axio), notices.NAME: rehearse.digest(axio.with_name(notices.NAME))}
    for path in app.rglob("*"):
        name = path.relative_to(app).as_posix()
        if path.is_file() and name not in SEALS:
            program = name in (mac_app.PROGRAM, mac_app.ENGINE)
            found[name] = bare(path) if program else rehearse.digest(path)
    return found


def ready(run, candidate, signed, out, sha, team, changelog):
    if not re.fullmatch(r"[A-Z0-9]{10}", team):
        raise ValueError("Set AXIO_SIGNING_TEAM to the ten characters of the signing team.")
    if out.exists():
        raise ValueError(f"{out} already exists.")
    released(candidate, sha, run)
    base = f"https://github.com/{rehearse.REPOSITORY}/blob/{sha}"
    text = release.notes(changelog, rehearse.VERSION, base, ready=True)
    with tempfile.TemporaryDirectory(prefix=".axio-ready.", dir=out.parent) as temp:
        work = Path(temp)
        axio, app = unpacked(signed, sha, run, work / "signed")
        for code in (axio, app, app / mac_app.ENGINE):
            approved(code, team)
        if contents(axio, app) != contents(*unpacked(candidate, sha, run, work / "built")):
            raise ValueError("The signed Mac files are not the ones the release run built.")
        home = str(Path.home()).encode()
        if any(home in path.read_bytes() for path in (axio, app / mac_app.PROGRAM)):
            raise ValueError("A Mac program names this computer's home folder.")
        rehearse.smoke(signed / rehearse.filename(rehearse.MAC), rehearse.MAC, sha, run, axio)
        mac_app.check(app, f"axio {rehearse.VERSION} ({sha})")
        final = work / "final"
        final.mkdir()
        for target in rehearse.ASSETS:
            source = signed if target in (rehearse.MAC, rehearse.DESKTOP) else candidate
            for name in (rehearse.filename(target), f"{target}.json"):
                shutil.copy2(source / name, final)
        rehearse.index(final, sha, run, status="ready")
        for target in rehearse.ASSETS:
            (final / f"{target}.json").unlink()
        (final / "notes.md").write_text(text, encoding="utf-8")
        final.rename(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    actions = parser.add_subparsers(dest="action", required=True)
    for action, folders in (("sign", ("candidate", "signed")),
                            ("ready", ("candidate", "signed", "out"))):
        command = actions.add_parser(action)
        command.add_argument("run", type=int, help="the release run's number on GitHub")
        for folder in folders:
            command.add_argument(folder, type=Path)
    args = parser.parse_args()
    rehearse.check_version()
    git = ("git", "-C", rehearse.ROOT)
    if must("Could not read this checkout.", *git, "status", "--porcelain",
            "--untracked-files=all"):
        raise ValueError("Use a clean checkout of the release commit. "
                         "Keep the downloaded files outside it.")
    sha = must("Could not read this checkout.", *git, "rev-parse", "HEAD").strip()
    if args.action == "sign":
        try:
            names = os.environ["AXIO_SIGNING_IDENTITY"], os.environ["AXIO_NOTARY_PROFILE"]
        except KeyError as missing:
            raise ValueError(f"Set {missing.args[0]} first.") from None
        sign(args.run, args.candidate, args.signed, sha, *names)
        print("Signed and approved. Check it with: "
              f"sign.py ready {args.run} {args.candidate} {args.signed} OUT")
    else:
        ready(args.run, args.candidate, args.signed, args.out, sha,
              os.environ.get("AXIO_SIGNING_TEAM", ""),
              (rehearse.ROOT / "CHANGELOG.md").read_text(encoding="utf-8"))
        print(f"Ready. {args.out} holds the final files and notes for v{rehearse.VERSION}.")


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        raise SystemExit(f"Not ready. {error}")
