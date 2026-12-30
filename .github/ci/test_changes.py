import contextlib
import io
import json
import os
import posixpath
import re
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest.mock import patch

import changes
import sources

ROOT = Path(__file__).resolve().parents[2]


def change(path, status="M"):
    old = "000000" if status == "A" else "100644"
    new = "000000" if status == "D" else "100644"
    return changes.Change(status, old, new, path)


class RuleTests(unittest.TestCase):
    def full(self, *paths):
        """The reason a documentation change plus these paths needs full CI."""
        reason = changes.needs_full_ci([change("README.md"), *map(change, paths)])
        self.assertIsNotNone(reason, paths)
        return reason

    def test_markdown_outside_code_is_documentation(self):
        self.assertIsNone(changes.needs_full_ci([
            change("README.md"), change("CHANGELOG.md"), change("CLAUDE.md"),
            change("docs/capabilities/operations.md", "A"), change("docs/old.md", "D"),
        ]))

    def test_a_changelog_entry_alone_starts_no_build(self):
        for part in ("breaking", "added", "changed", "removed", "fixed"):
            for status in "AMD":
                entry = [change(f"changelog.d/{part}-find-it.md", status)]
                with self.subTest(part=part, status=status):
                    self.assertIsNone(changes.needs_full_ci(entry))
                    self.assertEqual(set(changes.areas(entry, set(), set(), ()).values()), {None})

    def test_no_change_runs_full_ci(self):
        self.assertEqual(changes.needs_full_ci([]), "No files changed.")

    def test_a_file_that_is_not_markdown_runs_full_ci(self):
        for path in ("apps/cli/src/main.rs", "Cargo.lock", "LICENSE", "docs/diagram.svg", "README.MD",
                     "docs/guide.markdown", "docs/md", ".md.rs"):
            with self.subTest(path=path):
                self.assertEqual(self.full(path), f"`{path}` is not a Markdown file.")

    def test_markdown_under_github_runs_full_ci(self):
        for path in (".github/pull_request_template.md", ".github/ISSUE_TEMPLATE/bug.md",
                     ".GitHub/notes.md", "docs/.github/notes.md"):
            with self.subTest(path=path):
                self.assertIn(f"`{path}` is under `", self.full(path))

    def test_markdown_in_a_test_directory_runs_full_ci(self):
        for path in ("apps/cli/tests/notes.md", "crates/axio-term/tests/notes.md", "docs/tests/notes.md",
                     "docs/Test/notes.md"):
            with self.subTest(path=path):
                self.assertIn(f"`{path}` is under `", self.full(path))

    def test_markdown_in_a_fixtures_directory_runs_full_ci(self):
        for path in ("docs/fixtures/README.md", "docs/Fixture/a.md", "docs/test-fixtures/a.md",
                     "crates/axio-openai/tests/fixtures/README.md"):
            with self.subTest(path=path):
                self.assertIn(f"`{path}` is under `", self.full(path))

    def test_markdown_where_code_or_builds_read_runs_full_ci(self):
        for path in ("apps/cli/src/notes.md", "crates/axio-core/README.md", "docs/src/a.md",
                     "scripts/README.md", "benches/README.md", "examples/README.md"):
            with self.subTest(path=path):
                self.assertIn(f"`{path}` is under `", self.full(path))

    def test_an_instruction_file_that_axio_reads_runs_full_ci(self):
        for path in ("AGENTS.md", "docs/AGENTS.md", "docs/agents.md"):
            with self.subTest(path=path):
                self.assertEqual(self.full(path),
                                 f"`{path}` is an instruction file that Axio reads.")

    def test_a_link_or_submodule_runs_full_ci(self):
        for old, new in (("000000", "120000"), ("120000", "100644"), ("100644", "160000"),
                         ("000000", "160000")):
            with self.subTest(modes=(old, new)):
                status = "A" if old == "000000" else "M"
                reason = changes.needs_full_ci([changes.Change(status, old, new, "docs/a.md")])
                self.assertEqual(reason, "`docs/a.md` is not a regular file.")

    def test_a_change_of_type_or_an_unknown_status_runs_full_ci(self):
        for status in ("T", "U", "X", "R100", "C75"):
            with self.subTest(status=status):
                reason = changes.needs_full_ci([changes.Change(status, "100644", "100644",
                                                               "docs/a.md")])
                self.assertEqual(reason, f"`docs/a.md` has the change type `{status}`.")

    def test_every_added_modified_or_deleted_file_counts(self):
        for status in ("A", "M", "D"):
            with self.subTest(status=status):
                reason = changes.needs_full_ci([change("docs/a.md"), change("apps/cli/src/lib.rs", status)])
                self.assertEqual(reason, "`apps/cli/src/lib.rs` is not a Markdown file.")

    def test_raw_output_is_parsed_with_both_paths_of_a_rename(self):
        raw = (
            b":100644 100644 aaaa bbbb M\0docs/a b.md\0"
            b":000000 100644 0000 cccc A\0docs/new\nline.md\0"
            b":100644 000000 dddd 0000 D\0src/old.rs\0"
            b":100644 100644 eeee ffff R100\0src/x.rs\0docs/x.md\0"
            b":100644 100644 eeee ffff M\0docs/\xff.md\0"
        )
        self.assertEqual(changes.parse(raw), [
            changes.Change("M", "100644", "100644", "docs/a b.md"),
            changes.Change("A", "000000", "100644", "docs/new\nline.md"),
            changes.Change("D", "100644", "000000", "src/old.rs"),
            changes.Change("R100", "100644", "100644", "src/x.rs"),
            changes.Change("R100", "100644", "100644", "docs/x.md"),
            changes.Change("M", "100644", "100644", "docs/\udcff.md"),
        ])
        for raw in (b":100644 100644 aaaa M\0docs/a.md\0", b"docs/a.md\0",
                    b":100644 100644 aaaa bbbb M\0"):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                changes.parse(raw)


