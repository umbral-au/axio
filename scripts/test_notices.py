"""The command's real dependencies on this computer, and synthetic packages."""
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import patch

import notices

REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


class Command(unittest.TestCase):
    """Every locked dependency of axio needs an approved licence and its text."""

    @classmethod
    def setUpClass(cls):
        cls.target = notices.host()
        cls.text = notices.collect(["axio"], cls.target)

    def test_every_dependency_is_listed_with_its_licence(self):
        notices.check(self.text, ["axio"], self.target)
        self.assertNotIn("\ufffd", self.text)
        self.assertNotIn(str(Path.home()), self.text)
        self.assertRegex(self.text, r"(?m)^serde_json \S+\n    MIT OR Apache-2.0\n    https://crates.io/")
        self.assertRegex(self.text, r"(?m)^Rust \S+ standard library\n")

    def test_a_missing_dependency_is_named(self):
        entry = re.search(r"(?m)^(serde_json \S+)\n    .*\n    .*\n", self.text)
        with self.assertRaisesRegex(ValueError, f"leave out {re.escape(entry[1])}\\."):
            notices.check(self.text.replace(entry[0], ""), ["axio"], self.target)

    def test_a_dependency_without_its_licence_text_is_named(self):
        title = re.search(r"(?m)^serde_json \S+$", self.text)[0]
        listing, texts = self.text.split("=" * 78, 1)
        texts = re.sub(re.escape(title).replace(r"\ ", r"\s"), "another 1.0.0", texts)
        with self.assertRaisesRegex(ValueError, f"leave out {re.escape(title)}\\."):
            notices.check(listing + "=" * 78 + texts, ["axio"], self.target)

    def test_empty_notices_or_an_empty_answer_from_cargo_never_pass(self):
        with self.assertRaisesRegex(ValueError, "leave out .*serde"):
            notices.check("", ["axio"], self.target)
        with patch.object(notices, "run", return_value="axio v0.1.0 (/project)\n"), \
                self.assertRaisesRegex(ValueError, "leave out every dependency"):
            notices.check(self.text, ["axio"], self.target)


