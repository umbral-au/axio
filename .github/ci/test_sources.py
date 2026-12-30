import subprocess
import unittest
from pathlib import Path

import changes
import sources

ROOT = Path(__file__).resolve().parents[2]
# Files with such a call that are not risky.
EXCEPTIONS = {
    "crates/axio-engine/src/environment/mod.rs":
        "It only asks Git what changed. How that process starts and ends is in process/.",
    "apps/desktop/src/activity/notify/system.rs":
        "It sends signal 0, which ends nothing and only asks whether a process is there.",
    "crates/axio-worktrees/src/task/fixture.rs":
        "Only tests use it. It makes and removes a project of its own in the temporary folder.",
}
# A Mac does these the way Linux and Windows do, so it checks them after the
# merge unless they have code for it. Each file is named, never a whole folder.
SAME_ON_A_MAC = {
    "apps/cli/src/agent/program.rs",
    "apps/cli/src/agent/program/launcher.rs",
    "apps/cli/src/sessions.rs",
    "apps/desktop/dictation/src/model.rs",
    "apps/desktop/src/agent/lifetime.rs",
    "apps/desktop/src/agent/pump.rs",
    "apps/desktop/src/agent/run.rs",
    "apps/desktop/src/agent/run/folder.rs",
    "apps/desktop/src/agent/run/left.rs",
    "apps/desktop/src/agent/start.rs",
    "apps/desktop/src/project.rs",
    "apps/desktop/src/project/manage.rs",
    "apps/desktop/src/project/open_files.rs",
    "apps/desktop/src/recovery.rs",
    "apps/desktop/src/saved/command.rs",
    "apps/desktop/src/storage/drafts.rs",
    "apps/desktop/src/storage/store.rs",
    "apps/desktop/src/turn_files.rs",
    "apps/desktop/src/worktrees/repository/setup.rs",
    "crates/axio-files/src/disk.rs",
    "crates/axio-git/src/changes/pull_request/run.rs",
    "crates/axio-git/src/changes/write.rs",
    "crates/axio-git/src/run.rs",
    "crates/axio-io/src/lib.rs",
    "crates/axio-runtime/src/files/ledger.rs",
    "crates/axio-runtime/src/files/undo.rs",
    "crates/axio-runtime/src/outputs/mod.rs",
    "crates/axio-runtime/src/runs.rs",
    "crates/axio-runtime/src/session/blobs.rs",
    "crates/axio-runtime/src/session/delete.rs",
    "crates/axio-runtime/src/session/mod.rs",
    "crates/axio-settings/src/settings/save.rs",
    "crates/axio-settings/src/settings/trust.rs",
    "crates/axio-worktrees/src/aside.rs",
    "crates/axio-worktrees/src/task.rs",
}


def repository():
    listed = subprocess.run(["git", "ls-files", "-z", "--", "*.rs"], cwd=ROOT, check=True,
                            capture_output=True).stdout.decode()
    return {path: (ROOT / path).read_text(encoding="utf-8")
            for path in listed.split("\0") if path}


def is_risky(path):
    """Whether changes.py asks for a Mac before the merge whenever this file changes."""
    return any(path.startswith(starts) for starts in changes.RISKY.values())


def unlisted(files):
    """The lines with such a call in files that no list and no exception names."""
    return [line for path, lines in sources.calls(files).items()
            if path not in SAME_ON_A_MAC and path not in EXCEPTIONS and not is_risky(path)
            for line in lines]