EVERYTHING = {"engine", "desktop", "variants", "mac", "mac_tests", "windows"}
# These hold some code of the variant with local voice, but far more of both. A
# change to them waits for the merge to see that variant.
MOSTLY_BOTH = {f"apps/desktop/{name}.rs" for name in (
    "src/changes/commands", "src/chats", "src/chats/chat", "src/files/paths", "src/keys", "src/main",
    "src/models/list", "src/project", "src/prompt", "src/prompt/send_key", "src/prompt/view", "src/rules", "src/settings/list", "src/settings/reset",
    "src/storage/preferences", "src/terminal/commands", "src/transcript", "src/transcript/tests", "src/turns", "src/ui", "src/ui/conversation",
    "src/ui/icons", "src/work", "src/work/queue", "src/workspace", "tests/tables/compare", "tests/tables/keys",
    "tests/tables/labels", "tests/window/trial")}


def repository():
    """The text files of this repository except documentation, and the names of all files."""
    listed = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, check=True,
                            capture_output=True).stdout.decode().split("\0")[:-1]
    files = {}
    for path in listed:
        # Every pull request runs the tests in .github on Linux.
        if not path.endswith(".md") and not path.startswith(".github/"):
            with contextlib.suppress(UnicodeDecodeError):
                files[path] = (ROOT / path).read_text(encoding="utf-8")
    return files, set(listed)


def hidden_dependencies(manifests):
    """Local packages need a direct path for the search in changes.py."""
    packages = {data["package"]["name"]: folder for folder, data in manifests.items()
                if "package" in data}
    missing = []
    for folder, data in manifests.items():
        workspace = data.get("workspace", {})
        for table in (data, workspace, *data.get("target", {}).values()):
            for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
                for name, entry in table.get(kind, {}).items():
                    spec = entry if isinstance(entry, dict) else {}
                    package = spec.get("package", name)
                    if package in packages:
                        path = posixpath.relpath(packages[package] or ".", folder or ".")
                        if table is workspace or spec.get("path") != path:
                            missing.append((folder, package))
    return missing


class PackageTests(unittest.TestCase):
    def test_protocol_has_no_dependencies(self):
        manifest = ROOT / "crates/axio-protocol/Cargo.toml"
        data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        for table in (data, data.get("workspace", {}), *data.get("target", {}).values()):
            for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
                self.assertFalse(table.get(kind), kind)

    def test_every_local_dependency_has_its_own_path(self):
        files, _ = repository()
        manifests = {posixpath.dirname(path): tomllib.loads(data) for path, data in files.items()
                     if posixpath.basename(path) == "Cargo.toml"}
        self.assertEqual(hidden_dependencies(manifests), [])

    def test_local_dependencies_cannot_hide_behind_the_workspace(self):
        for table in ("dependencies", "dev-dependencies", "build-dependencies",
                      "target.'cfg(unix)'.dependencies", "target.'cfg(unix)'.dev-dependencies",
                      "target.'cfg(unix)'.build-dependencies", "workspace.dependencies"):
            for entry in ('wave = { workspace = true }', 'other = { package = "wave", version = "1" }'):
                with self.subTest(table=table, entry=entry):
                    manifests = {"crates/wave": tomllib.loads('[package]\nname = "wave"'),
                                 "crates/foam": tomllib.loads(f"[{table}]\n{entry}")}
                    self.assertEqual(hidden_dependencies(manifests), [("crates/foam", "wave")])

    def test_a_renamed_local_dependency_needs_the_right_relative_path(self):
        manifests = {
            "crates/wave": tomllib.loads('[package]\nname = "wave"'),
            "crates/foam": tomllib.loads('[dependencies]\nother = { package = "wave", path = "../wave" }'),
            "": tomllib.loads('[workspace.dependencies]\nother = { package = "wave", path = "crates/wave" }'),
        }
        self.assertEqual(hidden_dependencies(manifests), [("", "wave")])
        del manifests[""]
        manifests["crates/foam"]["dependencies"]["other"]["path"] = "wave"
        self.assertEqual(hidden_dependencies(manifests), [("crates/foam", "wave")])


