"""Find Desktop's tests that local voice adds or changes.

The other tests run without local voice, so the job for local voice leaves them
to the job beside it and runs only those that `voice_tests` in `check.sh` names.
`test_voice_tests.py` makes sure that it names each test found here.

Like `sources.py` this reads text, not types. In doubt it finds a test too many.
"""

import posixpath
import re
from pathlib import PurePosixPath
from typing import NamedTuple

from sources import IGNORED, home

APP = "apps/desktop/src/main.rs"
SOURCES = "apps/desktop/src/"
FEATURE = re.compile(r'\bfeature\s*=\s*"(?:voice|audio)-')
# What stands under this isn't there without local voice. An `any(` or `not(` in it leaves that open.
ONLY_WITH = re.compile(r'#\[cfg\((?!.*\b(?:any|not)\()[^\]]*\bfeature\s*=\s*"(?:voice|audio)-', re.DOTALL)
# Every build of the tests has this.
EITHER_WAY = re.compile(r"\bany\(\s*test\b[^()]*\)")
# The semicolon in `[u8; 2]` ends nothing, and `const fn`, `*const` and `'static` name no constant.
TOKEN = re.compile(r"#!?\[[^\]]*\]|\b(?P<kind>mod|fn|(?<![*'])(?:const|static)(?!\s+(?:fn|unsafe)\b))"
                   r"\s+(?P<name>\w+)|[(){}]|;(?![^][;{}]*\])")
# What a file or module says about itself, before anything else.
INNER = re.compile(r"(?:\s*#!\[[^\]]*\])*")
# Also `cfg_attr(windows, test)`, but not the condition in `cfg_attr(all(windows, test), …)`.
TEST = re.compile(r"#\[(?:cfg_attr\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*,\s*)?(?:\w+::)*test\b")
ONLY_TESTS = re.compile(r"\bcfg\(.*\btest\b", re.DOTALL)
PATH = re.compile(r'\bpath\s*=\s*"([^"]+)"')
# Local voice changes these as well, but no test outside `voice` can tell.
UNSEEN = {
    # They differ in a chat with a local reply. A test that makes one names the feature.
    "chats/chat.rs": {"has_messages", "label", "questions"},
    "transcript.rs": {"blocks"},
    "work/queue.rs": {"launch"},
    # They need the window, which these tests don't have. Other functions have the same names.
    "main.rs": {"main", "new", "prepare"},
    "changes/commands.rs": {"ready"},
    "terminal/commands.rs": {"ready"},
    "turns.rs": {"ready"},
    # Only the tests in `voice` and `local` use them. Other functions have the same names.
    "local/audio.rs": {"open"},
    "voice.rs": {"cancel", "event", "message"},
    # The test of all commands uses it too, and `check.sh` names that one.
    "voice/commands.rs": {"rules"},
    # It also keeps local models out of the project's folder, which only `local` reads.
    "project.rs": {"with_files"},
}


class Item(NamedTuple):
    """A module, function or constant. It starts with its attributes, and `file` says that its code is elsewhere."""
    kind: str
    name: tuple
    attributes: str
    start: int
    end: int
    file: bool


def without_text(text):
    """The code with spaces for comments and strings, so that each place stays the same."""
    return IGNORED.sub(lambda match: re.sub(r"[^\n]", " ", match[0]), text)


def items(text):
    found, around = [], []
    start = item = None
    # How deep in a function's parameters. A bracket in there takes a value apart and starts no body.
    deep = 0
    for token in TOKEN.finditer(without_text(text)):
        if token[0].startswith("#!"):
            continue
        if token[0].startswith("#"):
            start = token.start() if start is None else start
        elif token["kind"] and not (item and token["kind"] in ("const", "static")):
            start = token.start() if start is None else start
            modules = [one[1][-1] for one in around if one and one[0] == "mod"]
            item = token["kind"], (*modules, token["name"]), text[start:token.start()], start
            deep = 0
        elif token[0] in "()":
            deep += 1 if token[0] == "(" else -1
        elif item and item[0] == "fn" and deep > 0:
            continue
        elif token[0] == "{":
            around.append(item)
            start = item = None
        else:
            closed = around.pop() if token[0] == "}" else item
            if closed:
                found.append(Item(*closed, token.end(), token[0] == ";"))
            start = item = None
    if around:
        raise ValueError("A bracket was read wrongly.")
    return found


