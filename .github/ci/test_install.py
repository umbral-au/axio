"""Paste the README's install steps into real shells, with stand-in downloads.

Someone who installs Axio pastes a block into the terminal they have open, so
each block goes line by line into an interactive shell. The downloads are made
up here and nothing is fetched. A shell or tool this computer lacks is skipped:
Linux checks bash, a Mac adds zsh and the app, Windows adds PowerShell.
"""

from functools import partial
import hashlib
import io
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[2]
README = (ROOT / "README.md").read_text(encoding="utf-8")
RELEASES = "https://github.com/umbral-au/axio/releases/download"
SHELLS = {
    "sh": {"zsh": ["-f", "-i"], "bash": ["--noprofile", "--norc", "-i"]},
    "powershell": {
        "pwsh": ["-NoProfile", "-NonInteractive", "-Command", "-"],
        # A new Windows PC runs no scripts until its owner allows them.
        "powershell": ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Restricted",
                       "-Command", "-"],
    },
}
# Each Unix block is for one system, and their checksum tools differ.
SYSTEM = {"darwin": "apple-darwin", "linux": "linux-gnu"}.get(sys.platform, "no Unix shell")
OLD, NEW = b"an earlier alpha", b"the new alpha"
APP = "Axio Alpha/Axio Alpha.app/Contents/Helpers/axio"
CURL = """#!/bin/sh
test "$1" = -fLO && echo "$2" >> "$STAND_IN/asked" && exec cp "$STAND_IN/${2##*/}" .
"""
# Like the real one, a failed download ends its own line and nothing more.
WEB = ("function Invoke-WebRequest { [CmdletBinding()] param($Uri, $OutFile) "
       'Add-Content "$env:STAND_IN/asked" $Uri; '
       'try { Copy-Item "$env:STAND_IN/$(($Uri -split \'/\')[-1])" $OutFile -ErrorAction Stop } '
       "catch { $PSCmdlet.ThrowTerminatingError($_) } }\n")


def blocks(text, language):
    return re.findall(rf"(?ms)^ *```{language}\n(.*?)^ *```$", text)


def installs(language):
    """The blocks that download something, each with the version it names."""
    found = []
    for block in blocks(README, language):
        if RELEASES in block:
            versions = re.findall(r'(?m)^ *\$?version ?= ?"?([\w.-]+?)"?$', block)
            found.append((block, versions))
    return found


def release(folder, version):
    """The files of a made-up release, named as the real ones are."""
    for target in ("aarch64-apple-darwin", "x86_64-unknown-linux-gnu"):
        with tarfile.open(folder / f"axio-{version}-{target}.tar.gz", "w:gz") as archive:
            entry = tarfile.TarInfo("axio")
            entry.size, entry.mode = len(NEW), 0o755
            archive.addfile(entry, io.BytesIO(NEW))
    for name, member in ((f"axio-{version}-x86_64-pc-windows-msvc.zip", "axio.exe"),
                         (f"axio-desktop-{version}-aarch64-apple-darwin.zip", APP)):
        with zipfile.ZipFile(folder / name, "w") as archive:
            archive.writestr(member, NEW)
    sums = "".join(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n"
                   for path in sorted(folder.iterdir()))
    (folder / "SHA256SUMS").write_text(sums, encoding="utf-8", newline="\n")


