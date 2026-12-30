"""Who may call the part of `axio-git` that writes.

Staging and committing need a person's answer, and only Desktop asks for it.
So no other program or package names that part. Four names in it are public
only until the pull requests stand in `axio-git` too. Until then every file
that calls one is on the list here.

This reads text, not types. So a file has to name what it uses by its path:
one that brings in the whole package or all of `changes` hides what it calls.
It finds a new caller in the tracked files. It doesn't look inside `axio-git`
or count the calls of a listed file, and it can't show that a person agreed.
"""
import re
import subprocess
import tomllib
import unittest
from pathlib import Path

from sources import IGNORED

ROOT = Path(__file__).resolve().parents[2]
GIT, DESKTOP = "crates/axio-git/", "apps/desktop/"
WRITING = ("commit", "stage", "write")
MAY_CALL = {
    "apps/desktop/src/changes/pull_request.rs": {"head", "run"},
    "apps/desktop/src/changes/pull_request/run.rs": {"external", "job"},
}
GROUP = re.compile(r"((?:\w+::)+)\{([^{}]*)\}")
NAMED = re.compile(r"\baxio_git\b(?:::([\w*]+))?(?:::([\w*]+))?")
CALLED = re.compile(r"(?<!fs::)\bwrite::(external|head|job|run|\*)(?!\w)|\bwrite(?:::self)?( as )")
PASSED_ON = re.compile(rf"\bpub(?:\([^)]*\))? use [^;]*(?:\*|\b(?:changes|{'|'.join(WRITING)})\b)")


def flat(text):
    """The code without comments and strings, with each name of a group on its own path."""
    code = re.sub(r"\br#(?=\w)", "", IGNORED.sub(" ", text))
    code = re.sub(r" ?:: ?", "::", re.sub(r"\s+", " ", code))
    while (wider := GROUP.sub(spread, code)) != code:
        code = wider
    return code


def spread(group):
    return ", ".join(group[1] + name.strip() for name in group[2].split(",") if name.strip())


def names_writing(text):
    """Whether a file names the part that writes, or could without showing it."""
    return any(first in (None, "*", "self", *WRITING) or first == "changes" and second in (None, "*", "self", *WRITING)
               for first, second in ((found[1], found[2]) for found in NAMED.finditer(flat(text))))


def held(text):
    """Which of the four names a file calls. A star or another name for the module counts too."""
    return {found[1] or found[2].strip() for found in CALLED.finditer(flat(text))}


def renames(manifest):
    """Whether any table of a manifest gives the package another name."""
    tables = [tomllib.loads(manifest)]
    while tables:
        table = tables.pop()
        if table.get("package") == "axio-git":
            return True
        tables += [value for value in table.values() if isinstance(value, dict)]
    return False


def passes_on(text):
    """Whether a file of `axio-git` gives the part that writes, or could, a second path."""
    return bool(PASSED_ON.search(flat(text)))


def tracked(pattern):
    listed = subprocess.run(["git", "ls-files", "-z", "--", pattern], cwd=ROOT, check=True,
                            capture_output=True).stdout.decode()
    return {path: (ROOT / path).read_text(encoding="utf-8") for path in listed.split("\0") if path}


