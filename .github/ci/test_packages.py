"""Which packages may name `axio-io`, and what the rules for a typed key may use.

`axio-io` opens, creates and locks private files for every package that names it.
The runtime does not pass those helpers on, so a manifest is the only way to them.
A new name on the list is a decision about who may do that. `axio-key-entry` holds
a key while it is typed, so it uses nothing that could write one down.
"""
import subprocess
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PACKAGE = "axio-io"
MAY_NAME_IT = {"crates/axio-runtime", "crates/axio-providers", "crates/axio-settings"}
KINDS = ("dependencies", "dev-dependencies", "build-dependencies")


def names_it(manifest):
    """Whether a manifest names the package, also under another name or only by its folder."""
    tables = [manifest, manifest.get("workspace", {}), *manifest.get("target", {}).values()]
    for table in tables:
        for kind in KINDS:
            for name, value in table.get(kind, {}).items():
                value = value if isinstance(value, dict) else {}
                if PACKAGE in (name, value.get("package"), Path(value.get("path", "")).name):
                    return True
    return False


class PackageTests(unittest.TestCase):
    def test_only_the_listed_packages_name_it(self):
        listed = subprocess.run(["git", "ls-files", "-z", "--", "*Cargo.toml"], cwd=ROOT, check=True,
                                capture_output=True).stdout.decode()
        manifests = [ROOT / path for path in listed.split("\0") if path]
        self.assertIn(ROOT / "crates" / PACKAGE / "Cargo.toml", manifests)
        found = {path.parent.relative_to(ROOT).as_posix() for path in manifests
                 if names_it(tomllib.loads(path.read_text(encoding="utf-8")))}
        self.assertEqual(found, MAY_NAME_IT, f"{PACKAGE} opens and locks private files, so only the "
                         "packages in MAY_NAME_IT may name it. A new one needs a review of its own.")

    def test_a_typed_key_reaches_nothing_that_saves_or_sends(self):
        manifest = tomllib.loads((ROOT / "crates/axio-key-entry/Cargo.toml").read_text(encoding="utf-8"))
        self.assertEqual(set(manifest["dependencies"]), {"axio-protocol", "axio-term"})
        self.assertFalse({*KINDS[1:], "target"} & set(manifest))

    def test_no_program_may_name_it(self):
        self.assertEqual([path for path in MAY_NAME_IT if not path.startswith("crates/")], [])

    def test_every_way_to_name_it_is_found(self):
        for text in (
            '[dependencies]\naxio-io = { path = "../axio-io" }',
            '[dependencies]\naxio-io = "1"',
            '[dependencies]\naxio-io.workspace = true',
            '[dependencies.axio-io]\npath = "../axio-io"',
            '[dev-dependencies]\naxio-io = { path = "../axio-io", features = ["trial"] }',
            '[build-dependencies]\naxio-io = { path = "../axio-io" }',
            '[target."cfg(unix)".dependencies]\naxio-io = { path = "../axio-io" }',
            '[dependencies]\nfiles = { path = "../axio-io", package = "axio-io" }',
            '[dependencies]\nfiles = { path = "../../crates/axio-io/" }',
            '[workspace.dependencies]\nfiles = { path = "crates/axio-io", package = "axio-io" }',
        ):
            with self.subTest(text=text):
                self.assertTrue(names_it(tomllib.loads(text)))
        for text in ('[package]\nname = "axio-io"', '[dependencies]\naxio-core = { path = "../axio-core" }',
                     '[dependencies]\naxio-io-notes = "1"'):
            with self.subTest(text=text):
                self.assertFalse(names_it(tomllib.loads(text)))


if __name__ == "__main__":
    unittest.main()
