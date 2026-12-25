"""Sign a release's Mac files by hand, then decide whether the release is ready.

`sign` uses the owner's Developer ID and saved notary login, and sends the Mac
files to Apple for approval. `ready` needs neither. It writes the final files
only if every Mac file is signed by the expected team, approved by Apple and
the same program that the release run built and tested. Neither step tags,
uploads to GitHub or publishes.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

import mac_app
import notices
import rehearse
import release

# What Apple puts in every Developer ID Application certificate.
DEVELOPER_ID = ("anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists "
                "and certificate leaf[field.1.2.840.113635.100.6.1.13] exists")
# Signing writes these. Everything else must match the release run's build.
SEALS = {"Contents/CodeResources", "Contents/_CodeSignature/CodeResources"}


def tool(*args):
    return subprocess.run([str(arg) for arg in args], capture_output=True, text=True,
                          encoding="utf-8", errors="replace")


def must(reason, *args):
    done = tool(*args)
    if done.returncode:
        raise ValueError(f"{reason} {(done.stderr or done.stdout).strip()}")
    return done.stdout


def unpacked(folder, sha, work):
    """The Mac archive's axio and the Mac app, once both match their records."""
    for target in (rehearse.MAC, rehearse.DESKTOP):
        rehearse.verify(folder, target, sha)
    work.mkdir()
    axio = rehearse.unpack(folder / rehearse.filename(rehearse.MAC), work / "cli", rehearse.MAC)
    return axio, mac_app.unpack(folder / rehearse.filename(rehearse.DESKTOP), work / "app")


def sign(candidate, signed, sha, identity, profile):
    for target in rehearse.ASSETS:
        rehearse.verify(candidate, target, sha)
    if signed.exists():
        raise ValueError(f"{signed} already exists.")
    code = ("codesign", "--force", "--options", "runtime", "--timestamp", "--sign", identity)
    # Beside the result, so the last step moves it into place whole.
    with tempfile.TemporaryDirectory(prefix=".axio-sign.", dir=signed.parent) as temp:
        work = Path(temp)
        axio, app = unpacked(candidate, sha, work / "built")
        must("Could not sign axio.", *code, "--identifier", "au.umbral.axio", axio)
        shutil.copy2(axio, app / mac_app.ENGINE)
        must("Could not sign the app.", *code, app)
        # One submission covers both, since Apple approves each program in it.
        both = work / "both"
        both.mkdir()
        shutil.copy2(axio, both)
        shutil.copytree(app, both / app.name)
        must("Could not pack the submission.", "ditto", "-c", "-k", both, work / "both.zip")
        answer = tool("xcrun", "notarytool", "submit", work / "both.zip", "--keychain-profile",
                      profile, "--wait", "--output-format", "json")
        try:
            reply = json.loads(answer.stdout)
            status, submission = reply["status"], reply["id"]
        except (ValueError, KeyError):
            raise ValueError(f"Apple gave no answer. {answer.stderr.strip()}") from None
        if answer.returncode or status != "Accepted":
            raise ValueError(f"Apple did not approve the Mac files. It answered {status!r}. "
                             f"xcrun notarytool log {submission} says why.")
        must("Could not attach Apple's approval.", "xcrun", "stapler", "staple", app)
        partial = work / "signed"
        rehearse.package(axio, partial, rehearse.MAC, sha)
        archive = partial / rehearse.filename(rehearse.DESKTOP)
        mac_app.pack(app, archive, rehearse.VERSION, sha)
        rehearse.keep_record(archive, rehearse.DESKTOP, sha)
        partial.rename(signed)


def approved(code, team):
    """Refuse code without this team's signature and Apple's approval."""
    must(f"{code.name} has no valid Developer ID signature from the expected team.",
         "codesign", "--verify", "--strict", "--deep",
         f'-R={DEVELOPER_ID} and certificate leaf[subject.OU] = "{team}"', code)
    must(f"Apple has not approved {code.name}.",
         "codesign", "--verify", "--check-notarization", "-R=notarized", code)
    if code.suffix == ".app":
        must(f"{code.name} does not carry Apple's approval.", "xcrun", "stapler", "validate", code)
        must(f"macOS would refuse {code.name}.", "spctl", "--assess", "--type", "execute", code)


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


def ready(candidate, signed, out, sha, team, changelog):
    if not re.fullmatch(r"[A-Z0-9]{10}", team):
        raise ValueError("Set AXIO_SIGNING_TEAM to the ten characters of the signing team.")
    if out.exists():
        raise ValueError(f"{out} already exists.")
    for target in rehearse.ASSETS:
        rehearse.verify(candidate, target, sha)
    base = f"https://github.com/{rehearse.REPOSITORY}/blob/{sha}"
    text = release.notes(changelog, rehearse.VERSION, base, ready=True)
    with tempfile.TemporaryDirectory(prefix=".axio-ready.", dir=out.parent) as temp:
        work = Path(temp)
        axio, app = unpacked(signed, sha, work / "signed")
        for code in (axio, app, app / mac_app.ENGINE):
            approved(code, team)
        if contents(axio, app) != contents(*unpacked(candidate, sha, work / "built")):
            raise ValueError("The signed Mac files are not the ones the release run built.")
        home = str(Path.home()).encode()
        if any(home in path.read_bytes() for path in (axio, app / mac_app.PROGRAM)):
            raise ValueError("A Mac program names this computer's home folder.")
        rehearse.smoke(signed / rehearse.filename(rehearse.MAC), rehearse.MAC, sha, axio)
        mac_app.check(app, f"axio {rehearse.VERSION} ({sha})")
        final = work / "final"
        final.mkdir()
        for target in rehearse.ASSETS:
            source = signed if target in (rehearse.MAC, rehearse.DESKTOP) else candidate
            for name in (rehearse.filename(target), f"{target}.json"):
                shutil.copy2(source / name, final)
        rehearse.index(final, sha, status="ready")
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
        for folder in folders:
            command.add_argument(folder, type=Path)
    args = parser.parse_args()
    rehearse.check_version()
    git = ("git", "-C", rehearse.ROOT)
    if must("Could not read this checkout.", *git, "status", "--porcelain"):
        raise ValueError("Use a clean checkout of the release commit. "
                         "Keep the downloaded files outside it.")
    sha = must("Could not read this checkout.", *git, "rev-parse", "HEAD").strip()
    if args.action == "sign":
        try:
            names = os.environ["AXIO_SIGNING_IDENTITY"], os.environ["AXIO_NOTARY_PROFILE"]
        except KeyError as missing:
            raise ValueError(f"Set {missing.args[0]} first.") from None
        sign(args.candidate, args.signed, sha, *names)
        print(f"Signed and approved. Check it with: sign.py ready {args.candidate} {args.signed} OUT")
    else:
        ready(args.candidate, args.signed, args.out, sha, os.environ.get("AXIO_SIGNING_TEAM", ""),
              (rehearse.ROOT / "CHANGELOG.md").read_text(encoding="utf-8"))
        print(f"Ready. {args.out} holds the final files and notes for v{rehearse.VERSION}.")


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        raise SystemExit(f"Not ready. {error}")
