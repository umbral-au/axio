"""Write the licences of the open-source software inside a release program.

    python3 scripts/notices.py axio
    python3 scripts/notices.py axio-desktop axio

The first is for the command, the second for the Mac app, which holds both.
The list comes from the locked dependencies on one platform and from the Rust
standard library of the pinned toolchain. Each licence is copied word for word
from the package. Anything without a licence text, or under a licence that
nobody has approved here, stops the script.
"""
import argparse
import html
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import textwrap

ROOT = Path(__file__).resolve().parents[1]
NAME = "THIRD-PARTY-NOTICES.txt"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
FOLDERS = {"axio": ROOT, "axio-desktop": ROOT / "apps/desktop"}
# Each lets a program that includes the code ship under Axio's own licence.
# MPL-2.0 also asks for a link to the unchanged source, which every entry has.
APPROVED = {"0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "CC0-1.0", "ISC",
            "MIT", "MPL-2.0", "Unicode-3.0", "Unlicense", "Zlib"}
LICENCE = re.compile(r"(un)?licen[cs]e|copying", re.IGNORECASE)
CREDIT = re.compile(r"copyright|notice|authors|patents|third.?party", re.IGNORECASE)
# Copies for projects whose packages leave a licence out, named OWNER-REPOSITORY.
SUPPLIED = ROOT / "scripts/licences"
# The standard library's own parts. Every other library in it needs an entry.
STANDARD = {"alloc", "compiler_builtins", "core", "panic_abort", "panic_unwind", "proc_macro",
            "profiler_builtins", "rustc_std_workspace_alloc", "rustc_std_workspace_core",
            "rustc_std_workspace_std", "std", "std_detect", "sysroot", "test", "unwind"}
INTRODUCTION = """Third-party notices

Axio is licensed under the Apache License 2.0. This program also includes the
open-source software listed here, each part under its own licence. The list
gives each part's licence and where to find its source, which Axio uses
unchanged. The licence texts follow, word for word.
"""


def run(folder, *args):
    # The pinned toolchain in `folder` decides, not one chosen by a caller.
    env = {k: v for k, v in os.environ.items() if k != "RUSTUP_TOOLCHAIN"}
    return subprocess.run(args, cwd=folder, env=env, check=True, stdout=subprocess.PIPE,
                          encoding="utf-8").stdout


def host():
    lines = run(ROOT, "rustc", "-vV").splitlines()
    return next(line.split(": ")[1] for line in lines if line.startswith("host: "))


def approved(expression, licences=APPROVED):
    """Whether these licences alone satisfy a package's licence expression."""
    words = re.findall(r"[()/]|[\w.+-]+", re.sub(r"\s+WITH\s+[\w.-]+", "", expression or ""))
    operators = {"(": "(", ")": ")", "/": "or", "OR": "or", "AND": "and"}
    try:
        # Only these operators and True or False reach eval.
        return bool(eval(" ".join(operators.get(word, str(word in licences)) for word in words), {}))
    except SyntaxError:
        return False


def read(path):
    data = path.read_bytes()
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        # Some older texts have the curly quotes of Windows.
        text = data.decode("cp1252")
    return text.replace("\r\n", "\n").strip("\n")


def packages(program, target):
    """Every published package that the program's own code depends on."""
    data = json.loads(run(FOLDERS[program], "cargo", "metadata", "--locked", "--offline",
                          "--format-version", "1", "--filter-platform", target))
    found = {package["id"]: package for package in data["packages"]}
    links = {node["id"]: node["deps"] for node in data["resolve"]["nodes"]}
    todo = [key for key, package in found.items() if package["name"] == program]
    seen = set(todo)
    while todo:
        for link in links[todo.pop()]:
            if link["pkg"] not in seen and any(kind["kind"] is None for kind in link["dep_kinds"]):
                seen.add(link["pkg"])
                todo.append(link["pkg"])
    return [found[key] for key in seen if found[key]["source"]]


def texts(package):
    """The package's licence texts, or an error that says what is missing."""
    title = f"{package['name']} {package['version']}"
    if not approved(package["license"]):
        raise ValueError(f"{title} is under {package['license']!r}, which is not approved. "
                         "Ask before adding a licence to scripts/notices.py.")
    if package["source"] != REGISTRY:
        raise ValueError(f"{title} does not come from crates.io, so its source needs another link.")
    folder = Path(package["manifest_path"]).parent
    files = [path for path in sorted(folder.rglob("*"))
             if path.is_file() and path.suffix not in (".rs", ".toml", ".html", ".json")
             and not {"tests", "benches", "examples"} & set(path.relative_to(folder).parts)]
    licences = [read(path) for path in files if LICENCE.match(path.name)]
    credits = [read(path) for path in files if CREDIT.match(path.name)]
    owner = "-".join((package["repository"] or "").removesuffix(".git").split("/")[-2:])
    supplied = SUPPLIED / f"{owner}.txt"
    extra = [read(supplied)] if supplied.is_file() else []
    if not licences and approved(package["license"], {"Apache-2.0"}):
        licences = [read(ROOT / "LICENSE")]
    if not licences and not extra:
        raise ValueError(f"{title} publishes no licence text. Copy it from its repository to "
                         f"scripts/licences/{owner}.txt.")
    return licences + credits + extra


