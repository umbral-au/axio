"""Check names shared across files without building or running the programs."""
from functools import cache
from pathlib import Path
import posixpath
import re
import unittest
from urllib.parse import unquote, urlsplit

from references import DESKTOP, FILES, PATHS, ROOT, SAVED, documents, missing_paths

RUST = {p: (ROOT / p).read_text(encoding="utf-8") for p in FILES if p.suffix == ".rs"}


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
        cls.docs = dict(documents())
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
        example = "Move `src/old.rs` to `src/new.rs`.\n`src/*.rs` and `desktop/drafts`.\nSee `tests/old.rs`."
        self.assertEqual(list(missing_paths(Path("guide.md"), example, {Path("src/new.rs")})), [
            "guide.md:1: Update the missing path src/old.rs.",
            "guide.md:3: Update the missing path tests/old.rs.",
        ])

    def test_headings_used_outside_the_docs(self):
        readme = self.docs[Path("README.md")].splitlines()
        for title in ("Choose a model", "Work in a session", "Sessions", "Run one task",
                      "Usage and cost", "Settings and project trust", "Try it on real work",
                      "Development", "Licence"):
            if f"## {title}" not in readme:
                self.fail(f"The website splits README.md at '## {title}'. Restore that exact line.")
        for name, anchors in {
            "README.md": ("install-the-alpha", "axio-desktop-on-a-mac", "update-go-back-or-remove",
                          "sign-in-with-chatgpt"),
            "docs/alpha.md": ("verify-a-download", "the-macos-quarantine-flag"),
        }.items():
            for anchor in anchors:
                self.check_link("A page outside this repository", Path(name), anchor)
        for path in FILES:
            if path.name.startswith("test_") or "tests" in path.parts:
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
            # A file named by #[path] looks for its own modules beside itself.
            nested = tests(child, RUST[child], child.parent if override else folder / name)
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


def unread(path, code):
    """Whether a test starts one by name in a form that children() doesn't know."""
    return '"--exact"' in code and not any(children(path, code))


class Programs(unittest.TestCase):
    def check_name(self, path, root, name, exact):
        if root not in RUST:
            self.fail(f"{path} selects tests in missing {root}. Check the package and test target.")
        names = suite(root)
        matched = name in names if exact else any(name in test for test in names)
        if not matched:
            self.fail(f"{path} selects no test in {root}. Update the module or test name '{name}'.")

    def test_child_processes(self):
        self.assertTrue(unread(Path("src/lib.rs"), 'let only = "--exact"; run.arg(only).arg(name);'))
        for path, code in RUST.items():
            if unread(path, code):
                self.fail(f"{path} starts a test in a form this check can't read. Teach it to children().")
            for name, exact in children(path, code):
                self.check_name(path, binary(path), name, exact)

    def test_cargo_filters(self):
        for path in FILES:
            if path != DESKTOP / "check.sh" and path.parent != Path(".github/workflows"):
                continue
            text = (ROOT / path).read_text(encoding="utf-8").replace("\\\n", " ")
            for args in re.findall(r"\bcargo test (.*)", text):
                before, _, after = args.partition(" -- ")
                package = re.search(r"-p (\S+)", before)
                root = Path("crates", package[1], "src/lib.rs") if package else DESKTOP / "src/main.rs"
                before = re.sub(r"(?:--features|-p) \S+", "", before)
                for name in before.split():
                    if not name.startswith("-"):
                        self.check_name(path, root, name, "--exact" in after)
                for name in re.findall(r"--skip (\S+)", after):
                    self.check_name(path, DESKTOP / "dictation/tests/engine.rs", name, True)

    def test_saved_data_keeps_its_folders_and_files(self):
        found = {pair for code in RUST.values() for pair in re.findall(r'\bLocation\(\s*"([^"]+)",\s*"([^"]+)"', code)}
        self.assertEqual(found, {(f"desktop/{folder}", file) for folder, file in SAVED},
                         "Restore the original names so saved data stays accessible.")

    def test_a_development_app_knows_what_its_engine_is_built_from(self):
        # build.sh asks Git whether these changed. A path that leads nowhere never does.
        build = (ROOT / DESKTOP / "build.sh").read_text(encoding="utf-8")
        named = [Path(p) for p in re.search(r"git diff --quiet HEAD -- (.+); then", build)[1].split()]
        self.assertEqual([p for p in named if p not in PATHS], [], "Correct or remove these paths in build.sh.")
        sources = [p for p in FILES if not p.is_relative_to(DESKTOP) and "tests" not in p.parts
                   and (p.suffix == ".rs" or p.name in ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml"))]
        self.assertGreater(len(sources), 100)
        self.assertEqual([p for p in sources if not any(p.is_relative_to(n) for n in named)], [],
                         "Add these sources of the engine to the list in build.sh.")

    def test_dependabot_looks_into_folders_that_exist(self):
        text = (ROOT / ".github/dependabot.yml").read_text(encoding="utf-8")
        looked = re.findall(r"package-ecosystem: (\S+)\n +directory: /(\S*)\n", text)
        self.assertEqual({Path(folder) for kind, folder in looked if kind == "cargo"},
                         {p.parent for p in FILES if p.name == "Cargo.lock"})

    def test_window_options(self):
        window = DESKTOP / "tests/window"
        program = "\n".join(RUST[window / name] for name in ("runner.rs", "trial.rs", "reopen.rs"))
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
