"""Keep built outside packages between runs, and never one of Axio's own.

`key` names everything that changes how the Desktop job builds them. `strip`
leaves only them in a build folder, before the run on main saves it. `use`
does the same once a pull request has fetched that folder, so nothing in it
can stand in for code that the pull request has to build.
"""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
FILES = (
    "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "crates/*/Cargo.toml",
    "desktop/Cargo.toml", "desktop/Cargo.lock", "desktop/rust-toolchain.toml",
    "desktop/dictation/Cargo.toml", "desktop/.cargo/config.toml",
    ".github/ci/linux_packages.sh", ".github/ci/dependencies.py",
)
# The scripts also hold the trials, which change often and build nothing. Only
# lines that call Cargo or set something for a compiler count.
SCRIPTS = ("desktop/check.sh", "desktop/build.sh", "desktop/fetch.sh")
BUILDS = re.compile(r"\bcargo |--features|CARGO_|RUST|CMAKE|_TARGET=|\b(CC|CXX|CL|C\w*FLAGS)=")
SETTINGS = re.compile(
    r"(RUST\w*FLAGS|RUSTC\w*|CARGO_(TARGET|PROFILE|ENCODED|BUILD_TARGET|BUILD_RUST)\w*"
    r"|((TARGET|HOST)_)?(CC|CXX|AR|C\w*FLAGS)(_[\w-]+)?|_?CL_?|LDFLAGS|\w*CMAKE\w*"
    r"|TRANSCRIBE_\w+|MACOSX_\w+)")


def compiler(folder):
    return subprocess.run(["rustc", "-vV"], cwd=folder, check=True, capture_output=True,
                          text=True).stdout


def key(root, env, compiler=compiler):
    # Windows does not tell names apart by case, and Python lists them there in
    # capitals. In capitals they are the same everywhere.
    env = {name.upper(): value for name, value in env.items()}
    system = f"{env['IMAGEOS']}-{env['IMAGEVERSION']}"
    parts = [system, env["RUNNER_ARCH"],
             compiler(root), compiler(root / "desktop")]
    parts += [f"{name}={env[name]}" for name in sorted(env) if SETTINGS.fullmatch(name)]
    for pattern in FILES:
        found = sorted(root.glob(pattern))
        if not found:
            raise SystemExit(f"{pattern} is missing.")
        parts += [f"{path.relative_to(root).as_posix()}\n{path.read_text(encoding='utf-8')}"
                  for path in found]
    for name in SCRIPTS:
        lines = (root / name).read_text(encoding="utf-8").splitlines()
        parts += [name] + [line.strip() for line in lines if BUILDS.search(line)]
    digest = hashlib.sha256(json.dumps(parts).encode()).hexdigest()
    return f"dependencies-{system}-{digest[:32]}"


def packages(root):
    """The names of Axio's own packages, and of those from outside."""
    own, outside = set(), set()
    for lock in ("Cargo.lock", "desktop/Cargo.lock"):
        for package in tomllib.loads((root / lock).read_text(encoding="utf-8"))["package"]:
            (outside if "source" in package else own).add(package["name"])
    return own, outside


def remove(path):
    if path.is_dir() and not path.is_symlink():
        shutil.rmtree(path)
    else:
        path.unlink()


def strip(root, target):
    """Remove all that is not known to come from an outside package."""
    own, outside = ({name.replace("-", "_") for name in names} for names in packages(root))
    if own & outside:
        raise SystemExit(f"Ours and from outside: {', '.join(sorted(own & outside)).replace('_', '-')}")

    def from_outside(entry):
        # A package's folder, or a file such as libserde_json-0123456789abcdef.rlib.
        name = re.sub(r"(-[0-9a-f]{16})?(\..*)?$", "", entry.name).replace("-", "_")
        names = {name, name.removeprefix("lib")}
        return bool(names & outside) and not names & own

    for folder, kept in ((target, ("debug", "engine")), (target / "engine", ("debug",)),
                         (target / "debug", ("build", "deps", ".fingerprint")),
                         (target / "engine/debug", ("build", "deps", ".fingerprint"))):
        for entry in list(folder.iterdir()) if folder.is_dir() else []:
            if entry.name not in kept:
                remove(entry)
            elif entry.parent.name == "debug":
                for item in list(entry.iterdir()):
                    if not from_outside(item):
                        remove(item)


def use(root, target, hit):
    if hit != "true":
        # A download that broke off may have left half a folder.
        if target.exists():
            remove(target)
        print("::notice::No built dependencies fit this change yet. Building everything.")
        return
    strip(root, target)
    print("Using the built dependencies of an earlier run on main.")


def main(args, env, compiler=compiler):
    if args == ["key"]:
        name = key(ROOT, env, compiler)
        with open(env["GITHUB_OUTPUT"], "a", encoding="utf-8", newline="\n") as output:
            output.write(f"key={name}\n")
    elif args == ["strip"]:
        strip(ROOT, Path(env["CARGO_TARGET_DIR"]))
    elif args == ["use"]:
        use(ROOT, Path(env["CARGO_TARGET_DIR"]), env["HIT"])
    else:
        raise SystemExit("Use: dependencies.py key | strip | use")


if __name__ == "__main__":
    main(sys.argv[1:], dict(os.environ))