def inner(text, start=0):
    """The attributes at the start of a file, or of a module's body, which stand for all of it."""
    return text[slice(*INNER.match(without_text(text), start).span())]


def places(text):
    """Where the code names the feature and the tests are not built the same without it."""
    code = without_text(text)
    either_way = [match.span() for match in EITHER_WAY.finditer(text)]
    return [match.start() for match in FEATURE.finditer(text) if code[match.start()] != " "
            and not any(start < match.start() < end for start, end in either_way)]


def changed(files):
    """The app's functions and constants that local voice changes, each as its file and name.

    One that exists only with local voice isn't among them, because a test that
    uses it can't be built without the feature either.
    """
    found = set()
    for path, text in files.items():
        if not path.startswith(SOURCES) or not (named := places(text)):
            continue
        for one in items(text):
            if one.kind == "mod" or TEST.search(one.attributes):
                continue
            only_with = any(ONLY_WITH.match(own) for own in re.findall(r"#\[[^\]]*\]", one.attributes))
            if not only_with and any(one.start <= place < one.end for place in named):
                found.add((path.removeprefix(SOURCES), one.name[-1]))
    return found


def tests(files):
    """Each test of the app by the name that Cargo gives it, and whether it needs local voice.

    It does if it or a module around it names the feature or something that the
    feature changes, or if other code of the test module that it belongs to does.
    What it reaches through another function of the app isn't followed. `files`
    maps paths to text.
    """
    read = set()
    names = "|".join(sorted({name for path, name in changed(files) if name not in UNSEEN.get(path, ())}))
    uses = re.compile(rf"(?<!\bfn )\b(?:{names or '(?!)'})\b")

    def walk(path, name, folder, voice, only_tests):
        """The tests from this file on, and whether code beside them names the feature."""
        read.add(path)
        text = files[path]
        named, inside = places(text) + [use.start() for use in uses.finditer(without_text(text))], items(text)
        within = lambda one: [place for place in named if one.start <= place < one.end]
        functions = [one for one in inside if one.kind == "fn" and TEST.search(one.attributes)]
        beside = set(named) - {place for one in functions for place in within(one)}
        found = {"::".join(name + one.name): voice or bool(within(one)) for one in functions}
        helped = only_tests and bool(beside)
        for one in inside:
            if one.kind != "mod":
                continue
            if one.file:
                chosen = PATH.search(one.attributes)
                paths = [posixpath.normpath(PurePosixPath(path).parent / chosen[1])] if chosen else [
                    f"{folder.joinpath(*one.name)}{end}" for end in (".rs", "/mod.rs")]
                target = next((option for option in paths if option in files), paths[0])
                attributes = one.attributes + inner(files[target])
            else:
                body = without_text(text).index("{", one.start + len(one.attributes)) + 1
                attributes = one.attributes + inner(text, body)
            gated = bool(FEATURE.search(EITHER_WAY.sub("", attributes)))
            alone = bool(ONLY_TESTS.search(attributes))
            if one.file:
                more, helps = walk(target, name + one.name, PurePosixPath(target).parent if chosen else home(target),
                                   voice or gated, only_tests or alone)
                found |= more
            else:
                helps = alone and any(one.start <= place < one.end for place in beside)
            if gated or alone and helps:
                start = "::".join(name + one.name) + "::"
                found |= {test: True for test in found if test.startswith(start)}
            helped |= only_tests and helps
        return found, helped

    found, _ = walk(APP, (), home(APP), False, False)
    if missed := [path for path in files if path.startswith((SOURCES, "apps/desktop/tests/"))
                  and path not in read and places(files[path])]:
        raise ValueError(f"No module of the app leads to {', '.join(missed)}.")
    return found
