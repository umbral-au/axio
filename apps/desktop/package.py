"""Package a development build of the desktop app to unpack and open.

package.sh builds the app and calls this file. It copies finished programs
and never builds, signs, installs or uploads anything.
"""
import argparse
import contextlib
import hashlib
import io
import os
from pathlib import Path
import platform
import signal
import stat
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile

DESKTOP = Path(__file__).resolve().parent
FOLDER = "Axio-dev"
SYSTEMS = {"Darwin": "macos", "Linux": "linux", "Windows": "windows"}
APPS = {"macos": "Axio.app/Contents/MacOS/Axio", "linux": "app/axio-desktop",
        "windows": "app/axio-desktop.exe"}
HELPERS = {"macos": "Axio.app/Contents/Helpers/axio", "linux": "app/axio",
           "windows": "app/axio.exe"}
ASKED = "asked-for-path"
# src/first_window.rs has the same two texts.
ASK = "--report-first-window"
REPORT = "Axio drew its first window."
STARTS = {"macos": APPS["macos"], "linux": "Axio", "windows": "Axio.cmd"}

LINUX_LAUNCHER = """#!/bin/sh
# Follow links so a shortcut to this file still finds the app.
exec "$(dirname "$(readlink -f "$0")")/app/axio-desktop" "$@"
"""
# This development build is a console program, so its messages need a window.
WINDOWS_LAUNCHER = r"""@echo off
title Axio development messages
echo Axio is running. Closing this window also closes Axio.
"%~dp0app\axio-desktop.exe" %*
set "code=%errorlevel%"
if "%code%"=="0" exit /b 0
echo Axio stopped with code %code%. Any messages above explain why.
pause
exit /b %code%
"""
# What the launcher itself says.
LAUNCHER = [line.removeprefix("echo ") for line in WINDOWS_LAUNCHER.splitlines()
            if line.startswith("echo ") and "%" not in line]

OPEN = {
    "macos": "Move this folder where you want to keep it, then open Axio.app.\n"
             "Keep Nocturne beside Axio.app to use Try Nocturne.\n"
             "The app has a local signature only. Other Macs may refuse to open it.",
    "linux": "Move this folder where you want to keep it, then run Axio.\n"
             "You need X11 or Wayland and a Vulkan driver. Build on a system no newer\n"
             "than the one you use, since the programs need its system libraries.",
    "windows": "Extract the whole folder where you want to keep it, then open Axio.cmd.\n"
               "A second window shows messages. Closing it also closes Axio.\n"
               "The programs are unsigned, so Windows may ask before opening them.",
}


def notes(system, commit, voice, modified):
    text = f"""Axio Desktop development build

{OPEN[system]}

The matching axio command is inside. Axio Desktop uses that copy and leaves
any installed axio command alone. To remove this build, delete the folder.
Settings and chats stay in Axio's usual data folder.

This is an unoptimized debug build for your own testing. Its programs can
contain folder names from the computer that built them, so do not publish it.
"""
    if voice:
        text += ("\nThis build includes the trial of local conversations. "
                 "No speech programs or models are included.\n")
    return text + f"\nCommit: {commit}{' with local changes' if modified else ''}\n"


def contents(build, system, commit, voice=False, modified=False):
    """Each packaged path with its bytes and mode."""
    debug = build / "debug"
    found = {}

    def add(name, source, mode):
        if source.is_symlink():
            raise SystemExit(f"Expected a file but found a link: {source}")
        if not source.is_file():
            raise SystemExit(f"Missing {source}. Run package.sh to build it.")
        found[name] = (source.read_bytes(), mode)

    if system == "macos":
        bundle = debug / "Axio.app"
        for path in sorted(bundle.rglob("*")):
            if path.is_symlink() or not path.is_dir():
                add(f"Axio.app/{path.relative_to(bundle).as_posix()}", path, 0o644)
        beside = ""
    else:
        beside = "app/"
        if system == "linux":
            found["Axio"] = (LINUX_LAUNCHER.encode(), 0o755)
        else:
            found["Axio.cmd"] = (WINDOWS_LAUNCHER.replace("\n", "\r\n").encode(), 0o644)
    for name in (APPS[system], HELPERS[system]):
        # Drop the added top folder to find the program in the build output.
        add(name, debug / name[len(beside):], 0o755)
    # Take the sample from the checkout. The copy beside the build is the
    # developer's to edit and may hold private work.
    for path in sorted((DESKTOP / "Nocturne").iterdir()):
        if not path.name.startswith("."):
            add(f"{beside}Nocturne/{path.name}", path, 0o644)
    add("LICENSE", DESKTOP.parents[1] / "LICENSE", 0o644)
    # The app contains this list, and its licence asks for the notice beside it.
    add("Spelling list.txt", DESKTOP / "dictation/src/text/spelling.txt", 0o644)
    add("Speech licences.txt", DESKTOP / "dictation/licences.txt", 0o644)
    found["README.txt"] = (notes(system, commit, voice, modified).encode(), 0o644)
    return {f"{FOLDER}/{name}": item for name, item in found.items()}