class GitWritingTests(unittest.TestCase):
    def test_only_desktop_names_the_part_that_writes(self):
        sources = tracked("*.rs")
        self.assertTrue(any(names_writing(text) for path, text in sources.items() if path.startswith(DESKTOP)))
        found = [path for path, text in sources.items()
                 if not path.startswith((GIT, DESKTOP)) and names_writing(text)]
        self.assertEqual(found, [], "Only Desktop asks a person before Git writes. If a file here only "
                         "reads, name what it needs by its whole path.")
        renamed = [path for path, text in tracked("*Cargo.toml").items() if renames(text)]
        self.assertEqual(renamed, [], "Under another name nobody would find who uses it.")
        passed_on = [path for path, text in sources.items()
                     if path.startswith(GIT) and passes_on(text)]
        self.assertEqual(passed_on, [], "Under another path nobody would find who uses it.")

    def test_only_the_listed_files_call_what_is_public_for_a_while(self):
        found = {path: names for path, text in tracked("*.rs").items()
                 if not path.startswith(GIT) and (names := held(text))}
        self.assertEqual(found, MAY_CALL, "These run Git without a plan. A file that no longer calls one "
                         "leaves the list, and a new one needs a review of its own.")

    def test_every_way_to_name_the_part_that_writes_is_found(self):
        for text in (
            "use axio_git::changes::write;", "use axio_git::changes::{link, stage};",
            "use axio_git::{\n    changes::{self, storage},\n    run,\n};", "use axio_git::{changes::{commit::Plan}};",
            "use axio_git::changes;", "use axio_git::changes::*;", "use axio_git::*;", "use axio_git as git;",
            "extern crate axio_git;", "fn a() { axio_git::changes::r#write::run() }", "use axio_git :: changes :: stage;",
            "use axio_git::commit::Plan;", "use axio_git::{lines, write as other};",
        ):
            with self.subTest(text=text):
                self.assertTrue(names_writing(text))
        for text in (
            "use axio_git::changes::{link, storage::{self, same}};", "use axio_git::run::{TIME, git};",
            "// axio_git::changes::write", 'const A: &str = "axio_git::changes::write";',
            "use axio_git::lines::diff; use std::fs::write;", "use axio_git::changes::storage; fn commit() {}",
        ):
            with self.subTest(text=text):
                self.assertFalse(names_writing(text))

    def test_every_way_to_call_them_is_found(self):
        for text, names in (
            ("write::run(root)", {"run"}), ("use super::write::{self, head, job};", {"head", "job"}),
            ("axio_git::changes::write::external(a, b)", {"external"}), ("use super::write::*;", {"*"}),
            ("use super::write as other;", {"as"}), ("use super::{TIME, write::{run as go}};", {"run"}),
            ("use super::write::{self as other};", {"as"}), ("use axio_git::changes::write::{self as a};", {"as"}),
            ("use super::{write::{Own, self as other}};", {"as"}),
        ):
            with self.subTest(text=text):
                self.assertEqual(held(text), names)
        for text in ("use super::write::Own;", "fs::write(path, text)", "// write::run", "write::running()",
                     "use super::write::{self, Own};"):
            with self.subTest(text=text):
                self.assertEqual(held(text), set())

    def test_every_other_name_for_the_package_is_found(self):
        for text in (
            "[dependencies]\ngit = { path = '../axio-git', package = 'axio-git' }",
            '[target."cfg(unix)".dev-dependencies.git]\n"package" = "axio-git"',
            '[workspace.dependencies]\ngit = { package = """axio-git""", path = "crates/axio-git" }',
        ):
            with self.subTest(text=text):
                self.assertTrue(renames(text))
        for text in ('[package]\nname = "axio-git"', '[dependencies]\naxio-git = { path = "../axio-git" }',
                     "[dependencies]\n# git = { package = 'axio-git' }"):
            with self.subTest(text=text):
                self.assertFalse(renames(text))

    def test_every_way_to_pass_the_part_on_is_found(self):
        for text in (
            "pub use self::changes::*;", "pub use changes::write;", "pub(crate) use super::stage::{self as other};",
            "pub use crate::changes as other;", "pub use changes::{self};", "pub use super::*;",
            "pub mod other { pub use crate::changes::commit::apply; }",
        ):
            with self.subTest(text=text):
                self.assertTrue(passes_on(text))
        for text in ("pub use pages::Pages;", "pub use rows::{Location, Row};", "use super::write;", "use tests::*;",
                     "pub fn a() {} use super::stage;", "// pub use changes::write;"):
            with self.subTest(text=text):
                self.assertFalse(passes_on(text))


if __name__ == "__main__":
    unittest.main()