class Install(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.root = Path(root.name).resolve()
        self.reset()

    def reset(self):
        for name in ("home", "work", "release", "bin"):
            shutil.rmtree(self.root / name, ignore_errors=True)
            (self.root / name).mkdir()
        self.command = self.root / "home/.local/bin/axio-alpha"
        self.program = self.root / "home/Programs/axio-alpha/axio-alpha.exe"
        for path in (self.command, self.program):
            path.parent.mkdir(parents=True)
            path.write_bytes(OLD)
        self.app = self.root / "work" / APP
        curl = self.root / "bin/curl"
        curl.write_text(CURL, encoding="utf-8", newline="\n")
        curl.chmod(0o755)

    def unix(self, block):
        """What is pasted into a Unix shell. A computer's startup files can put
        their own folders first, so the stand-ins go first once it is open."""
        return f'PATH={shlex.quote(str(self.root / "bin"))}:$PATH\n{block}exit\n'

    def paste(self, shell, arguments, text):
        home = str(self.root / "home")
        env = dict(os.environ, HOME=home, LOCALAPPDATA=home, HISTFILE="",
                   POWERSHELL_TELEMETRY_OPTOUT="1", STAND_IN=str(self.root / "release"),
                   PATH=os.pathsep.join((str(self.root / "bin"), os.environ["PATH"])))
        # A window somebody opens finds its own modules. The path of another
        # PowerShell, which CI runs in, hides Get-FileHash from the older one.
        env.pop("PSMODULEPATH", None)
        output = subprocess.run(
            [shell, *arguments], input=text.encode(), cwd=self.root / "work", env=env,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, check=False,
            start_new_session=True,
        ).stdout.decode("utf-8", "replace")
        self.assertTrue((self.root / "release/asked").is_file(),
                        f"A real download was tried instead of the stand-in:\n{output}")
        return output

    def each(self, check):
        """Run `check` for every install block and each shell here that can
        run it, with a way to paste it, its version and what it installs."""
        ran = False
        for language, shells in SHELLS.items():
            for block, versions in installs(language):
                if language == "sh" and SYSTEM not in block:
                    continue
                place = (self.program if language == "powershell"
                         else self.app if "ditto " in block else self.command)
                text = f"{WEB}{block}\n" if language == "powershell" else self.unix(block)
                for name, arguments in shells.items():
                    if shell := shutil.which(name):
                        ran = True
                        self.reset()
                        with self.subTest(shell=name, installs=place.name):
                            check(partial(self.paste, shell, arguments, text), versions[0], place)
        if not ran:
            self.skipTest("no shell here can run an install block")

    def kept(self, place, output):
        """Nothing new is in place, and an earlier alpha still is."""
        if place == self.app:
            self.assertFalse(place.exists(), output)
        else:
            self.assertEqual(place.read_bytes(), OLD, output)

    def test_every_platform_has_steps_and_each_names_its_version_once(self):
        found = installs("sh") + installs("powershell")
        text = "".join(block for block, _ in found)
        for file in ("aarch64-apple-darwin.tar.gz", "x86_64-unknown-linux-gnu.tar.gz",
                     "x86_64-pc-windows-msvc.zip"):
            self.assertIn(file, text)
        for block, versions in found:
            with self.subTest(block=block):
                self.assertEqual(len(versions), 1)
                self.assertEqual(block.count(versions[0]), 1)

    def test_pasted_steps_install_the_download(self):
        def check(paste, version, place):
            release(self.root / "release", version)
            for attempt in ("first", "again, as for an update"):
                output = paste()
                self.assertTrue(place.is_file(), output)
                self.assertEqual(place.read_bytes(), NEW, f"{attempt}: {output}")
                self.assertNotIn("not found", output)
                if place != self.app:
                    place.write_bytes(OLD)
            asked = (self.root / "release/asked").read_text(encoding="utf-8").split()
            self.assertEqual({url.rpartition("/")[0] for url in asked}, {f"{RELEASES}/v{version}"})

        self.each(check)

    def test_a_file_that_is_not_the_published_one_is_never_installed(self):
        def check(paste, version, place):
            release(self.root / "release", version)
            sums = self.root / "release/SHA256SUMS"
            wrong = re.sub(r"(?m)^[0-9a-f]{64}", hashlib.sha256(b"other").hexdigest(),
                           sums.read_text(encoding="utf-8"))
            sums.write_text(wrong, encoding="utf-8", newline="\n")
            self.kept(place, paste())

        self.each(check)

    def test_a_file_without_a_checksum_is_never_installed(self):
        def check(paste, version, place):
            release(self.root / "release", version)
            other = f"{hashlib.sha256(b'other').hexdigest()}  another-file.zip\n"
            (self.root / "release/SHA256SUMS").write_text(other, encoding="utf-8", newline="\n")
            self.kept(place, paste())

        self.each(check)

    def test_a_download_that_fails_installs_nothing(self):
        def check(paste, version, place):
            release(self.root / "release", version)
            for path in (self.root / "release").glob(missing):
                path.unlink()
            self.kept(place, paste())

        for missing in ("SHA256SUMS", "axio-*"):
            self.each(check)

    @unittest.skipIf(os.name == "nt", "a Unix shell")
    def test_a_shell_with_a_path_of_its_own_still_gets_the_stand_ins(self):
        """The startup files of some computers put their own folders first."""
        other = self.root / "other"
        other.mkdir()
        (other / "curl").write_text("#!/bin/sh\nexit 22\n", encoding="utf-8")
        shell = self.root / "shell"
        shell.write_text(f'#!/bin/sh\nPATH="{other}:$PATH" exec {shutil.which("bash")} "$@"\n',
                         encoding="utf-8")
        for path in (other / "curl", shell):
            path.chmod(0o755)
        block, versions = next(it for it in installs("sh") if SYSTEM in it[0])
        release(self.root / "release", versions[0])
        output = self.paste(shell, SHELLS["sh"]["bash"], self.unix(block))
        self.assertEqual(self.command.read_bytes(), NEW, output)


class Paste(unittest.TestCase):
    def test_no_command_carries_a_comment(self):
        """zsh, the shell of every Mac, runs a pasted `# note` as a command and
        an apostrophe in one waits for its pair."""
        listed = subprocess.run(["git", "ls-files", "-z", "--", "*.md"], cwd=ROOT,
                                check=True, capture_output=True).stdout.decode()
        for name in filter(None, listed.split("\0")):
            for block in blocks((ROOT / name).read_text(encoding="utf-8"), "sh"):
                for line in block.splitlines():
                    with self.subTest(file=name, line=line):
                        self.assertNotRegex(line, r"(^|\s)#")


if __name__ == "__main__":
    unittest.main()