def write(archive, files):
    if archive.name.endswith(".zip"):
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as bundle:
            for name, (data, mode) in files.items():
                info = zipfile.ZipInfo(name, time.localtime()[:6])
                info.compress_type = zipfile.ZIP_DEFLATED
                info.create_system = 3  # Unix, so unpacking keeps the modes.
                info.external_attr = (stat.S_IFREG | mode) << 16
                bundle.writestr(info, data)
    else:
        with tarfile.open(archive, "w:gz") as bundle:
            for name, (data, mode) in files.items():
                info = tarfile.TarInfo(name)
                info.size, info.mode, info.mtime = len(data), mode, int(time.time())
                bundle.addfile(info, io.BytesIO(data))


def unpack(archive, folder):
    """Unpack as the platform's own tools do."""
    folder.mkdir()
    if not archive.name.endswith(".zip"):
        safe = {"filter": "data"} if hasattr(tarfile, "data_filter") else {}
        with tarfile.open(archive) as bundle:
            bundle.extractall(folder, **safe)
    elif sys.platform == "darwin":
        subprocess.run(["/usr/bin/ditto", "-x", "-k", str(archive), str(folder)], check=True)
    else:
        with zipfile.ZipFile(archive) as bundle:
            for entry in bundle.infolist():
                path = Path(bundle.extract(entry, folder))
                # Python's ZIP extractor drops Unix modes. Restore only the
                # execution bits recorded for regular files on Unix hosts.
                mode = entry.external_attr >> 16
                if os.name == "posix" and entry.create_system == 3 and stat.S_ISREG(mode):
                    path.chmod(path.stat().st_mode | (mode & 0o111))


def digests(files):
    return {name: hashlib.sha256(data).hexdigest() for name, data in files}


def verify(archive, build, system, commit, **options):
    """Unpack the archive and compare every file with the build."""
    files = contents(build, system, commit, **options)
    if archive.name.endswith(".zip"):
        # Check stored permissions even where the filesystem cannot express them.
        with zipfile.ZipFile(archive) as bundle:
            entries = bundle.infolist()
            modes = {e.filename: (e.create_system, e.external_attr >> 16) for e in entries}
            expected = {name: (3, stat.S_IFREG | mode) for name, (_, mode) in files.items()}
            if len(entries) != len(files) or modes != expected:
                raise SystemExit(f"{archive.name} differs from the build.")
    with tempfile.TemporaryDirectory(prefix="axio-package.") as temp:
        folder = Path(temp) / "unpacked"
        unpack(archive, folder)
        unpacked = {p.relative_to(folder).as_posix(): p for p in folder.rglob("*")
                    if not p.is_dir()}
        same = (digests((name, path.read_bytes()) for name, path in unpacked.items())
                == digests((name, data) for name, (data, _) in files.items()))
        runnable = os.name != "posix" or all(
            bool(unpacked[name].stat().st_mode & 0o100) == bool(mode & 0o100)
            for name, (_, mode) in files.items() if name in unpacked)
        if not same or not runnable:
            raise SystemExit(f"{archive.name} differs from the build.")


def create(build, system, arch, commit, voice=False, modified=False):
    options = {"voice": voice, "modified": modified}
    files = contents(build, system, commit, **options)
    extension = "tar.gz" if system == "linux" else "zip"
    name = f"axio-desktop-dev-{system}-{arch}{'-voice' if voice else ''}.{extension}"
    out = build / "packages"
    out.mkdir(exist_ok=True)
    # Replace an earlier package only once the new one is complete and checked.
    with tempfile.TemporaryDirectory(prefix=".new.", dir=out) as temp:
        archive = Path(temp) / name
        write(archive, files)
        verify(archive, build, system, commit, **options)
        os.replace(archive, out / name)
    return out / name


@contextlib.contextmanager
def opened(archive, system=None):
    """The unpacked package and an environment with only private, empty state."""
    # Windows can hold a stopped program's files for a moment.
    retry = {"ignore_cleanup_errors": True} if sys.platform == "win32" else {}
    with tempfile.TemporaryDirectory(prefix="axio-package.", **retry) as temp:
        root = Path(temp).resolve()
        unpack(archive, root / "unpacked")
        yield root / "unpacked" / FOLDER, private_state(root / "data", system)