class SourceTests(unittest.TestCase):
    def found(self, text, path="apps/cli/src/tide.rs"):
        return sources.calls({path: text}).get(path, [])

    def test_code_that_deletes_overwrites_starts_or_ends_something_is_found(self):
        for text in (
            "fs::remove_file(path)?;", "std::fs::remove_dir_all(dir)", "remove_dir(dir)",
            "fs::rename(a, b)", "unsafe { libc::renamex_np(a, b, 0) }", "libc::unlinkat(d, p, 0)",
            "Command::new(git)", "tokio::process::Command::new(sh)", "cmd.spawn()?",
            "child.kill()", "libc::kill(pid, 9)", "libc::killpg(group, 9)", "libc::fork()",
            "MoveFileExW(a, b, 0)", "DeleteFileW(a)", "TerminateJobObject(job, 1)",
            "CreateProcessW(a)", "runtime.run_process(spec, &cancel)", "runtime\n    .start_process(spec)",
            "children.spawn(process::run(job))",
            "fs::write(path, text)?;", "std::fs::write(path, text)", "File::create(path)?",
            "fs::File::create(path)", "File::options().write(true).truncate(true).open(path)",
            "OpenOptions::new()\n    .truncate( true )", "file.set_len(0)?", "libc::ftruncate(fd, 0)",
        ):
            with self.subTest(text=text):
                self.assertEqual(len(self.found(f"fn f() {{ {text} }}")), 1)

    def test_other_code_is_not(self):
        for text in (
            "// fs::remove_file(path)", "/* Command::new(a)\n */", 'say("fs::rename(a, b)")',
            'say(r#"child.kill() "now""#)', "editor.kill(range)", "tabs.rename(id, name)",
            "thread::spawn(work)", "scope.spawn(|| work())", "fn rename(from: &str) {}",
            "text.truncate(80)", "truncate(&mut line, width)", "options.truncate(false)",
            "File::create_new(path)?", "file.write(bytes)", "fs::write",
        ):
            with self.subTest(text=text):
                self.assertEqual(self.found(f"fn f() {{ {text} }}"), [])

    def test_the_line_is_named(self):
        self.assertEqual(self.found('/* a\n */\nfn f() {\n    say("\n");\n    child.kill();\n}'),
                         ["apps/cli/src/tide.rs:6 .kill()"])

    def test_only_test_code_is_left_out(self):
        call = "fs::remove_file(path);"
        for before, after in (
            ("#[cfg(test)]\nmod tests { fn f() { ", " } }"),
            ("#[cfg(all(test, unix))]\n#[allow(dead_code)]\nfn f(a: &str, b: u8) { ", " }"),
            ("fn g() { #[cfg(test)] ", " }"),
            ("fn g() { #[cfg(test)] { ", " } }"),
        ):
            with self.subTest(before=before):
                self.assertEqual(self.found(before + call + after), [])
                # What comes next counts again.
                self.assertEqual(len(self.found(before + call + after + f" fn h() {{ {call} }}")), 1)
        for gate in ("#[cfg(not(test))]", "#[cfg(any(test, unix))]", "#[cfg(unix)]"):
            with self.subTest(gate=gate):
                self.assertEqual(len(self.found(f"{gate}\nfn f() {{ {call} }}")), 1)

    def test_test_files_are_left_out(self):
        call = "fn f() { fs::remove_file(path); }"
        files = {path: call for path in (
            "apps/cli/tests/cli/tide.rs", "apps/cli/src/tide/tests.rs", "apps/desktop/tests/window/tide.rs",
            "apps/cli/src/wave/fault.rs", "apps/cli/src/wave/used.rs")}
        files["apps/cli/src/wave.rs"] = "#[cfg(test)]\nmod fault;\nmod used;"
        self.assertEqual(set(sources.calls(files)), {"apps/cli/src/wave/used.rs"})

    def test_paths_that_leave_a_folder_are_found(self):
        listed = {"src/wave.rs", "src/reef.rs", "crates/tide/Cargo.toml", "crates/tide/src/lib.rs",
                  "scripts/sand.py", "app/src/wave.rs", "app/src/main.rs", "app/Cargo.toml"}
        for path, text, found in (
            ("app/src/main.rs", '#[path = "../../src/wave.rs"]', {"src/wave.rs"}),
            ("app/src/deep/a.rs", 'include_str!("../../../src/wave.rs")', {"src/wave.rs"}),
            # From the package, as `CARGO_MANIFEST_DIR` and the scripts have it.
            ("app/src/deep/a.rs", 'concat!(env!("CARGO_MANIFEST_DIR"), "/../src/reef.rs")',
             {"src/reef.rs"}),
            ("app/check.sh", "python3 -B ../scripts/sand.py x", {"scripts/sand.py"}),
            ("app/Cargo.toml", 'tide = { path = "../crates/tide" }', {"crates/tide/"}),
            # The nearest file is meant, a folder counts only as a crate, and
            # some paths are only text.
            ("app/src/a.rs", 'include_str!("../src/wave.rs")', set()),
            ("app/src/a.rs", '"cd ../../crates/tide"', set()),
            ("app/src/a.rs", 'include_str!("../../src/none.rs")', set()),
            ("app/src/a.rs", '"../../../../src/wave.rs"', set()),
            ("src/wave.rs", 'include_str!("../src/reef.rs")', set()),
        ):
            with self.subTest(path=path, text=text):
                self.assertEqual(set(sources.outside("app", {path: text}, listed)), found)

    def test_paths_into_a_folder_are_found(self):
        listed = {"app/Cargo.toml", "app/src/main.rs", "src/app/tide.rs"}
        for path, text, found in (
            ("scripts/a.py", 'ROOT / "app/Cargo.toml"', {"app/Cargo.toml"}),
            ("scripts/a.py", '["./app/src/main.rs"]', {"app/src/main.rs"}),
            ("src/a.rs", 'include_str!("../app/Cargo.toml")', {"app/Cargo.toml"}),
            ("src/a.rs", 'open("src/app/tide.rs")', set()),
            ("src/a.rs", 'open("app/none.rs")', set()),
            ("app/src/a.rs", 'open("app/Cargo.toml")', set()),
        ):
            with self.subTest(path=path, text=text):
                self.assertEqual(set(sources.inside("app", {path: text}, listed)), found)

    def test_voice_code_and_what_it_uses_are_found(self):
        gate = '#[cfg(feature = "voice-local")]\n'
        files = {
            "apps/desktop/src/main.rs": gate + "mod reef;\nmod tide;",
            "apps/desktop/src/reef.rs": "use crate::{shell::Pearl, wave as w};\nfn f() { crate::sand::g() }",
            "apps/desktop/src/shell.rs": "", "apps/desktop/src/wave/mod.rs": "", "apps/desktop/src/sand.rs": "",
            "apps/desktop/src/tide.rs": "use crate::drift;", "apps/desktop/src/drift.rs": "",
            "apps/desktop/src/coast.rs": 'if cfg!(feature = "voice-integrated") {}',
            "apps/desktop/src/fixture.rs": '#[cfg(all(test, feature = "audio-fixtures"))]\nmod t {}',
            "apps/desktop/src/trial.rs": '#[cfg(feature = "window-trial")]\nmod t {}',
            "apps/desktop/src/Talk.swift": "", "apps/cli/src/main.rs": gate,
        }
        self.assertEqual(set(sources.voice(files)), {f"apps/desktop/src/{name}" for name in (
            "main.rs", "reef.rs", "shell.rs", "wave/mod.rs", "sand.rs", "coast.rs", "fixture.rs",
            "Talk.swift")})

    def test_voice_modules_are_found_in_folders_too(self):
        gate = '#[cfg(feature = "voice-local")]\n'
        files = {
            "apps/desktop/src/main.rs": "mod talk;\nmod ui;",
            "apps/desktop/src/talk/mod.rs": gate + "mod reef;",
            "apps/desktop/src/talk/reef.rs": "use crate::sand;", "apps/desktop/src/sand.rs": "",
            "apps/desktop/src/ui.rs": gate + "mod wave;", "apps/desktop/src/ui/wave.rs": "",
            "apps/desktop/src/ui/wave/deep.rs": "", "apps/desktop/src/wave.rs": "", "apps/desktop/src/reef.rs": "",
        }
        self.assertEqual(set(sources.voice(files)), {f"apps/desktop/src/{name}" for name in (
            "talk/mod.rs", "talk/reef.rs", "sand.rs", "ui.rs", "ui/wave.rs", "ui/wave/deep.rs")})

    def test_every_file_of_this_repository_is_read_to_its_end(self):
        # A quote or bracket read wrongly could hide the rest of a file.
        files = repository()
        plain = sources.calls(files)
        ended = sources.calls({path: text + "\nfn last() { fs::remove_file(path); }\n"
                               for path, text in files.items()})
        for path, lines in ended.items():
            self.assertEqual(len(lines), len(plain.get(path, [])) + 1, path)
        for path in ("apps/cli/src/main.rs", "crates/axio-engine/src/usage.rs", "apps/desktop/src/main.rs", "apps/desktop/src/changes.rs",
                     "crates/axio-io/src/process/unix/watcher.rs"):
            self.assertIn(path, ended)

    def test_risky_code_needs_a_mac_or_a_decision_that_it_does_not(self):
        files = repository()
        self.assertGreater(len(sources.calls(files)), 30)
        self.assertEqual(unlisted(files), [], "Add each file to RISKY in changes.py if a Mac does "
                                              "it in its own way, to SAME_ON_A_MAC here if not, or to "
                                              "EXCEPTIONS here with the reason why it is not risky.")

    def test_a_risky_file_on_no_list_is_noticed(self):
        for call in ("fs::remove_file(path)", "Command::new(git)", "child.kill()"):
            with self.subTest(call=call):
                text = f"fn f() {{ {call} }}"
                self.assertEqual(len(unlisted({"apps/cli/src/new_tide.rs": text})), 1)
                self.assertEqual(unlisted({"apps/cli/src/sessions.rs": text, "apps/cli/src/interrupt.rs": text}), [])
                # A new file beside one that is named has to be decided too.
                self.assertEqual(len(unlisted({"apps/cli/src/sessions/tide.rs": text})), 1)

    def test_no_exception_is_out_of_date(self):
        found = sources.calls(repository())
        for path in SAME_ON_A_MAC:
            with self.subTest(path=path):
                self.assertIn(path, found)
                self.assertFalse(is_risky(path) or path in EXCEPTIONS)
        for path, reason in EXCEPTIONS.items():
            with self.subTest(path=path):
                self.assertIn(path, found)
                self.assertFalse(is_risky(path))
                self.assertGreater(len(reason.split()), 5)


if __name__ == "__main__":
    unittest.main()