class AreaTests(unittest.TestCase):
    """Which changes need the engine's checks, Desktop, Windows or a Mac."""

    @classmethod
    def setUpClass(cls):
        files, listed = repository()
        cls.shared = sources.outside("apps/desktop", files, listed)

    def areas(self, *paths, mac=(), labels=()):
        found = changes.areas([change(path) for path in paths], set(mac), self.shared, labels)
        return {name for name, reason in found.items() if reason}

    def test_an_engine_change_needs_the_engine_on_windows_too(self):
        # None of these has any code for Windows.
        for path in ("crates/axio-engine/src/usage.rs", "crates/axio-core/src/permission.rs", "apps/cli/tests/cli/help.rs",
                     "scripts/live.py", "docs/public.json", "AGENTS.md"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path, "docs/guide.md"), {"engine", "windows"})

    def test_a_desktop_change_needs_desktop_on_windows_too(self):
        for path in ("apps/desktop/src/theme.rs", "apps/desktop/src/ui.rs", "apps/desktop/tests/window/clicks.rs",
                     "apps/desktop/Nocturne/guide.json"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path, "docs/guide.md"), {"desktop", "windows"})

    def test_a_change_to_both_needs_both(self):
        self.assertEqual(self.areas("apps/desktop/src/theme.rs", "crates/axio-engine/src/usage.rs"),
                         {"engine", "desktop", "windows"})

    def test_everything_but_documentation_needs_windows(self):
        _, listed = repository()
        for path in listed:
            for status in "AMD":
                file = change(path, status)
                with self.subTest(path=path, status=status):
                    self.assertEqual(changes.areas([file], (), (), ())["windows"] is None,
                                     changes.refusal(file) is None)

    def test_an_engine_file_that_desktop_reads_needs_both(self):
        # What classify finds in Git is what the files here say.
        self.assertEqual(changes.read_by_desktop("HEAD", ROOT), self.shared)
        self.assertGreater(len(self.shared), 5)
        self.assertIn("crates/axio-protocol/", self.shared)
        self.assertEqual(self.areas("crates/axio-term/src/text.rs"), {"engine", "desktop", "windows"})
        for path in self.shared:
            with self.subTest(path=path):
                # A folder is a crate that Desktop depends on.
                file = path + "src/deep/tide.rs" if path[-1] == "/" else path
                self.assertLessEqual({"engine", "desktop", "windows"}, self.areas(file))

    def test_a_crate_that_desktop_depends_on_needs_both_whatever_changes_in_it(self):
        def needed(path):
            found = changes.areas([change(path)], (), {"crates/tide/", "apps/cli/src/wave.rs"}, ())
            return {name for name, reason in found.items() if reason}

        for path in ("crates/tide/src/lib.rs", "crates/tide/src/deep/reef.rs", "apps/cli/src/wave.rs"):
            with self.subTest(path=path):
                self.assertEqual(needed(path), {"engine", "desktop", "windows"})
        for path in ("crates/tides/src/lib.rs", "apps/cli/src/wave.rs.txt", "apps/cli/src/wave/reef.rs"):
            with self.subTest(path=path):
                self.assertEqual(needed(path), {"engine", "windows"})

    def test_no_change_needs_everything(self):
        self.assertEqual(self.areas(), EVERYTHING)

    def test_documentation_needs_nothing_wherever_it_is(self):
        self.assertEqual(self.areas("apps/desktop/README.md", "docs/guide.md"), set())

    def test_risky_changes_need_a_mac(self):
        for path in (
            "crates/axio-protocol/src/token.rs", "crates/axio-protocol/src/tool.rs",
            "crates/axio-providers/src/credentials/file.rs", "apps/cli/src/auth/chatgpt.rs",
            "apps/desktop/src/settings/api_key.rs", "crates/axio-io/src/process/unix.rs",
            "apps/desktop/src/terminal.rs", "apps/desktop/src/local/output.rs",
            ".github/workflows/release.yml", "scripts/release.py", "scripts/sign.py",
            "apps/desktop/build.sh", "apps/desktop/build.rs", "apps/desktop/check.sh",
        ):
            with self.subTest(path=path):
                self.assertIn("mac", self.areas("crates/axio-engine/src/usage.rs", path))
        # Its reason names the file and the area.
        reason = changes.areas([change("apps/cli/src/auth.rs")], (), (), ())["mac"]
        self.assertIn("`apps/cli/src/auth.rs`", reason)
        self.assertIn("sign-in and keys", reason)

    def test_a_deleted_risky_file_counts(self):
        self.assertTrue(changes.areas([change("apps/cli/src/auth.rs", "D")], (), (), ())["mac"])

    def test_other_changes_need_a_mac_only_with_code_for_it(self):
        for path in ("crates/axio-core/src/permission.rs", "apps/desktop/src/question.rs",
                     "crates/axio-runtime/src/session/delete.rs", "apps/desktop/dictation/src/model.rs",
                     "crates/axio-agents/src/agent.rs"):
            with self.subTest(path=path):
                self.assertNotIn("mac", self.areas(path))
                self.assertIn("mac", self.areas(path, mac=[path]))

    def test_tests_of_risky_code_do_not_need_a_mac(self):
        # Also where they have code for the Mac, as the test with Git shows.
        for path in ("crates/axio-io/src/process/unix/tests.rs", "apps/desktop/src/terminal/tests.rs",
                     "scripts/test_release.py", "apps/cli/tests/cli/agent.rs"):
            with self.subTest(path=path):
                self.assertNotIn("mac", self.areas(path))

    def test_mac_code_needs_a_mac(self):
        for path in ("apps/desktop/src/TextView.m", "apps/desktop/src/LocalSpeech.swift",
                     "apps/desktop/src/Match.h", "apps/desktop/tests/window/Accessibility.m"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path) - {"variants"}, {"desktop", "mac", "windows"})
        self.assertIn("mac", self.areas("crates/axio-engine/src/usage.rs", mac=["crates/axio-engine/src/usage.rs"]))
        self.assertNotIn("mac", self.areas("crates/axio-engine/src/usage.rs", mac=["apps/cli/src/help.rs"]))

    def test_only_voice_and_what_builds_it_need_the_second_variant(self):
        for path in ("apps/desktop/dictation/src/listen.rs", "apps/desktop/dictation/tests/text.rs",
                     "apps/desktop/dictation/src/text/spelling.txt", "apps/desktop/src/local/duplex.rs",
                     "apps/desktop/src/voice/conversation.rs", "apps/desktop/src/voice/speech.rs",
                     "apps/desktop/src/voice.rs", "apps/desktop/src/voice/dictate.rs",
                     "apps/desktop/src/voice/dictation_key.rs",
                     "apps/desktop/src/LocalSpeech.swift", "apps/desktop/tests/window/dictation.rs",
                     "apps/desktop/check.sh", "apps/desktop/build.sh", ".github/workflows/desktop.yml"):
            with self.subTest(path=path):
                self.assertLessEqual({"desktop", "variants"}, self.areas("docs/guide.md", path))
        # On a Mac, too, a change to its voice code runs the second round.
        self.assertLessEqual({"mac", "variants"}, self.areas("apps/desktop/src/LocalSpeech.swift"))
        # Risky code and code for the Mac need a Mac, not the other variant.
        for path in ("apps/desktop/src/terminal.rs", "apps/desktop/src/TextView.m", "apps/cli/src/auth.rs"):
            with self.subTest(path=path):
                self.assertIn("mac", self.areas(path))
                self.assertNotIn("variants", self.areas(path))

    def test_the_built_dependencies_are_tried_before_the_merge(self):
        self.assertEqual(self.areas(".github/ci/dependencies.py"),
                         {"engine", "desktop", "variants"} | self.areas(".github/ci/verdict.py"))

    def test_a_new_window_trial_needs_neither_a_mac_nor_the_engine(self):
        # Its code, its place among the others and the script that starts it.
        self.assertEqual(self.areas("apps/desktop/tests/window/pictures.rs",
                                    "apps/desktop/tests/window/trial.rs",
                                    "apps/desktop/tests/window/trials.py"), {"desktop", "windows"})

    def test_the_script_of_the_voice_trial_needs_the_second_variant(self):
        files, _ = repository()
        script = re.search(r"(?m)^ +python3 -B (tests/window/\w*voice\w*\.py) ",
                           files["apps/desktop/check.sh"])[1]
        used = [f"apps/desktop/{script}"]
        # Whatever it uses of its own folder counts too.
        for path in used:
            for name in re.findall(r"(?m)^\s*(?:from|import) (\w+)", files[path]):
                module = f"apps/desktop/tests/window/{name}.py"
                if module in files and module not in used:
                    used.append(module)
        for path in used:
            with self.subTest(path=path):
                self.assertEqual(self.areas(path), {"desktop", "variants", "windows"})

    def test_an_unknown_path_needs_everything(self):
        for path in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "new/file.rs", "src.rs",
                     "apps/desktop/Cargo.lock", "apps/desktop/Info.plist", "apps/desktop/new/file.rs",
                     "apps/desktop/build.rs", "docs"):
            with self.subTest(path=path):
                self.assertEqual(self.areas("docs/guide.md", path), EVERYTHING)

    def test_a_manifest_needs_a_mac_wherever_it_is(self):
        self.assertEqual(self.areas("crates/axio-core/Cargo.toml"),
                         {"engine", "mac", "windows"})
        self.assertEqual(self.areas("apps/desktop/dictation/Cargo.toml"), EVERYTHING)

    def test_the_desktop_checks_check_themselves(self):
        for path in ("apps/desktop/check.sh", "apps/desktop/package.py"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path), EVERYTHING)
        # The Mac runs these after the merge.
        for path in (".github/workflows/desktop.yml", ".github/ci/linux_packages.sh"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path), EVERYTHING - {"mac", "mac_tests"})
        # Both variants get their verdict from the same script.
        self.assertEqual(self.areas(".github/ci/verdict.py"), {"engine", "desktop", "windows"})
        self.assertNotIn("variants", self.areas("apps/desktop/src/project.rs", "apps/cli/src/auth.rs"))
        # These only call the Desktop workflow.
        for path in (".github/workflows/ci.yml", ".github/workflows/full.yml"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path), {"engine", "windows"})

    def test_a_label_adds_and_never_removes(self):
        for path in ("crates/axio-engine/src/usage.rs", "apps/desktop/src/theme.rs", "docs/guide.md"):
            self.assertEqual(self.areas(path, labels=["full"]), EVERYTHING)
        for labels in ((), ["bug"], ["Full check"], ["docs"], ["skip"]):
            with self.subTest(labels=labels):
                self.assertEqual(self.areas("docs/guide.md", labels=labels), set())
                self.assertEqual(self.areas("crates/axio-engine/src/usage.rs", labels=labels), {"engine", "windows"})
                self.assertEqual(self.areas("crates/axio-engine/src/saved.rs", labels=labels),
                                 {"engine", "mac", "windows"})
                self.assertEqual(self.areas("apps/desktop/src/theme.rs", labels=labels),
                                 {"desktop", "windows"})

    def test_only_a_doubt_or_the_label_asks_for_the_tests_on_a_mac(self):
        # The window runs there before the merge. The tests run on somebody's own Mac.
        for path in (*changes.RISKY["sign-in and keys"], *changes.RISKY["the release"],
                     "apps/desktop/src/TextView.m", "crates/axio-core/Cargo.toml"):
            needed = self.areas(path)
            with self.subTest(path=path):
                self.assertIn("mac", needed)
                self.assertEqual("mac_tests" in needed, needed == EVERYTHING)
                self.assertIn("mac_tests", self.areas(path, labels=["full"]))

    def test_every_listed_path_exists(self):
        # A renamed file must not silently leave a list.
        listed = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, check=True,
                                capture_output=True).stdout.decode().split("\0")
        for start in (*changes.KNOWN, *changes.DESKTOP, *changes.VARIANTS,
                      *(path for paths in changes.RISKY.values() for path in paths)):
            with self.subTest(start=start):
                self.assertTrue(any(path.startswith(start) for path in listed))
        for path in (*changes.CLASSIFIER, *changes.RELEASE_NOTES, *changes.GUIDE_TESTS, *changes.MADE_UP):
            with self.subTest(path=path):
                self.assertIn(path, listed)

    def test_every_voice_file_is_on_the_list_for_the_second_variant(self):
        files, _ = repository()
        found = sources.voice(files)
        self.assertGreater(len(found), 20)
        missing = {path: why for path, why in found.items()
                   if path not in MOSTLY_BOTH and "variants" not in self.areas(path)}
        self.assertEqual(missing, {}, "Add each file to VARIANTS in changes.py, or to "
                                      "MOSTLY_BOTH here if little of it is about voice.")
        for path in MOSTLY_BOTH:
            with self.subTest(path=path):
                self.assertIn(path, found)
                self.assertNotIn("variants", self.areas(path))

    def test_every_desktop_file_that_the_engine_reads_runs_its_checks(self):
        files, listed = repository()
        found = sources.inside("apps/desktop", files, listed)
        self.assertIn("apps/desktop/Cargo.toml", found)
        for path in found:
            with self.subTest(path=path):
                self.assertIn("engine", self.areas(path))

    def test_the_mac_files_of_this_repository_are_found(self):
        found = changes.mac_code("HEAD", ROOT)
        # Built only on a Mac, for a Mac among others, and the other way round.
        for path in ("apps/desktop/src/editor.rs", "apps/desktop/src/keys.rs", "apps/cli/src/auth/chatgpt.rs",
                     "crates/axio-providers/Cargo.toml"):
            self.assertIn(path, found)
        self.assertNotIn("crates/axio-engine/src/usage.rs", found)


