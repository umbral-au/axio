"""Find Rust code that deletes, overwrites, renames, starts or ends something.

`test_sources.py` uses this to keep the risky list in `changes.py`
complete. It reads text, not types, so it sees direct calls only. A call
through a function of another file counts there.

`changes.py` uses it to find the files that Desktop reads from the engine,
and `test_changes.py` those the other way round and the files with voice
code.
"""

import posixpath
import re
from pathlib import PurePosixPath

# Comments, and strings that may hold braces or the name of a call.
IGNORED = re.compile(
    r'''//[^\n]*|/\*.*?\*/|\bb?r(?P<hashes>#*)".*?"(?P=hashes)|b?"(?:\\.|[^"\\])*"'''
    r"""|b?'(?:\\.[^']*|[^'\\])'""", re.DOTALL)
TEST_ONLY = re.compile(r"#\[cfg\((?:test|all\(test\b[^\]]*)\)\]")
ATTRIBUTE = re.compile(r"\s*#\[[^\]]*\]")
MODULE = re.compile(r"\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;")
CALLS = re.compile(
    # A method such as `editor.kill(range)` is not one of these functions, and
    # neither is the line that defines one.
    r"(?<![.\w])(?<!fn )(?:"
    # Rust's own names, then those of Unix and Windows.
    r"remove_file|remove_dir|remove_dir_all|rename|Command::new|process::run"
    r"|fork|forkpty|execv\w*|posix_spawnp?|kill|killpg|unlink|unlinkat|rmdir"
    r"|renameat|renameat2|renamex_np|renameatx_np"
    # These empty a file that exists.
    r"|fs::write|File::create|ftruncate"
    r"|(?:DeleteFile|RemoveDirectory|MoveFile|ReplaceFile|CreateProcess|ShellExecute)\w*"
    r"|TerminateProcess|TerminateJobObject"
    r")\s*\("
    # Text has a `truncate` too, but takes a length.
    r"|\.truncate\s*\(\s*true\b|\.set_len\s*\("
    # A child process that another function prepared.
    r"|\.(?:spawn|exec|kill)\s*\(\s*\)"
    # The runtime's own ways to start one.
    r"|\.(?:run_process|run_process_keeping|watch_process|start_process|run_child)\s*\(")


def test_only_end(code, start):
    """Where the item behind a test-only attribute ends. In doubt too early, never too late."""
    while attribute := ATTRIBUTE.match(code, start):
        start = attribute.end()
    depth = 0
    for index in range(start, len(code)):
        mark = code[index]
        if mark in "([{":
            depth += 1
        elif mark in ")]}":
            depth -= 1
            if depth < 0:
                return index
            if depth == 0 and mark == "}":
                return index + 1
        elif depth == 0 and mark in ";,":
            return index + 1
    return len(code)


def home(path):
    """The folder where the modules of this file are."""
    source = PurePosixPath(path)
    return source.parent if source.name in ("mod.rs", "lib.rs", "main.rs") else source.with_suffix("")


def without_tests(path, text):
    """The code without comments, strings and test-only items, and the test-only modules."""
    code = IGNORED.sub(lambda match: "\n" * match[0].count("\n") or " ", text)
    modules = []
    while found := TEST_ONLY.search(code):
        start = found.end()
        while attribute := ATTRIBUTE.match(code, start):
            start = attribute.end()
        if module := MODULE.match(code, start):
            modules.append(str(home(path) / module[1]))
        end = test_only_end(code, found.end())
        code = code[:found.start()] + "\n" * code.count("\n", found.start(), end) + code[end:]
    return code, modules


def calls(sources):
    """The lines with such calls in each file, for a mapping of paths to Rust text."""
    read = {path: without_tests(path, text) for path, text in sources.items()}
    tests = {module + end for _, modules in read.values() for module in modules
             for end in (".rs", "/mod.rs")}
    found = {}
    for path, (code, _) in read.items():
        if path in tests or path.endswith("/tests.rs") or "tests" in PurePosixPath(path).parts:
            continue
        lines = [f"{path}:{code.count(chr(10), 0, match.start()) + 1} {match[0]}"
                 for match in CALLS.finditer(code)]
        if lines:
            found[path] = lines
    return found


def outside(folder, files, listed):
    """The files that `folder` reads from elsewhere, and its crates there with a final slash.

    `files` maps paths to text and `listed` names every file.
    """
    found = set()
    pending = [folder]
    while pending:
        for target in direct_reads(pending.pop(), files, listed):
            if target not in found and not target.startswith(f"{folder}/"):
                found.add(target)
                if target.endswith("/"):
                    pending.append(target[:-1])
    return found


def direct_reads(folder, files, listed):
    """Direct reads, including the path dependencies in this package's manifest."""
    for path, text in files.items():
        if not path.startswith(f"{folder}/"):
            continue
        for match in re.finditer(r"(?:\.\./)+[\w./-]+", text):
            # From the file itself, or from its package or script further up.
            # The nearest one that exists is meant.
            for start in PurePosixPath(path).parents:
                if not start.is_relative_to(folder):
                    break
                target = posixpath.normpath(start / match[0])
                if path.endswith("/Cargo.toml") and f"{target}/Cargo.toml" in listed:
                    target += "/"
                elif target not in listed:
                    continue
                if not target.startswith(f"{folder}/"):
                    yield target
                break


def inside(folder, files, listed):
    """The files in `folder` that files elsewhere name from the root of the repository."""
    named = re.compile(rf"(?<![\w./-])(?:\.{{1,2}}/)*({re.escape(folder)}/[\w./-]+)")
    return {match[1] for path, text in files.items() if not path.startswith(f"{folder}/")
            for match in named.finditer(text) if match[1] in listed}


VOICE = re.compile(r'\bfeature\s*=\s*"(?:voice|audio)-')
VOICE_MODULE = re.compile(r'#\[cfg\([^\]]*\bfeature\s*=\s*"voice-[^\]]*\]\s*mod\s+(\w+)\s*;')
USE = re.compile(r"\bcrate::(?:(\w+)|\{([^;]*)\};)")


def voice(files):
    """Desktop's files with code for its local voice features, each with the reason.

    That is Swift, Rust that names such a feature, whole modules behind one and
    the modules that those use.
    """
    found = {path: "is Swift" for path in files
             if path.startswith("apps/desktop/") and path.endswith(".swift")}
    found |= {path: "names a voice feature" for path, text in files.items()
              if path.startswith("apps/desktop/") and path.endswith(".rs") and VOICE.search(text)}

    def of(module):
        return [path for path in files if path == f"{module}.rs" or path.startswith(f"{module}/")]

    modules = [home(path) / name for path, text in files.items()
               if path.startswith("apps/desktop/src/") and path.endswith(".rs")
               for name in VOICE_MODULE.findall(text)]
    for module in modules:
        for path in of(module):
            found[path] = "is built only with voice"
            for one, group in USE.findall(files[path]):
                # Only the first name of each entry in a group is a module.
                names = [one] if one else re.findall(r"(?:^|,)\s*(\w+)", re.sub(r"\{.*?\}", "", group))
                for name in names:
                    for used in (f"apps/desktop/src/{name}.rs", f"apps/desktop/src/{name}/mod.rs"):
                        if used in files:
                            found.setdefault(used, f"is used by {path}")
    return found