class Licences(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.crate = self.root / "crate"
        self.crate.mkdir()
        self.supplied = self.root / "supplied"
        self.supplied.mkdir()
        patcher = patch.object(notices, "SUPPLIED", self.supplied)
        patcher.start()
        self.addCleanup(patcher.stop)

    def texts(self, licence="MIT", source=REGISTRY):
        return notices.texts(dict(name="lagoon", version="1.2.3", license=licence, source=source,
                                  repository="https://example.invalid/reef/lagoon.git",
                                  manifest_path=str(self.crate / "Cargo.toml")))

    def put(self, name, text):
        (self.crate / name).parent.mkdir(parents=True, exist_ok=True)
        (self.crate / name).write_text(text, encoding="utf-8", newline="")

    def test_only_approved_licences_are_accepted(self):
        for licence in ("MIT", "MIT/Apache-2.0", "MIT OR GPL-3.0-only", "(MIT OR GPL-2.0) AND ISC",
                        "Apache-2.0 WITH LLVM-exception OR MIT", "Zlib AND BSD-3-Clause"):
            with self.subTest(licence=licence):
                self.assertTrue(notices.approved(licence))
        for licence in (None, "", "GPL-3.0-only", "MIT AND GPL-3.0-only", "LGPL-2.1-or-later",
                        "(MIT OR ISC) AND AGPL-3.0", "MIT Apache-2.0", "MIT OR", "True", "()"):
            with self.subTest(licence=licence):
                self.assertFalse(notices.approved(licence))

    def test_an_unapproved_licence_or_source_stops_the_script(self):
        self.put("LICENSE", "text")
        with self.assertRaisesRegex(ValueError, "lagoon 1.2.3 is under 'GPL-3.0-only'"):
            self.texts("GPL-3.0-only")
        with self.assertRaisesRegex(ValueError, "lagoon 1.2.3 does not come from crates.io"):
            self.texts(source="git+https://example.invalid/reef/lagoon#abc")

    def test_every_licence_and_credit_in_the_package_is_copied(self):
        self.put("LICENSE-MIT", "one\r\ntwo\n")
        self.put("NOTICE", "credit")
        self.put("vendored/COPYING.txt", "another author")
        self.put("tests/LICENSE", "a test file's licence")
        self.put("src/license.rs", "code")
        self.put("THIRD_PARTY", "borrowed code")
        (self.crate / "PATENTS").write_bytes(b"\x93License\x94")
        self.assertEqual(self.texts(), ["one\ntwo", "another author", "credit", "“License”",
                                        "borrowed code"])

    def test_a_package_without_a_licence_text_needs_one_from_its_project(self):
        self.put("NOTICE", "credit")
        with self.assertRaisesRegex(ValueError, "Copy it from its repository to scripts/licences/reef-lagoon.txt"):
            self.texts()
        (self.supplied / "reef-lagoon.txt").write_text("supplied", encoding="utf-8")
        self.assertEqual(self.texts(), ["credit", "supplied"])

    def test_the_standard_apache_text_stands_in_only_where_apache_is_a_choice(self):
        apache = notices.read(notices.ROOT / "LICENSE")
        self.assertEqual(self.texts("MIT OR Apache-2.0"), [apache])
        for licence in ("MIT", "MIT AND Apache-2.0"):
            with self.subTest(licence=licence), self.assertRaisesRegex(ValueError, "no licence text"):
                self.texts(licence)

    def test_a_library_that_rust_gives_no_licence_for_is_refused(self):
        docs = self.root / "share/doc/rust"
        docs.mkdir(parents=True)
        (self.supplied / "rust-lang-compiler-builtins.txt").write_text("builtins", encoding="utf-8")
        for name in ("Apache-2.0", "LLVM-exception", "MIT", "Unicode-3.0"):
            (docs / "licenses").mkdir(exist_ok=True)
            (docs / f"licenses/{name}.txt").write_text(name, encoding="utf-8")
        entry = "<h3>📦 lagoon-reef-1.0.0</h3><p><b>License:</b> {}</p><pre>&lt;text&gt;</pre>"
        first = '<h2 id="in-tree-files">Files</h2>\n\n  <p>Kept by <b>us</b></p><h2>Others</h2>'
        library = self.root / "lib"
        library.mkdir()

        def run(folder, *args):
            return {"--version": "rustc 1.2.3 (abc)", "sysroot": str(self.root),
                    "target-libdir": str(library)}[next(a for a in args[1:] if a != "--print")]

        def build(licence):
            (docs / "COPYRIGHT-library.html").write_text(first, encoding="utf-8")
            (docs / "COPYRIGHT.html").write_text(entry.format(licence), encoding="utf-8")
            with patch.object(notices, "run", run):
                return notices.standard_library(self.root, "synthetic")

        with self.assertRaisesRegex(ValueError, "no standard library for synthetic"):
            build("MIT")
        for name in ("core", "std", "lagoon_reef"):
            (library / f"lib{name}-abc123.rlib").touch()
        own, other = build("MIT")
        self.assertEqual(own[0], "Rust 1.2.3 standard library")
        self.assertEqual(own[3][:2], ["Files\nKept by us", "builtins"])
        self.assertEqual((other[0], other[1], other[3]),
                         ("Rust 1.2.3 standard library: lagoon_reef", "MIT", ["<text>"]))
        with self.assertRaisesRegex(ValueError, "no approved licence for lagoon_reef"):
            build("GPL-3.0-only")
        (library / "libtide-abc123.rlib").touch()
        with self.assertRaisesRegex(ValueError, "no approved licence for tide"):
            build("MIT")


if __name__ == "__main__":
    unittest.main()