def standard_library(folder, target):
    """The Rust standard library, from the notices that its toolchain ships."""
    version = run(folder, "rustc", "--version").split()[1]
    docs = Path(run(folder, "rustc", "--print", "sysroot").strip()) / "share/doc/rust"
    library = Path(run(folder, "rustc", "--print", "target-libdir", "--target", target).strip())
    names = {path.name[3:].rsplit("-", 1)[0] for path in library.glob("lib*.rlib")}
    if not {"core", "std"} <= names:
        raise ValueError(f"Rust {version} has no standard library for {target}.")
    # The first page leaves out some libraries, which the second one has.
    pages = [(docs / name).read_text(encoding="utf-8")
             for name in ("COPYRIGHT-library.html", "COPYRIGHT.html")]
    own = re.search(r'<h2 id="in-tree-files">(.*?)<h2', pages[0], re.DOTALL)[1]
    own = [line.strip() for line in html.unescape(re.sub(r"<[^>]+>", "", own)).splitlines()]
    link = f"https://github.com/rust-lang/rust/tree/{version}/library"
    title = f"Rust {version} standard library"
    found = [(title, "(Apache-2.0 OR MIT) AND Unicode-3.0 AND Apache-2.0 WITH LLVM-exception", link,
              ["\n".join(line for line in own if line),
               read(SUPPLIED / "rust-lang-compiler-builtins.txt"),
               *(read(docs / "licenses" / f"{name}.txt")
                 for name in ("Apache-2.0", "LLVM-exception", "MIT", "Unicode-3.0"))])]
    for name in sorted(names - STANDARD):
        # The pages may list other versions than the library has, so none is named.
        entry = re.compile(rf"<h3>\W*{name.replace('_', '[-_]')}-\d[^<]*</h3>(.*?)(?=<h3>|\Z)",
                           re.DOTALL)
        entries = entry.findall(pages[0]) or entry.findall(pages[1])
        licences = {html.unescape(licence) for part in entries
                    for licence in re.findall(r"<b>License:</b> ([^<]+)</p>", part)}
        bodies = [html.unescape(body).strip("\n") for part in entries
                  for body in re.findall(r"<pre>(.*?)</pre>", part, re.DOTALL)]
        if not bodies or not licences or not all(map(approved, licences)):
            raise ValueError(f"Rust {version} gives no approved licence for {name}.")
        found.append((f"{title}: {name}", " or ".join(sorted(licences)), link, bodies))
    return found


def collect(programs, target):
    """The whole file for one program, or for a program and those inside it."""
    parts = {}
    for program in programs:
        for package in packages(program, target):
            title = f"{package['name']} {package['version']}"
            link = f"https://crates.io/crates/{package['name']}/{package['version']}"
            parts[title] = (package["license"], link, texts(package))
        for title, licence, link, bodies in standard_library(FOLDERS[program], target):
            parts.setdefault(title, (licence, link, bodies))
    # Many packages share a text, apart from its line breaks.
    shared = {}
    for title in sorted(parts, key=str.lower):
        for body in parts[title][2]:
            shared.setdefault(" ".join(body.split()), (body, []))[1].append(title)
    lines = [INTRODUCTION]
    for title in sorted(parts, key=str.lower):
        lines.append(f"{title}\n    {parts[title][0]}\n    {parts[title][1]}")
    for body, titles in shared.values():
        users = textwrap.fill("Applies to: " + ", ".join(dict.fromkeys(titles)) + ".", 78,
                              break_long_words=False, break_on_hyphens=False)
        lines.append(f"\n{'=' * 78}\n{users}\n{'-' * 78}\n\n{body}")
    return "\n".join(lines) + "\n"


def check(text, programs, target):
    """Refuse notices that leave out a dependency, by asking Cargo another way."""
    listed = set(re.findall(r"(?m)^(\S+ \S+)\n    \S.*\n    https://", text))
    covered = {title for users in re.findall(r"(?ms)^Applies to: (.*?)\.\n-{78}$", text)
               for title in " ".join(users.split()).split(", ")}
    wanted = set()
    for program in programs:
        tree = run(FOLDERS[program], "cargo", "tree", "--locked", "--offline", "--package", program,
                   "--target", target, "--edges", "normal", "--prefix", "none", "--format", "{p}")
        # A package of this repository is followed by its folder.
        wanted |= {f"{name} {version}" for name, version in
                   re.findall(r"(?m)^(\S+) v(\S+)(?: \(\*\)| \(proc-macro\))*$", tree)}
    missing = sorted(wanted - (listed & covered))
    if missing or not wanted:
        raise ValueError(f"The notices leave out {', '.join(missing) or 'every dependency'}.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("programs", nargs="+", choices=FOLDERS)
    args = parser.parse_args()
    try:
        result = collect(args.programs, host())
        check(result, args.programs, host())
    except ValueError as error:
        raise SystemExit(str(error))
    sys.stdout.buffer.write(result.encode())