class Repository:
    """A throwaway repository with a pull request's merge commit at HEAD."""

    def __init__(self, test):
        directory = tempfile.TemporaryDirectory()
        test.addCleanup(directory.cleanup)
        # The runner's files sit beside the repository, not in it.
        self.home = Path(directory.name)
        self.root = self.home / "repo"
        self.root.mkdir()
        self.env = dict(
            os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
            GIT_AUTHOR_NAME="Example", GIT_AUTHOR_EMAIL="example@example.com",
            GIT_COMMITTER_NAME="Example", GIT_COMMITTER_EMAIL="example@example.com",
        )
        self.git("init", "-q", "-b", "main")
        self.write("README.md", "Axio\n")
        self.write("docs/guide.md", "Guide\n")
        self.write("apps/cli/src/lib.rs", "pub fn f() {}\n")
        self.base = self.commit()

    def git(self, *args):
        return subprocess.run(["git", *args], cwd=self.root, env=self.env, check=True,
                              capture_output=True, text=True).stdout.strip()

    def write(self, path, text):
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text)

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", "change")
        return self.git("rev-parse", "HEAD")

    def pull_request(self, edit, labels=()):
        """Merge a topic branch made by `edit` into a moved main, as GitHub does."""
        self.git("checkout", "-q", "-b", "topic", self.base)
        edit(self)
        head = self.commit()
        self.git("checkout", "-q", "main")
        self.write("other.txt", "Moved on.\n")
        self.base = self.commit()
        self.git("merge", "-q", "--no-ff", "-m", "merge", "topic")
        return self.event(head, labels)

    def event(self, head, labels=()):
        event = self.home / "event.json"
        payload = dict(pull_request=dict(number=7, head=dict(sha=head),
                                         labels=[dict(name=name) for name in labels]))
        event.write_text(json.dumps(payload))
        return dict(
            GITHUB_EVENT_NAME="pull_request", GITHUB_EVENT_PATH=str(event),
            GITHUB_SHA=self.git("rev-parse", "HEAD"),
            GITHUB_OUTPUT=str(self.home / "output"),
            GITHUB_STEP_SUMMARY=str(self.home / "summary"),
            PRIVACY="success",
        )


