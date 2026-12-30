import contextlib
import io
import json
import os
import re
import subprocess
import tempfile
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
                    self.assertEqual(set(changes.areas(entry, set(), ()).values()), {None})

    def test_no_change_runs_full_ci(self):
        self.assertEqual(changes.needs_full_ci([]), "No files changed.")

    def test_a_file_that_is_not_markdown_runs_full_ci(self):
        for path in ("src/main.rs", "Cargo.lock", "LICENSE", "docs/diagram.svg", "README.MD",
                     "docs/guide.markdown", "docs/md", ".md.rs"):
            with self.subTest(path=path):
                self.assertEqual(self.full(path), f"`{path}` is not a Markdown file.")

    def test_markdown_under_github_runs_full_ci(self):
        for path in (".github/pull_request_template.md", ".github/ISSUE_TEMPLATE/bug.md",
                     ".GitHub/notes.md", "docs/.github/notes.md"):
            with self.subTest(path=path):
                self.assertIn(f"`{path}` is under `", self.full(path))

    def test_markdown_in_a_test_directory_runs_full_ci(self):
        for path in ("tests/notes.md", "crates/axio-term/tests/notes.md", "docs/tests/notes.md",
                     "docs/Test/notes.md"):
            with self.subTest(path=path):
                self.assertIn(f"`{path}` is under `", self.full(path))

    def test_markdown_in_a_fixtures_directory_runs_full_ci(self):
        for path in ("docs/fixtures/README.md", "docs/Fixture/a.md", "docs/test-fixtures/a.md",
                     "crates/axio-openai/tests/fixtures/README.md"):
            with self.subTest(path=path):
                self.assertIn(f"`{path}` is under `", self.full(path))

    def test_markdown_where_code_or_builds_read_runs_full_ci(self):
        for path in ("src/notes.md", "crates/axio-core/README.md", "docs/src/a.md",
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
                reason = changes.needs_full_ci([change("docs/a.md"), change("src/lib.rs", status)])
                self.assertEqual(reason, "`src/lib.rs` is not a Markdown file.")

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


EVERYTHING = {"engine", "desktop", "variants", "mac", "windows"}
# These hold some code of the variant with local voice, but far more of both. A
# change to them waits for the merge to see that variant.
MOSTLY_BOTH = {f"desktop/{name}.rs" for name in (
    "src/drafts/preferences", "src/keys", "src/main", "src/picker", "src/picker/models",
    "src/picker/paths", "src/project", "src/transcript", "src/ui", "src/work", "src/work/queue",
    "src/workspace", "tests/window/trial")}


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


class AreaTests(unittest.TestCase):
    """Which changes need the engine's checks, Desktop, a Mac or Windows."""

    def areas(self, *paths, mac=(), windows=(), labels=()):
        found = changes.areas([change(path) for path in paths],
                              dict(mac=set(mac), windows=set(windows)), labels)
        return {name for name, reason in found.items() if reason}

    def test_an_engine_change_needs_the_engine_alone(self):
        for path in ("src/usage.rs", "crates/axio-term/src/text.rs", "tests/cli/help.rs",
                     "scripts/live.py", "docs/public.json", "AGENTS.md"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path, "docs/guide.md"), {"engine"})

    def test_a_desktop_change_needs_desktop_alone(self):
        for path in ("desktop/src/theme.rs", "desktop/src/ui.rs", "desktop/tests/window/clicks.rs",
                     "desktop/Nocturne/guide.json"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path, "docs/guide.md"), {"desktop"})

    def test_a_change_to_both_needs_both(self):
        self.assertEqual(self.areas("desktop/src/theme.rs", "src/usage.rs"),
                         {"engine", "desktop"})

    def test_an_engine_file_that_desktop_reads_needs_both(self):
        for path in changes.SHARED:
            with self.subTest(path=path):
                self.assertLessEqual({"engine", "desktop"}, self.areas(path))

    def test_no_change_needs_everything(self):
        self.assertEqual(self.areas(), EVERYTHING)

    def test_documentation_needs_nothing_wherever_it_is(self):
        self.assertEqual(self.areas("desktop/README.md", "docs/guide.md"), set())

    def test_risky_changes_need_a_mac_and_windows(self):
        for path in (
            "crates/axio-runtime/src/credentials/file.rs", "src/auth/chatgpt.rs",
            "desktop/src/api_key.rs", "crates/axio-runtime/src/process/unix.rs",
            "desktop/src/terminal.rs", "desktop/src/local/output.rs",
            ".github/workflows/release.yml", "scripts/release.py", "scripts/sign.py",
            "desktop/build.sh", "desktop/build.rs", "desktop/check.sh",
        ):
            with self.subTest(path=path):
                self.assertLessEqual({"mac", "windows"}, self.areas("src/usage.rs", path))
        # Its reason names the file and the area.
        for system in ("mac", "windows"):
            reason = changes.areas([change("src/auth.rs")], {}, ())[system]
            self.assertIn("`src/auth.rs`", reason)
            self.assertIn("sign-in and keys", reason)

    def test_a_deleted_risky_file_counts(self):
        needed = changes.areas([change("src/auth.rs", "D")], {}, ())
        self.assertTrue(needed["mac"] and needed["windows"])

    def test_other_risky_changes_wait_for_the_merge(self):
        for path, area in (
            ("crates/axio-core/src/permission.rs", "approvals and questions"),
            ("desktop/src/question.rs", "approvals and questions"),
            ("crates/axio-runtime/src/session/delete.rs", "deleting and overwriting"),
            ("crates/axio-runtime/src/files/undo.rs", "deleting and overwriting"),
            ("desktop/dictation/src/model.rs", "deleting and overwriting"),
            ("crates/axio-agents/src/agent.rs", "agents and running work"),
        ):
            with self.subTest(path=path):
                self.assertFalse({"mac", "windows"} & self.areas(path))
                self.assertIn("mac", self.areas(path, mac=[path]))
                self.assertIn("windows", self.areas(path, windows=[path]))
                for mac, windows, where in (("", "", "the Mac and Windows"), ("x", "", "Windows"),
                                            ("", "x", "the Mac")):
                    self.assertEqual(
                        changes.later([change("src/usage.rs"), change(path)],
                                      dict(mac=mac, windows=windows)),
                        f"`{path}` belongs to {area}, so read that run on {where}.")
                self.assertEqual(changes.later([change(path)], dict(mac="x", windows="x")), "")
        for path in ("src/usage.rs", "crates/axio-agents/src/tests/turn.rs"):
            self.assertEqual(changes.later([change(path)], dict(mac="", windows="")), "")

    def test_tests_of_risky_code_wait_for_the_merge(self):
        # Also where they have code for the Mac, as the tests with Git show. A test
        # for Windows that Windows never ran says nothing, so that one does not wait.
        for path in ("crates/axio-runtime/src/process/unix/tests.rs", "desktop/src/terminal/tests.rs",
                     "scripts/test_release.py", "tests/cli/agent.rs"):
            with self.subTest(path=path):
                self.assertFalse({"mac", "windows"} & self.areas(path))
                self.assertIn("windows", self.areas(path, windows=[path]))

    def test_mac_code_needs_a_mac(self):
        for path in ("desktop/src/TextView.m", "desktop/src/LocalSpeech.swift",
                     "desktop/src/Match.h", "desktop/tests/window/Accessibility.m"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path) - {"variants"}, {"desktop", "mac"})
        self.assertEqual(self.areas("src/usage.rs", mac=["src/usage.rs"]), {"engine", "mac"})
        self.assertEqual(self.areas("src/usage.rs", mac=["src/help.rs"]), {"engine"})

    def test_windows_code_workflows_and_ci_scripts_need_windows(self):
        for path in ("scripts/install.ps1", "tests/cli/tool.cmd", "scripts/setup.bat",
                     "src/stdio/windows/console/tests.rs", "crates/axio-term/src/terminal/windows.rs",
                     ".github/workflows/ci.yml", ".github/ci/gate.py", ".github/ci/test_install.py"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path), {"engine", "windows"})
        self.assertEqual(self.areas("desktop/src/theme.rs", windows=["desktop/src/theme.rs"]),
                         {"desktop", "windows"})
        self.assertEqual(self.areas("src/usage.rs", windows=["src/help.rs"]), {"engine"})
        # Only Linux runs these tests, and a window has nothing to do with Windows.
        self.assertEqual(self.areas(".github/ci/test_gate.py"), {"engine"})
        self.assertEqual(self.areas("desktop/src/window.rs"), {"desktop"})

    def test_code_for_one_kind_of_system_is_code_for_windows(self):
        code, tests = (re.compile(pattern, re.MULTILINE)
                       for pattern in (changes.SYSTEMS["windows"].code, changes.SYSTEMS["windows"].tests))
        for text in (
            "#[cfg(windows)]", "#[cfg(not(windows))]", "#[cfg(not(unix))]", "if cfg!(unix) { 4 } else { 3 }",
            "#[cfg(any(windows, test))]", "#[cfg(not(any(unix, windows)))]", 'if cfg!(windows) { "a" } else { "b" }',
            "#[cfg_attr(windows, allow(dead_code))]", '#[cfg(target_os = "windows")]',
            '#[cfg(not(target_os = "linux"))]', '#[cfg(target_family = "windows")]',
            '#[cfg(target_env = "msvc")]', "#[cfg(any(\n    windows,\n    test\n))]",
            "#[cfg(any(\n    test,\n    not(unix)\n))]", "use std::os::windows::fs::OpenOptionsExt;",
            "use windows_sys::Win32::System::Pipes;",
            "std::env::consts::EXE_SUFFIX", "std::path::MAIN_SEPARATOR",
            "[target.'cfg(windows)'.dependencies]", 'if os.name == "nt":',
            'if sys.platform == "win32":', "platform.system()",
        ):
            with self.subTest(text=text):
                self.assertTrue(code.search(text))
                self.assertTrue(tests.search(text))
        # Windows builds another side of these, but never such a test itself.
        for text in ("#[cfg(unix)]", "#[cfg(all(test, unix))]", '#[cfg(target_os = "linux")]',
                     "#[cfg(any(\n    unix,\n    test\n))]", "use std::os::unix::fs::PermissionsExt;"):
            with self.subTest(text=text):
                self.assertTrue(code.search(text))
                self.assertFalse(tests.search(text))
        for text in ("for pair in bytes.windows(2) {", "let windows = open();", "// Works on Windows.",
                     '#[cfg(target_os = "macos")]', "#[cfg(test)]", 'feature = "window-trial"',
                     "cfg.windows_open()", "open(windows, unix)"):
            with self.subTest(text=text):
                self.assertFalse(code.search(text) or tests.search(text))

    def test_only_voice_and_what_builds_it_need_the_second_variant(self):
        for path in ("desktop/dictation/src/listen.rs", "desktop/dictation/tests/text.rs",
                     "desktop/dictation/src/text/spelling.txt", "desktop/src/local/duplex.rs",
                     "desktop/src/conversation.rs", "desktop/src/speech.rs", "desktop/src/voice.rs",
                     "desktop/src/dictate.rs", "desktop/src/dictation_key.rs",
                     "desktop/src/LocalSpeech.swift", "desktop/tests/window/dictation.rs",
                     "desktop/check.sh", "desktop/build.sh", ".github/workflows/desktop.yml"):
            with self.subTest(path=path):
                self.assertLessEqual({"desktop", "variants"}, self.areas("docs/guide.md", path))
        # On a Mac, too, a change to its voice code runs the second round.
        self.assertLessEqual({"mac", "variants"}, self.areas("desktop/src/LocalSpeech.swift"))
        # Risky code and code for the Mac need a Mac, not the other variant.
        for path in ("desktop/src/terminal.rs", "desktop/src/TextView.m", "src/auth.rs"):
            with self.subTest(path=path):
                self.assertIn("mac", self.areas(path))
                self.assertNotIn("variants", self.areas(path))

    def test_the_built_dependencies_are_tried_before_the_merge(self):
        self.assertEqual(self.areas(".github/ci/dependencies.py"),
                         {"engine", "desktop", "variants"} | self.areas(".github/ci/verdict.py"))

    def test_a_new_window_trial_needs_desktop_alone(self):
        # Its code, its place among the others and the script that starts it.
        self.assertEqual(self.areas("desktop/tests/window/pictures.rs",
                                    "desktop/tests/window/trial.rs",
                                    "desktop/tests/window/trials.py"), {"desktop"})

    def test_the_script_of_the_voice_trial_needs_the_second_variant(self):
        files, _ = repository()
        script = re.search(r"(?m)^ +python3 -B (tests/window/\w*voice\w*\.py) ",
                           files["desktop/check.sh"])[1]
        used = [f"desktop/{script}"]
        # Whatever it uses of its own folder counts too.
        for path in used:
            for name in re.findall(r"(?m)^\s*(?:from|import) (\w+)", files[path]):
                module = f"desktop/tests/window/{name}.py"
                if module in files and module not in used:
                    used.append(module)
        for path in used:
            with self.subTest(path=path):
                self.assertEqual(self.areas(path), {"desktop", "variants"})

    def test_an_unknown_path_needs_everything(self):
        for path in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "new/file.rs", "src.rs",
                     "desktop/Cargo.lock", "desktop/Info.plist", "desktop/new/file.rs",
                     "desktop/build.rs", "docs"):
            with self.subTest(path=path):
                self.assertEqual(self.areas("docs/guide.md", path), EVERYTHING)

    def test_a_manifest_needs_a_mac_and_windows_wherever_it_is(self):
        self.assertEqual(self.areas("crates/axio-core/Cargo.toml"),
                         {"engine", "mac", "windows"})
        self.assertEqual(self.areas("desktop/dictation/Cargo.toml"), EVERYTHING)

    def test_the_desktop_checks_check_themselves(self):
        for path in ("desktop/check.sh", "desktop/package.py"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path), EVERYTHING)
        # The Mac runs these after the merge.
        for path in (".github/workflows/desktop.yml", ".github/ci/linux_packages.sh"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path), EVERYTHING - {"mac"})
        # Both variants get their verdict from the same script.
        self.assertEqual(self.areas(".github/ci/verdict.py"), {"engine", "desktop", "windows"})
        self.assertNotIn("variants", self.areas("desktop/src/project.rs", "src/auth.rs"))
        # These only call the Desktop workflow.
        for path in (".github/workflows/ci.yml", ".github/workflows/full.yml"):
            with self.subTest(path=path):
                self.assertEqual(self.areas(path), {"engine", "windows"})

    def test_a_label_adds_and_never_removes(self):
        for path in ("src/usage.rs", "desktop/src/theme.rs", "docs/guide.md"):
            self.assertEqual(self.areas(path, labels=["full"]), EVERYTHING)
        for labels in ((), ["bug"], ["Full check"], ["docs"], ["skip"]):
            with self.subTest(labels=labels):
                self.assertEqual(self.areas("docs/guide.md", labels=labels), set())
                self.assertEqual(self.areas("src/usage.rs", labels=labels), {"engine"})
                self.assertEqual(self.areas("src/saved.rs", labels=labels),
                                 {"engine", "mac", "windows"})
                self.assertEqual(self.areas("desktop/src/theme.rs", labels=labels), {"desktop"})

    def test_every_listed_path_exists(self):
        # A renamed file must not silently leave a list.
        listed = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, check=True,
                                capture_output=True).stdout.decode().split("\0")
        for start in (*changes.KNOWN, *changes.DESKTOP, *changes.SHARED, *changes.VARIANTS,
                      *(path for risky in (changes.RISKY, changes.LATER)
                        for paths in risky.values() for path in paths)):
            with self.subTest(start=start):
                self.assertTrue(any(path.startswith(start) for path in listed))

    def test_every_engine_file_that_desktop_reads_is_on_the_list(self):
        files, listed = repository()
        found = sources.outside("desktop", files, listed)
        self.assertGreater(len(found), 5)
        for path in found:
            with self.subTest(path=path):
                # A folder is a crate that Desktop depends on.
                self.assertIn("desktop", self.areas(path + "x.rs" if path[-1] == "/" else path))
        # A file that nothing reads any more must leave the list again.
        self.assertEqual(set(changes.SHARED) - set(found), set())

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
        found = sources.inside("desktop", files, listed)
        self.assertIn("desktop/Cargo.toml", found)
        for path in found:
            with self.subTest(path=path):
                self.assertIn("engine", self.areas(path))

    def test_the_mac_files_of_this_repository_are_found(self):
        found = changes.system_code("HEAD", ROOT)["mac"]
        # Built only on a Mac, for a Mac among others, and the other way round.
        for path in ("desktop/src/editor.rs", "desktop/src/keys.rs", "src/auth/chatgpt.rs",
                     "crates/axio-runtime/Cargo.toml"):
            self.assertIn(path, found)
        self.assertNotIn("src/usage.rs", found)

    def test_every_windows_file_of_this_repository_is_found(self):
        code = changes.system_code("HEAD", ROOT)
        for path in ("src/settings.rs", "scripts/live.py", "tests/cli/agent/program.rs",
                     "crates/axio-runtime/Cargo.toml"):
            self.assertIn(path, code["windows"])
        self.assertNotIn("src/usage.rs", code["windows"])
        # Also a whole file that only the line in front of its module marks.
        files, _ = repository()
        marked = re.compile(r"#\[cfg\((?:any\()?windows\b[^\n]*\)\]\s*((?:#\[[^\n]*\]\s*)*)"
                            r"(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;")
        seen = 0
        for path, text in files.items():
            if not path.endswith(".rs"):
                continue
            home = Path(path).parent
            if Path(path).name not in ("mod.rs", "lib.rs", "main.rs"):
                home /= Path(path).stem
            for attributes, module in marked.findall(text):
                named = re.search(r'path = "([^"]+)"', attributes)
                target = (Path(path).parent / named[1] if named else home / f"{module}.rs").as_posix()
                inside = target.removesuffix(".rs") + "/"
                for file in files:
                    if file == target or file.startswith(inside):
                        seen += 1
                        with self.subTest(file=file):
                            self.assertTrue(changes.areas([change(file)], code, ())["windows"])
        self.assertGreater(seen, 5)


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
        self.write("src/lib.rs", "pub fn f() {}\n")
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
                   for name in ("engine", "desktop", "variants", "mac", "windows"))


