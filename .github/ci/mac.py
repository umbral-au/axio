"""Find the changed lines that only a Mac can check.

`changes.py` uses this to ask for a Mac before a merge. It reads text, not
types. It sees code that only a Mac builds, code that names the difference
between a Mac and the others, statements that start or end a program, outside
packages and the parts of scripts and workflows for a Mac.

It cannot see shared code that behaves differently on a Mac, such as timing,
the size of text or a window, or a tool with other options. The run after the
merge finds that.

A function that only Mac code calls needs a `cfg` for the Mac of its own,
since Linux and Windows refuse unused code. So its lines are seen too.
"""

import functools
import posixpath
import re
from pathlib import PurePosixPath

import sources

# A `cfg` needs the short names in its strings, and a module its path.
PLAIN = re.compile(r'"[\w./-]*"')
GATE = re.compile(r"(?P<attribute>#(?P<inner>!)?\[\s*cfg(?:_attr)?|\bcfg!)\s*\(")
FILE = re.compile(r'\bpath\s*=\s*"([^"]+)"')
WORD = re.compile(r'\s*(?:(all|any|not)\s*\(|(\w+)(?:\s*=\s*("[^"]*"))?|([,)]))')
# desktop/build.rs sets these on a Mac only.
MAC_NAMES = {"axio_appkit", "axio_apple_voice"}
MAC_CONDITION = re.compile("macos|apple|axio_app")
# A Mac also builds this feature without the window trials, so code that only
# they use is unused there and nowhere else.
ALONE, WITH = '"navigation-trial"', '"window-trial"'

# Lines of a script or workflow that name the Mac, and jobs that run on one.
NAMES_MAC = re.compile(r"macos|darwin|xcrun|codesign|\bmac\b", re.IGNORECASE)
MAC_JOB = re.compile(r"macos|MAC_RUNNER|\bmac: true\b")
JOB = re.compile(r"^  [\w-]+:")
# These run on Linux only and name the Mac to decide about it.
LINUX_SCRIPTS = {f".github/ci/{name}.py" for name in ("changes", "gate", "mac", "privacy", "sources")}
# What a manifest can change without a new way to build something: names,
# versions, which the lockfile shows, and packages of this repository.
OWN = re.compile(
    r"""\s*(?:\#.*|\[(?:package|lints|(?:dev-|build-)?dependencies)\]|[\w-]+\ =\ "[^"]*"
    |[\w-]+\ =\ \{\ *path\ =\ "[^"]*"\ *\}|(?:edition|lints|version)\.workspace\ =\ true
    |publish\ =\ false|members\ =\ \[.*\]|"[\w./-]+",)?\s*""", re.VERBOSE)
LOCKED = re.compile(r"(?:source|checksum) = ")

# The endings of the files whose lines are read.
READ = {".lock", ".py", ".rs", ".sh", ".toml", ".yml"}


def is_test(path):
    source = PurePosixPath(path)
    return source.name == "tests.rs" or source.name.startswith("test_") or "tests" in source.parts


def blank(text):
    """The text without comments and long strings, with every letter still in its place."""
    def hide(match):
        if PLAIN.fullmatch(match[0]):
            return match[0]
        return re.sub(r"\S", " " if match[0].startswith("/") else "_", match[0])
    return sources.IGNORED.sub(hide, text)


def parse(code, at):
    """The predicate that starts at `at` as nested tuples, and where it ends."""
    found = WORD.match(code, at)
    if not found:
        raise ValueError(f"Could not read the condition {code[at:at + 60]!r}.")
    if found[4]:
        return None, found.end()
    if not found[1]:
        return (found[2], (found[3] or "").strip('"')), found.end()
    parts, at = [], found.end()
    while True:
        part, at = parse(code, at)
        if part is not None:
            parts.append(part)
        elif code[at - 1] == ")":
            return (found[1], parts), at


def possible(rule, system, test):
    """What the predicate can be on this system: true, false or, for a feature, both."""
    word, rest = rule
    if word == "not":
        return {not value for value in possible(rest[0], system, test)}
    if word in ("all", "any"):
        results = [possible(part, system, test) for part in rest]
        # One part alone can decide it this way, and all together the other.
        alone = word == "any"
        found = {alone} if any(alone in one for one in results) else set()
        return found | ({not alone} if all((not alone) in one for one in results) else set())
    known = {
        "test": test, "unix": system != "windows", "windows": system == "windows",
        "target_os": rest == system,
        "target_family": (rest == "windows") == (system == "windows"),
    }
    if word in known:
        return {known[word]}
    if word in MAC_NAMES or (word, rest) == ("target_vendor", "apple"):
        # Whether a Mac sets the first two depends on the build.
        return {False} if system != "macos" else {True} if rest else {True, False}
    return {True, False}


def only_mac(rule):
    """Whether this builds something on a Mac that neither Linux nor Windows builds."""
    return any(True in possible(rule, "macos", test)
               and not any(True in possible(rule, other, test) for other in ("linux", "windows"))
               for test in (False, True))


def separates(line):
    """Whether a line has a condition that sets the Mac apart, either way round."""
    if ALONE in line and WITH not in line:
        return True
    for gate in GATE.finditer(line):
        try:
            rule, _ = parse(line, gate.end())
        except ValueError:
            # It goes on in the next line, where only the names tell.
            return bool(MAC_CONDITION.search(line))
        if rule and (only_mac(rule) or only_mac(("not", [rule]))):
            return True
    return bool(re.search(r'^\s*(?:not\()?(?:target_os = "macos"|target_vendor = "apple"|axio_app\w+)',
                          line))