def answers(*needed):
    return "".join(f"{name}={'true' if name in needed else 'false'}\n"
                   for name in ("engine", "desktop", "variants", "mac", "mac_tests", "windows"))


FULL = answers(*EVERYTHING)
DOCS = answers()
ENGINE = answers("engine", "windows")
DESKTOP = answers("desktop", "windows")


def read(path):
    return Path(path).read_text() if Path(path).exists() else ""


class GitTests(unittest.TestCase):
    def setUp(self):
        self.repo = Repository(self)

    def run_command(self, command, env, cwd=None):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            command(env, cwd or self.repo.root)
        return output.getvalue()

    def test_the_base_is_the_first_parent_of_the_merge_commit(self):
        env = self.repo.pull_request(lambda r: r.write("docs/guide.md", "Better guide\n"))
        self.assertEqual(changes.merge_base(env, self.repo.root), self.repo.base)
        self.assertEqual(changes.changed(self.repo.base, self.repo.root), [
            changes.Change("M", "100644", "100644", "docs/guide.md"),
        ])

    def test_both_sides_of_a_rename_count(self):
        def rename(source, target):
            def edit(repo):
                repo.git("mv", source, target)
            return edit

        env = self.repo.pull_request(rename("docs/guide.md", "docs/manual.md"))
        found = changes.changed(changes.merge_base(env, self.repo.root), self.repo.root)
        self.assertEqual({(c.status, c.path) for c in found},
                         {("D", "docs/guide.md"), ("A", "docs/manual.md")})
        self.assertIsNone(changes.needs_full_ci(found))
        for source, target, reason in (
            ("docs/guide.md", "apps/cli/src/guide.md", "`apps/cli/src/guide.md` is under `src/`"),
            ("apps/cli/src/lib.rs", "docs/lib.md", "`apps/cli/src/lib.rs` is not a Markdown file."),
        ):
            with self.subTest(source=source):
                repo = self.repo = Repository(self)
                env = repo.pull_request(rename(source, target))
                found = changes.changed(changes.merge_base(env, repo.root), repo.root)
                self.assertIn(reason, changes.needs_full_ci(found))

    def test_a_link_is_seen_as_a_link(self):
        def link(repo):
            os.symlink("../apps/cli/src/lib.rs", repo.root / "docs/lib.md")

        env = self.repo.pull_request(link)
        found = changes.changed(changes.merge_base(env, self.repo.root), self.repo.root)
        self.assertEqual(changes.needs_full_ci(found), "`docs/lib.md` is not a regular file.")

    def test_classify_writes_its_answer_for_the_check_jobs(self):
        env = self.repo.pull_request(lambda r: r.write("docs/guide.md", "Better guide\n"))
        self.run_command(changes.classify, env)
        self.assertEqual(read(env["GITHUB_OUTPUT"]), DOCS)
        self.assertIn("### Documentation-only change", read(env["GITHUB_STEP_SUMMARY"]))

        repo = self.repo = Repository(self)
        env = repo.pull_request(lambda r: r.write("apps/cli/src/lib.rs", "pub fn g() {}\n"))
        self.run_command(changes.classify, env)
        self.assertEqual(read(env["GITHUB_OUTPUT"]), ENGINE)
        summary = read(env["GITHUB_STEP_SUMMARY"])
        self.assertIn("- **Engine:** `apps/cli/src/lib.rs`", summary)
        self.assertIn("- **Desktop:** not needed.", summary)

        repo = self.repo = Repository(self)
        env = repo.pull_request(lambda r: r.write("apps/desktop/src/theme.rs", "pub fn g() {}\n"))
        self.run_command(changes.classify, env)
        self.assertEqual(read(env["GITHUB_OUTPUT"]), DESKTOP)
        summary = read(env["GITHUB_STEP_SUMMARY"])
        self.assertIn("- **Engine:** not needed.", summary)
        self.assertIn("- **Desktop:** `apps/desktop/src/theme.rs`", summary)
        self.assertIn("- **Its second variant and voice trial:** not needed.", summary)
        self.assertIn("- **Mac:** after the merge.\n- **Windows:** `apps/desktop/src/theme.rs`", summary)
        self.assertTrue(summary.endswith("Everything runs after the merge.\n"), summary)

    def test_an_empty_change_runs_full_ci(self):
        env = self.repo.pull_request(lambda r: None)
        self.run_command(changes.classify, env)
        self.assertEqual(read(env["GITHUB_OUTPUT"]), FULL)
        self.assertIn("No files changed.", read(env["GITHUB_STEP_SUMMARY"]))

    def classified(self, env, cwd=None):
        for name in ("GITHUB_OUTPUT", "GITHUB_STEP_SUMMARY"):
            Path(env[name]).unlink(missing_ok=True)
        self.run_command(changes.classify, env, cwd)
        return read(env["GITHUB_OUTPUT"]), read(env["GITHUB_STEP_SUMMARY"])

    def test_any_doubt_about_the_commit_runs_full_ci(self):
        env = self.repo.pull_request(lambda r: r.write("docs/guide.md", "Better guide\n"))
        head = self.repo.git("rev-parse", "HEAD^2")
        self.assertEqual(self.classified(env)[0], DOCS)
        for changes_to_env, reason in (
            (dict(GITHUB_EVENT_NAME="push"), "Only a pull request"),
            (dict(GITHUB_SHA="b" * 40), "merge commit"),
            (dict(GITHUB_EVENT_PATH=str(self.repo.home / "missing.json")), "Could not classify"),
        ):
            with self.subTest(changes=changes_to_env):
                output, summary = self.classified(dict(env, **changes_to_env))
                self.assertEqual(output, FULL)
                self.assertIn(reason, summary)
        with self.subTest("a merge of some other head"):
            output, summary = self.classified(self.repo.event("c" * 40))
            self.assertEqual(output, FULL)
            self.assertIn("merge commit", summary)
        self.repo.event(head)
        with self.subTest("git failing outside a repository"):
            with tempfile.TemporaryDirectory() as elsewhere:
                output, summary = self.classified(env, Path(elsewhere))
            self.assertEqual(output, FULL)
            self.assertIn("Could not classify", summary)
        with self.subTest("a commit that is not a merge, as a shallow checkout shows"):
            self.repo.git("checkout", "-q", "--detach", self.repo.base)
            output, summary = self.classified(dict(env, GITHUB_SHA=self.repo.base))
            self.assertEqual(output, FULL)
            self.assertIn("merge commit", summary)

    def test_mac_code_is_found_on_both_sides_of_a_change(self):
        code = '#[cfg(target_os = "macos")]\nfn f() {}\n'
        # A test with code for the Mac does not count.
        paths = ("apps/cli/src/mac.rs", "apps/cli/tests/mac.rs")

        def written(text):
            def write(repo):
                for path in paths:
                    repo.write(path, text)
            return write

        def gone(repo):
            repo.git("rm", "-q", *paths)

        for why, before, after in (("added", written("pass\n"), written(code)),
                                   ("removed", written(code), written("pass\n")),
                                   ("the files are removed", written(code), gone)):
            with self.subTest(why):
                repo = self.repo = Repository(self)
                before(repo)
                repo.base = repo.commit()
                output, summary = self.classified(repo.pull_request(after))
                self.assertEqual(output, answers("engine", "mac", "windows"))
                self.assertRegex(summary, r"- \*\*Mac:\*\* `apps/cli/src/mac\.rs` .+ Its tests on a hosted one wait")
                self.assertEqual(changes.mac_code(repo.base, repo.root), {"apps/cli/src/mac.rs"})

    def test_what_desktop_reads_is_found_on_both_sides_of_a_change(self):
        includes = '#[path = "../../cli/src/lib.rs"]\nmod shared;\n'

        def desktop(text):
            return lambda repo: repo.write("apps/desktop/src/main.rs", text)

        def gone(repo):
            repo.git("rm", "-q", "apps/cli/src/lib.rs")

        for why, before, after in (("read since this change", "fn main() {}\n", desktop(includes)),
                                   ("read until this change", includes, desktop("fn main() {}\n")),
                                   ("no longer there", includes, gone)):
            with self.subTest(why):
                repo = self.repo = Repository(self)
                desktop(before)(repo)
                repo.base = repo.commit()
                repo.pull_request(after)
                self.assertEqual(changes.read_by_desktop(repo.base, repo.root), {"apps/cli/src/lib.rs"})

    def test_an_engine_file_runs_desktops_checks_once_desktop_reads_it(self):
        def write(repo):
            repo.write("apps/desktop/src/main.rs", 'include_str!("../../cli/src/lib.rs");\n')
            repo.write("apps/desktop/Cargo.toml", '[dependencies]\ntide = { path = "../../crates/tide" }\n')
            # What a document names is not read.
            repo.write("apps/desktop/README.md", "See [the start](../cli/src/other.rs).\n")
            repo.write("crates/tide/Cargo.toml", "[package]\n")
            repo.write("crates/tide/src/lib.rs", "")
            repo.write("apps/cli/src/other.rs", "")

        both = answers("engine", "desktop", "windows")
        for path, expected in (("apps/cli/src/lib.rs", both), ("crates/tide/src/lib.rs", both),
                               ("crates/tide/src/new.rs", both), ("apps/cli/src/other.rs", ENGINE)):
            with self.subTest(path=path):
                repo = self.repo = Repository(self)
                write(repo)
                repo.base = repo.commit()
                env = repo.pull_request(lambda r: r.write(path, "pub fn g() {}\n"))
                output, summary = self.classified(env)
                self.assertEqual(output, expected)
                if expected == both:
                    self.assertIn(f"- **Desktop:** Desktop reads `{path}`.", summary)

    def test_desktop_reads_path_dependencies_of_its_dependencies(self):
        repo = self.repo
        repo.write("apps/desktop/Cargo.toml", '[dependencies]\ntide = { path = "../../crates/tide" }\n')
        repo.write("crates/tide/Cargo.toml", '[dependencies]\nwave = { path = "../wave" }\n')
        repo.write("crates/wave/Cargo.toml", '[dependencies]\nfoam = { path = "../foam" }\n')
        repo.write("crates/foam/Cargo.toml", '[dev-dependencies]\ntide = { path = "../tide" }\n')
        repo.write("crates/sand/Cargo.toml", "[package]\n")
        base = repo.commit()
        shared = {"crates/tide/", "crates/wave/", "crates/foam/"}
        self.assertEqual(changes.read_by_desktop(repo.base, repo.root), shared)
        repo.write("crates/tide/Cargo.toml", "[package]\n")
        head = repo.commit()
        self.assertEqual(changes.read_by_desktop(base, repo.root), shared)
        self.assertEqual(changes.read_by_desktop(head, repo.root), {"crates/tide/"})

    def test_a_search_that_fails_is_a_doubt(self):
        for search in (changes.mac_code, changes.read_by_desktop):
            with self.subTest(search=search), self.assertRaises(subprocess.CalledProcessError):
                search("no-such-commit", self.repo.root)
        env = self.repo.pull_request(lambda r: r.write("apps/cli/src/lib.rs", "pub fn g() {}\n"))
        with patch.object(changes, "MAC_CODE", "("):
            output, summary = self.classified(env)
        self.assertEqual(output, FULL)
        self.assertIn("Could not classify", summary)

    def test_the_full_label_runs_everything_even_for_documentation(self):
        for path, without in (("docs/guide.md", DOCS), ("apps/cli/src/lib.rs", ENGINE)):
            for labels, expected in ((["bug", "full"], FULL), (["bug"], without)):
                with self.subTest(path=path, labels=labels):
                    repo = self.repo = Repository(self)
                    env = repo.pull_request(lambda r: r.write(path, "Changed\n"), labels)
                    self.assertEqual(self.classified(env)[0], expected)

    def test_the_report_lists_the_files_and_every_skipped_step(self):
        def edit(repo):
            repo.write("docs/guide.md", "Better guide\n")
            repo.write("docs/new | page.md", "New\n")
            repo.git("rm", "-q", "README.md")

        env = self.repo.pull_request(edit)
        printed = self.run_command(changes.report, env)
        summary = read(env["GITHUB_STEP_SUMMARY"])
        self.assertIn("### Documentation-only change · check (ubuntu-latest)", summary)
        self.assertIn("ran on Linux", summary)
        self.assertIn("| Modified | `docs/guide.md` |", summary)
        self.assertIn("| Added | `docs/new \\| page.md` |", summary)
        self.assertIn("| Deleted | `README.md` |", summary)
        self.assertIn("Skipped formatting, lint and workspace tests", summary)
        self.assertIn("::notice title=The engine did not change::", printed)

    def test_the_report_of_a_desktop_change_says_why_the_engine_was_not_built(self):
        env = self.repo.pull_request(lambda r: r.write("apps/desktop/src/theme.rs", "pub fn g() {}\n"))
        printed = self.run_command(changes.report, env)
        summary = read(env["GITHUB_STEP_SUMMARY"])
        self.assertIn("### Desktop-only change · check (ubuntu-latest)", summary)
        self.assertIn("| Added | `apps/desktop/src/theme.rs` |", summary)
        self.assertIn("Skipped formatting, lint and workspace tests", summary)
        self.assertNotIn("ocumentation", summary + printed)

    def test_the_report_fails_if_the_engine_changed(self):
        env = self.repo.pull_request(lambda r: r.write("apps/cli/src/lib.rs", "pub fn g() {}\n"))
        with self.assertRaisesRegex(SystemExit, "`apps/cli/src/lib.rs`"):
            self.run_command(changes.report, env)
        self.assertIn("so it fails", read(env["GITHUB_STEP_SUMMARY"]))
        with self.assertRaises(SystemExit):
            self.run_command(changes.report, dict(env, GITHUB_EVENT_NAME="push"))

    def test_the_report_fails_without_a_passing_privacy_check(self):
        env = self.repo.pull_request(lambda r: r.write("docs/guide.md", "Better guide\n"))
        for outcome in ("failure", "skipped", ""):
            with self.subTest(outcome=outcome):
                with self.assertRaisesRegex(SystemExit, "privacy"):
                    self.run_command(changes.report, dict(env, PRIVACY=outcome))