FULL = answers(*EVERYTHING)
DOCS = answers()
ENGINE = answers("engine")
DESKTOP = answers("desktop")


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
            ("docs/guide.md", "src/guide.md", "`src/guide.md` is under `src/`"),
            ("src/lib.rs", "docs/lib.md", "`src/lib.rs` is not a Markdown file."),
        ):
            with self.subTest(source=source):
                repo = self.repo = Repository(self)
                env = repo.pull_request(rename(source, target))
                found = changes.changed(changes.merge_base(env, repo.root), repo.root)
                self.assertIn(reason, changes.needs_full_ci(found))

    def test_a_link_is_seen_as_a_link(self):
        def link(repo):
            os.symlink("../src/lib.rs", repo.root / "docs/lib.md")

        env = self.repo.pull_request(link)
        found = changes.changed(changes.merge_base(env, self.repo.root), self.repo.root)
        self.assertEqual(changes.needs_full_ci(found), "`docs/lib.md` is not a regular file.")

    def test_classify_writes_its_answer_for_the_check_jobs(self):
        env = self.repo.pull_request(lambda r: r.write("docs/guide.md", "Better guide\n"))
        self.run_command(changes.classify, env)
        self.assertEqual(read(env["GITHUB_OUTPUT"]), DOCS)
        self.assertIn("### Documentation-only change", read(env["GITHUB_STEP_SUMMARY"]))

        repo = self.repo = Repository(self)
        env = repo.pull_request(lambda r: r.write("src/lib.rs", "pub fn g() {}\n"))
        self.run_command(changes.classify, env)
        self.assertEqual(read(env["GITHUB_OUTPUT"]), ENGINE)
        summary = read(env["GITHUB_STEP_SUMMARY"])
        self.assertIn("- **Engine:** `src/lib.rs`", summary)
        self.assertIn("- **Desktop:** not needed.", summary)

        repo = self.repo = Repository(self)
        env = repo.pull_request(lambda r: r.write("desktop/src/theme.rs", "pub fn g() {}\n"))
        self.run_command(changes.classify, env)
        self.assertEqual(read(env["GITHUB_OUTPUT"]), DESKTOP)
        summary = read(env["GITHUB_STEP_SUMMARY"])
        self.assertIn("- **Engine:** not needed.", summary)
        self.assertIn("- **Desktop:** `desktop/src/theme.rs`", summary)
        self.assertIn("- **Its second variant and voice trial:** not needed.", summary)
        self.assertIn("- **Mac:** after the merge.\n- **Windows:** after the merge.\n", summary)
        self.assertTrue(summary.endswith("Everything runs after the merge.\n"), summary)

    def test_the_summary_says_when_to_read_the_run_after_the_merge(self):
        env = self.repo.pull_request(lambda r: r.write("desktop/src/ask.rs", "pub fn g() {}\n"))
        output, summary = self.classified(env)
        self.assertEqual(output, DESKTOP)
        self.assertIn("Everything runs after the merge. `desktop/src/ask.rs` belongs to approvals "
                      "and questions, so read that run on the Mac and Windows.\n", summary)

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

    def test_code_for_a_system_is_found_on_both_sides_of_a_change(self):
        mac, windows = '#[cfg(target_os = "macos")]\nfn f() {}\n', "#[cfg(windows)]\nfn f() {}\n"
        python = 'suffix = ".exe" if os.name == "nt" else ""\n'
        cases = {
            "src/mac.rs": (mac, {"engine", "mac"}),
            "src/tide.rs": (windows, {"engine", "windows"}),
            "src/wave.rs": ("#[cfg(unix)]\nfn f() {}\n", {"engine", "windows"}),
            "scripts/tide.py": (python, {"engine", "windows"}),
            # A test for Windows counts. One for the Mac or for Unix does not.
            "tests/tide.rs": ("#[cfg(not(unix))]\nfn f() {}\n", {"engine", "windows"}),
            "tests/mac.rs": (mac, {"engine"}),
            "tests/wave.rs": ("#[cfg(unix)]\nfn f() {}\n", {"engine"}),
            # Only Linux runs these.
            ".github/ci/test_tide.py": (python, {"engine"}),
        }

        def written(plain):
            def write(repo):
                for path, (code, _) in cases.items():
                    repo.write(path, "pass\n" if plain else code)
            return write

        def gone(repo):
            repo.git("rm", "-q", *cases)

        for why, before, after in (("added", written(plain=True), written(plain=False)),
                                   ("removed", written(plain=False), written(plain=True)),
                                   ("the files are removed", written(plain=False), gone)):
            repo = self.repo = Repository(self)
            before(repo)
            repo.base = repo.commit()
            output, summary = self.classified(repo.pull_request(after))
            self.assertEqual(output, answers("engine", "mac", "windows"))
            self.assertIn("- **Mac:** `src/mac.rs`", summary)
            self.assertIn("- **Windows:** `scripts/tide.py`", summary)
            code = changes.system_code(repo.base, repo.root)
            for path, (_, expected) in cases.items():
                with self.subTest(why, path=path):
                    needed = changes.areas([change(path)], code, ())
                    self.assertEqual({name for name, reason in needed.items() if reason}, expected)

    def test_a_search_that_fails_is_a_doubt(self):
        with self.assertRaises(subprocess.CalledProcessError):
            changes.system_code("no-such-commit", self.repo.root)
        env = self.repo.pull_request(lambda r: r.write("src/lib.rs", "pub fn g() {}\n"))
        broken = changes.SYSTEMS["windows"]._replace(code="(")
        with patch.dict(changes.SYSTEMS, windows=broken):
            output, summary = self.classified(env)
        self.assertEqual(output, FULL)
        self.assertIn("Could not classify", summary)

    def test_the_full_label_runs_everything_even_for_documentation(self):
        for path, without in (("docs/guide.md", DOCS), ("src/lib.rs", ENGINE)):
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
        env = self.repo.pull_request(lambda r: r.write("desktop/src/theme.rs", "pub fn g() {}\n"))
        printed = self.run_command(changes.report, env)
        summary = read(env["GITHUB_STEP_SUMMARY"])
        self.assertIn("### Desktop-only change · check (ubuntu-latest)", summary)
        self.assertIn("| Added | `desktop/src/theme.rs` |", summary)
        self.assertIn("Skipped formatting, lint and workspace tests", summary)
        self.assertNotIn("ocumentation", summary + printed)

    def test_the_report_fails_if_the_engine_changed(self):
        env = self.repo.pull_request(lambda r: r.write("src/lib.rs", "pub fn g() {}\n"))
        with self.assertRaisesRegex(SystemExit, "`src/lib.rs`"):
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
                self.assertNotEqual(changes.markdown_reads("src/lib.rs", text), [])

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
            ("src/tests.rs", 'const T: &[u8] = include_bytes!("../tests/fixtures/text.sse");'),
            ("tests/cli.rs", 'workspace.put("work/AGENTS.md", "Indent with tabs.\\n");'),
            ("src/lib.rs", '//! See `docs/architecture.md`.\nfn f() {}'),
            ("tests/usage.rs",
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
        for name in ("test_public_docs.py", "test_install.py"):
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