@functools.cache
def regions(path, text):
    """The first and last lines of the code that only a Mac builds, and the modules it alone has.

    A module is a path without its ending.
    """
    if "target_" not in text and "axio_app" not in text:
        return [], []
    code, found, modules = blank(text), [], []
    source = PurePosixPath(path)
    home = source.parent if source.name in ("mod.rs", "lib.rs", "main.rs") else source.with_suffix("")
    for gate in GATE.finditer(code):
        rule, end = parse(code, gate.end())
        if rule is None or not only_mac(rule):
            continue
        if gate["inner"] and not gate["attribute"].endswith("cfg_attr"):
            return [(1, code.count("\n") + 1)], []
        if gate["attribute"] == "cfg!":
            # `if cfg!(..) {` has a block. Anything else is the line itself.
            block = re.compile(r"[^{};,]*\{").match(code, end)
            if block and not code[:gate.start()].endswith("!"):
                end = sources.item_end(code, block.end() - 1)
        elif gate["attribute"].endswith("cfg_attr"):
            end = code.index("]", end)
        else:
            end = code.index("]", end) + 1
            start, file = end, None
            while attribute := sources.ATTRIBUTE.match(code, start):
                file = FILE.search(attribute[0]) or file
                start = attribute.end()
            if module := sources.MODULE.match(code, start):
                modules.append(posixpath.normpath(source.parent / file[1]).removesuffix(".rs")
                               if file else str(home / module[1]))
            end = sources.item_end(code, end)
        found.append(tuple(code.count("\n", 0, index) + 1 for index in (gate.start(), end - 1)))
    return found, modules


def parents(path):
    """The files that can declare this module or one around it."""
    for folder in list(PurePosixPath(path).parents)[:-1]:
        yield from (f"{folder}/{name}.rs" for name in ("mod", "lib", "main"))
        yield f"{folder}.rs"


def in_mac_module(path, read):
    """Whether only a Mac builds this file, because of a file that `read` returns."""
    for parent in parents(path):
        if parent == path or not (text := read(parent)):
            continue
        for module in regions(parent, text)[1]:
            if path == f"{module}.rs" or path.startswith(f"{module}/"):
                return True
    return False


def block(code, start):
    """The first `{` that no bracket around it holds, or the end."""
    depth = 0
    for index in range(start, len(code)):
        if depth == 0 and code[index] == "{":
            return index
        depth += (code[index] in "([{") - (code[index] in ")]}")
    return len(code)


def program_lines(path, text):
    """The lines of every statement that starts or ends a program, outside tests."""
    code, _ = sources.without_tests(path, text)
    found = set()
    for call in sources.STARTS.finditer(code):
        start = max(code.rfind(mark, 0, call.start()) for mark in ";{}") + 1
        start += len(code[start:]) - len(code[start:].lstrip())
        # Up to its block, if it has one.
        end = min(sources.item_end(code, call.start()), block(code, call.start()))
        found.update(range(code.count("\n", 0, start) + 1, code.count("\n", 0, end) + 2))
    return found


def rust(path, text, changed, read):
    code = blank(text).split("\n")
    changed = [line for line in changed if code[line - 1].strip()]
    if not changed:
        return None
    if in_mac_module(path, read):
        return f"Only a Mac builds `{path}`."
    built = regions(path, text)[0]
    for line in changed:
        if any(first <= line <= last for first, last in built) or separates(code[line - 1]):
            return f"`{path}` has code for the Mac in line {line}."
    if not is_test(path):
        starts = program_lines(path, text)
        for line in changed:
            if line in starts:
                return f"`{path}` starts or ends a program in line {line}."
    return None


def script(path, text, changed):
    lines = text.split("\n")
    jobs = [index for index, line in enumerate(lines, 1) if JOB.match(line)]
    for number in changed:
        line = lines[number - 1]
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if NAMES_MAC.search(line):
            return f"`{path}` names the Mac in line {number}."
        if path.endswith(".yml"):
            first = max((job for job in jobs if job <= number), default=number)
            last = min((job for job in jobs if job > number), default=len(lines) + 1)
            job = "\n".join(line for line in lines[first - 1:last - 1]
                            if not line.lstrip().startswith("#"))
            if MAC_JOB.search(job):
                return f"`{path}` changes a job on a Mac in line {number}."
    return None


def reason(path, text, changed, read):
    """Why one of the changed lines of this text needs a Mac, or None.

    `read` returns the text of another file at the same commit, or None.
    """
    name, changed = PurePosixPath(path).name, sorted(changed)
    if path.endswith(".rs"):
        return rust(path, text, changed, read)
    lines = text.split("\n")
    if name == "Cargo.lock":
        found = any(LOCKED.match(lines[line - 1]) for line in changed)
        return f"`{path}` changes an outside package." if found else None
    if name == "Cargo.toml":
        for line in changed:
            if not OWN.fullmatch(lines[line - 1]):
                return f"`{path}` changes how packages are built in line {line}."
        return None
    if path.endswith((".yml", ".sh", ".py")) and not is_test(path) and path not in LINUX_SCRIPTS:
        return script(path, text, changed)
    return None
