"""Check names shared across files without building or running the programs."""
from functools import cache
from pathlib import Path
import posixpath
import re
import subprocess
import unittest
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[2]
TRACKED = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT, text=True)
FILES = {Path(p) for p in TRACKED.split("\0") if p and (ROOT / p).is_file()}
PATHS = FILES | {parent for path in FILES for parent in path.parents}
RUST = {p: (ROOT / p).read_text(encoding="utf-8") for p in FILES if p.suffix == ".rs"}
FOLDERS = "chats dictionary drafts model notifications preferences queues recent speech worktrees".split()


def headings(text):
    """GitHub keeps each space, even on both sides of discarded punctuation."""
    used = set()
    for title in re.findall(r"(?m)^ {0,3}#{1,6} +(.+)", text):
        title = re.sub(r"\[([^]]+)\]\([^)]+\)", r"\1", title)
        base = re.sub(r"[^\w -]", "", title.strip().lower()).replace(" ", "-")
        slug = base
        number = 0
        while slug in used:
            number += 1
            slug = f"{base}-{number}"
        used.add(slug)
    return used


class Documents(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # Examples inside fenced code are neither links nor headings.
        fence = re.compile(r"(?ms)^ *(`{3,}|~{3,})[^\n]*\n.*?^ *\1 *$")
        cls.docs = {p: fence.sub("", (ROOT / p).read_text(encoding="utf-8"))
                    for p in FILES if p.suffix == ".md"}
        cls.anchors = {p: headings(text) for p, text in cls.docs.items()}

    def check_link(self, source, target, fragment):
        if target not in PATHS:
            self.fail(f"{source} links to missing {target}. Update the link or restore the file.")
        if fragment and fragment not in self.anchors.get(target, set()):
            self.fail(f"{source} needs {target}#{fragment}. Restore the heading or update the link.")

    def test_links(self):
        for path, text in self.docs.items():
            document = Path("CHANGELOG.md") if path.parent == Path("changelog.d") else path
            text = re.sub(r"`[^`\n]*`", "", text)
            for link in re.findall(r"(?m)(?:\]\(|^ *\[[^]]+\]: +)<?([^>\s)]+)", text):
                url = urlsplit(link)
                if not url.scheme and not url.netloc:
                    target = document.parent / unquote(url.path) if url.path else document
                    target = Path(posixpath.normpath(target.as_posix()))
                    self.check_link(path, target, unquote(url.fragment))

    def test_the_manual_check_reports_each_missing_path_and_line(self):
        from references import missing_paths
        example = "A `src/old.rs` file.\n`src/*.rs` and `desktop/drafts`.\nSee `tests/old.rs`."
        self.assertEqual(list(missing_paths(Path("guide.md"), example)), [
            "guide.md:1: Update the missing path src/old.rs.",
            "guide.md:3: Update the missing path tests/old.rs.",
        ])

    def test_paths_in_prose(self):
        # Only literal repository paths. Leave out commands, line numbers,
        # patterns, example projects, build output and proposals for new crates.
        literal = re.compile(r"`(?:\./)?((?:src|crates|desktop|scripts|tests|docs|\.github)/[\w./-]*)`")
        for path, text in self.docs.items():
            if path == Path("docs/decisions.md"):  # Historical paths.
                continue
            for name in literal.findall(text):
                target = Path(name)
                if len(target.parts) > 1 and target.parts[0] == "desktop" and target.parts[1] in (
                        *FOLDERS, "target"):
                    continue
                if name.startswith("src/") and path.parts[0] == "desktop":
                    continue  # The editor guide uses paths in the reader's project.
                if path == Path("docs/target-architecture.md") and target.parent == Path("crates"):
                    continue
                if name.startswith("src/") and path.parts[0] == "crates":
                    target = Path(*path.parts[:2]) / target
                if target not in PATHS:
                    self.fail(f"{path} names missing {target}. Update the path in backticks.")

    def test_headings_used_outside_the_docs(self):
        readme = self.docs[Path("README.md")].splitlines()
        for title in ("Choose a model", "Work in a session", "Sessions", "Run one task",
                      "Usage and cost", "Settings and project trust", "Try it on real work",
                      "Development", "Licence"):
            if f"## {title}" not in readme:
                self.fail(f"The website splits README.md at '## {title}'. Restore that exact line.")
        for anchor in ("verify-a-download", "the-macos-quarantine-flag"):
            self.check_link("The download guide", Path("docs/alpha.md"), anchor)
        for path in FILES:
            if path.parts[0] not in ("scripts", "desktop") or path.name.startswith("test_"):
                continue
            if path.suffix not in (".py", ".sh", ".rs", ".swift", ".m"):
                continue
            text = (ROOT / path).read_text(encoding="utf-8")
            for doc, anchor in re.findall(r"(?:/axio|(?:\{base\}/)?([\w./-]+\.md))#([\w-]+)", text):
                self.check_link(path, Path(doc or "README.md"), anchor)


# Follow Rust's mod declarations, including #[path] and inline modules.
# The indentation and closing brace are those of cargo fmt.
MODULE = re.compile(r'(?m)^(?:#\[path = "([^"]+)"\]\n)?(?:pub(?:\([^)]*\))? )?'
                    r'mod (\w+)(?:;| \{\n((?s:.*?))^\})')


def tests(path, text, folder):
    yield from re.findall(r"(?m)^#\[test\]\n(?:#\[.*\]\n)*fn (\w+)\(", text)
    for override, name, inline in MODULE.findall(text):
        if inline:
            nested = tests(path, re.sub("^    ", "", inline, flags=re.M), folder / name)
        else:
            child = folder / f"{name}.rs"
            if override:
                child = Path(posixpath.normpath((path.parent / override).as_posix()))
            elif child not in RUST:
                child = folder / name / "mod.rs"
            if child not in RUST:
                continue
            nested = tests(child, RUST[child], folder / name)
        for test in nested:
            yield f"{name}::{test}"


@cache
def suite(root):
    return set(tests(root, RUST[root], root.parent))


def binary(path):
    """A unit test runs its own crate. Each integration test has its own binary."""
    for parent in reversed(path.parents):
        if parent.name == "src":
            return parent / ("lib.rs" if parent / "lib.rs" in RUST else "main.rs")
        if parent.name == "tests":
            name = path.relative_to(parent).parts[0]
            if name.endswith(".rs"):
                return path
            root = parent / f"{name}.rs"
            return root if root in RUST else parent / name / "main.rs"


def children(path, code):
    # Command.args, Command.arg, and the two tests that put the filter in a local.
    for args in re.findall(r"\.args\(\[([^]]+)\]\)", code):
        if '"--exact"' not in args and '"--test-threads=1"' not in args:
            continue
        name = next(arg.strip() for arg in args.split(",") if not arg.strip().startswith('"--'))
        if name == "helper":  # again() below
            continue
        if not name.startswith('"'):
            name = re.search(rf'let {name} = ("[^"]+");', code)[1]
        yield name.strip('"'), '"--exact"' in args
    for name in re.findall(r'\.arg\("--exact"\)\s*\.arg\("([^"]+)"\)', code):
        yield name, True
    # The CLI test's stand-in scripts and calls to again() supply the name.
    for call, script in re.findall(r'\bagain\("([\w:]+)"\)|(\w[\w:]*) \{options\}', code):
        yield call or script, True
    # The process tests pass the last component to one of two helper() functions.
    for scratch, name in re.findall(r'\bhelper\((&scratch, )?"(\w+)"\)', code):
        module = "dialogue" if scratch else "common"
        helper = RUST[path.parent / f"{module}.rs"]
        prefix = re.search(r'([\w:]+::)\{name\}', helper)[1]
        yield prefix + name, True


class Programs(unittest.TestCase):
    def check_name(self, path, root, name, exact):
        if root not in RUST:
            self.fail(f"{path} selects tests in missing {root}. Check the package and test target.")
        names = suite(root)
        matched = name in names if exact else any(name in test for test in names)
        if not matched:
            self.fail(f"{path} selects no test in {root}. Update the module or test name '{name}'.")

    def test_child_processes(self):
        for path, code in RUST.items():
            for name, exact in children(path, code):
                self.check_name(path, binary(path), name, exact)

    def test_cargo_filters(self):
        for path in FILES:
            if path != Path("desktop/check.sh") and path.parent != Path(".github/workflows"):
                continue
            text = (ROOT / path).read_text(encoding="utf-8").replace("\\\n", " ")
            for args in re.findall(r"\bcargo test (.*)", text):
                before, _, after = args.partition(" -- ")
                package = re.search(r"-p (\S+)", before)
                root = Path("crates", package[1], "src/lib.rs") if package else Path("desktop/src/main.rs")
                before = re.sub(r"(?:--features|-p) \S+", "", before)
                for name in before.split():
                    if not name.startswith("-"):
                        self.check_name(path, root, name, "--exact" in after)
                for name in re.findall(r"--skip (\S+)", after):
                    self.check_name(path, Path("desktop/dictation/tests/engine.rs"), name, True)

    def test_saved_data_folders(self):
        found = [name for path, code in RUST.items() if path.parts[0] == "desktop"
                 for name in re.findall(r'\bLocation\(\s*"([^"]+)"', code)]
        # Two stores use recent, two use worktrees and a recovery test names queues.
        expected = [f"desktop/{name}" for name in (*FOLDERS, "recent", "worktrees", "queues")]
        self.assertCountEqual(found, expected, "Restore the original folders so saved data stays accessible.")

    def test_window_options(self):
        window = Path("desktop/tests/window")
        program = "\n".join(RUST[window / name] for name in ("runner.rs", "trial.rs"))
        trials = "\n".join((ROOT / p).read_text(encoding="utf-8") for p in FILES
                           if p.is_relative_to(window) and p.suffix == ".py")
        known = set(re.findall(r'"(--test-[\w-]+)"', program))
        used = set(re.findall(r'(?<!== )"(--test-[\w-]+)"', trials))
        for template in re.findall(r'f"(--test-[\w-]+\{kind\})"', trials):
            used.update(template.format(kind=k) for k in re.findall(r'remove_worktrees\("(\w+)"', trials))
        if known - used:
            self.fail(f"Add a window trial for {sorted(known - used)}.")
        if used - known:
            self.fail(f"The window program does not handle {sorted(used - known)}. Check the trial options.")