def private_state(data, system=None):
    """An environment whose home and settings are the new folder `data`."""
    data.mkdir(mode=0o700)
    # Pass on the display, never credentials or the developer's settings.
    env = {k: v for k, v in os.environ.items() if k in (
        "PATH", "SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT", "DISPLAY", "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR", "XAUTHORITY", "XDG_SESSION_TYPE", "VK_ICD_FILENAMES",
        "VK_DRIVER_FILES", "LIBGL_ALWAYS_SOFTWARE", "LANG", "LC_ALL")}
    env.update(HOME=str(data), USERPROFILE=str(data), LOCALAPPDATA=str(data),
               APPDATA=str(data), TMPDIR=str(data), TEMP=str(data), TMP=str(data),
               AXIO_DIR=str(data))
    if system == "macos":
        # Finder gives an app only these folders. The app must ask the
        # user's shell for the rest, and this file shows that it did.
        env.update(PATH="/usr/bin:/bin:/usr/sbin:/sbin", SHELL="/bin/zsh")
        (data / ".zshrc").write_text(f': > "$HOME/{ASKED}"\n')
    return env


def helper_version(helper, env):
    run = subprocess.run([str(helper), "--version"], env=env, cwd=env["HOME"],
                         stdin=subprocess.DEVNULL, capture_output=True, text=True,
                         encoding="utf-8", errors="replace", timeout=30)
    if run.returncode or not run.stdout.startswith("axio "):
        raise SystemExit(f"The packaged axio helper did not run. {run.stderr.strip()}")
    return run.stdout.strip()


def stop(process):
    if os.name == "posix":
        with contextlib.suppress(ProcessLookupError, PermissionError):
            os.killpg(process.pid, signal.SIGKILL)
    else:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    process.wait(timeout=30)


def first_window(process, output, asked, seconds):
    """What went wrong before the app reported its first window, or None."""
    end = time.monotonic() + seconds
    while True:
        code = process.poll()
        # The app may be in the middle of the last line.
        lines = output.read_text(encoding="utf-8", errors="replace").split("\n")[:-1]
        lines = [line.strip() for line in lines]
        other = [line for line in lines if line != REPORT and line not in LAUNCHER]
        if code is not None:
            return f"closed with code {code} instead of staying open."
        if other:
            return f"said {other[0]!r} instead of reporting its first window."
        if REPORT in lines and asked():
            return None
        if time.monotonic() > end:
            return ("did not ask the user's shell where to find developer tools."
                    if REPORT in lines else f"did not draw a window within {seconds} seconds.")
        time.sleep(0.05)


def check_launch(program, system, env, seconds=60):
    """Start the package as a person would and wait until it has drawn its first window."""
    home = Path(env["HOME"])
    output, log = home / "launch.out", home / "launch.log"
    with output.open("wb") as out, log.open("wb") as err:
        process = subprocess.Popen([str(program), ASK], env=env, cwd=home,
                                   stdin=subprocess.DEVNULL, stdout=out, stderr=err,
                                   start_new_session=os.name == "posix")
        try:
            # Only the Mac app has to ask. The window does not wait for the answer.
            problem = first_window(process, output, lambda: system != "macos"
                                   or (home / ASKED).exists(), seconds)
            if problem is None:
                # The first frame can still bring the app down.
                with contextlib.suppress(subprocess.TimeoutExpired):
                    code = process.wait(timeout=1)
                    problem = f"closed with code {code} right after it drew its first window."
        finally:
            stop(process)
    if problem:
        raise SystemExit(f"The packaged app {problem}\n"
                         + log.read_text(encoding="utf-8", errors="replace"))


def git(*args):
    return subprocess.run(["git", *args], cwd=DESKTOP, check=True, capture_output=True,
                          text=True).stdout.strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=Path)
    parser.add_argument("--with-voice", action="store_true")
    parser.add_argument("--check-launch", action="store_true")
    parser.add_argument("--system", choices=SYSTEMS.values(),
                        default=SYSTEMS.get(platform.system()))
    args = parser.parse_args()
    if args.system is None:
        raise SystemExit("Unsupported desktop host")
    arch = {"amd64": "x86_64", "aarch64": "arm64"}.get(
        platform.machine().lower(), platform.machine().lower())
    archive = create(args.build.resolve(), args.system, arch, git("rev-parse", "HEAD"),
                     voice=args.with_voice, modified=bool(git("status", "--porcelain")))
    with opened(archive, args.system) as (top, env):
        if args.system == "macos":
            subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict",
                            str(top / "Axio.app")], check=True)
        version = helper_version(top / HELPERS[args.system], env)
        if args.check_launch:
            check_launch(top / STARTS[args.system], args.system, env)
            print("The packaged app opened and drew its first window.")
    print(f"Packaged {archive}\nIncludes {version}")


if __name__ == "__main__":
    main()