class MarkdownReadTests(unittest.TestCase):
    def test_including_markdown_in_rust_is_found(self):
        for text in (
            '#![doc = include_str!("../README.md")]',
            '#[doc = include_str!(\n    "../../docs/guide.md"\n)]\nmod a;',
            'const A: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/A.MD"));',
            'include!("notes.md");',
            'let r = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md"));',
            'const README: &str = env!("CARGO_PKG_README");',
        ):
            with self.subTest(text=text):
                self.assertNotEqual(changes.markdown_reads("apps/cli/src/lib.rs", text), [])

    def test_a_build_script_naming_markdown_is_found(self):
        self.assertNotEqual(changes.markdown_reads(
            "crates/a/build.rs", 'fn main() { println!("cargo:rerun-if-changed=README.md"); }'),
            [])

    def test_python_naming_markdown_is_found(self):
        for text in ('open("docs/performance.md")', "Path('x').glob('*.MD')"):
            with self.subTest(text=text):
                self.assertNotEqual(changes.markdown_reads(".github/ci/x.py", text), [])

    def test_other_reads_and_mentions_are_not(self):
        for path, text in (
            ("apps/cli/src/tests.rs", 'const T: &[u8] = include_bytes!("../tests/fixtures/text.sse");'),
            ("apps/cli/tests/cli.rs", 'workspace.put("work/AGENTS.md", "Indent with tabs.\\n");'),
            ("apps/cli/src/lib.rs", '//! See `docs/architecture.md`.\nfn f() {}'),
            ("apps/cli/tests/usage.rs",
             'Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/models.json")'),
            (".github/ci/x.py", "import hashlib\nhashlib.md5(b'')"),
            (".github/ci/changes.py", 'SUFFIX = ".md"'),
            (".github/ci/test_changes.py", 'change("README.md")'),
            ("scripts/release.py", 'ROOT / "CHANGELOG.md"'),
            ("scripts/sign.py", 'ROOT / "CHANGELOG.md"'),
        ):
            with self.subTest(path=path):
                self.assertEqual(changes.markdown_reads(path, text), [])

    def test_only_the_always_checked_guide_tests_may_read_public_markdown(self):
        reader = 'Path("README.md").read_text()'
        for name in ("test_public_docs.py", "test_install.py", "test_references.py", "references.py"):
            self.assertEqual(changes.markdown_reads(f".github/ci/{name}", reader), [])
            self.assertTrue(changes.markdown_reads(f"scripts/{name}", reader))
        workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        step = workflow.split("- name: Check repository privacy", 1)[1].split("- name:", 1)[0]
        self.assertNotIn("if:", step)
        self.assertIn("python3 -B -m unittest discover -s .github/ci", step)

    def test_made_up_markdown_is_never_a_file_of_this_repository(self):
        listed = repository()[1]
        real = {Path(path).name.lower() for path in listed if path.lower().endswith(".md")}
        for path in changes.MADE_UP:
            text = (ROOT / path).read_text(encoding="utf-8")
            named = {name.lower() for name in re.findall(r"[\w. -]*\.md\b", text, re.IGNORECASE)}
            self.assertTrue(named)
            self.assertEqual(named & real, set())
            self.assertNotIn(".md", named)

    def test_no_skipped_rust_or_python_source_reads_markdown(self):
        # A documentation-only change skips the build and tests only while
        # nothing in those skipped steps reads Markdown.
        listed = subprocess.run(["git", "ls-files", "-z", "--", "*.rs", "*.py"], cwd=ROOT,
                                check=True, capture_output=True).stdout
        paths = [p for p in listed.decode("utf-8", "surrogateescape").split("\0") if p]
        self.assertTrue(any(p.endswith(".rs") for p in paths))
        found = [
            finding for path in paths
            for finding in changes.markdown_reads(
                path, (ROOT / path).read_text(encoding="utf-8", errors="replace"))
        ]
        self.assertEqual(found, [], "Change changes.py before a source may read Markdown.")
