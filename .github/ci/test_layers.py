"""Which of Axio's packages may reach an app, and what Desktop may not link.

Desktop starts `axio` for each turn, so a turn outlives the window and the keys
stay in one program. It would lose both if it linked what runs a turn, also by
way of another package. The page on the architecture has the same rules.
"""
import posixpath
import subprocess
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# Every package that reaches one in `apps/`. All others reach none.
REACH_AN_APP = {"apps/cli": {"apps/tui"}, "apps/desktop": {"apps/desktop/dictation"}}
RUNS_A_TURN = {"crates/axio-engine", "crates/axio-runtime"}
LINKED = ("dependencies", "build-dependencies")


def dependencies(manifest, kinds):
    for table in (manifest, *manifest.get("target", {}).values()):
        for kind in kinds:
            for name, value in table.get(kind, {}).items():
                yield name, value if isinstance(value, dict) else {}


def workspace(folder, manifests):
    """The folder of the workspace that the package in `folder` belongs to, which is the nearest."""
    while folder and "workspace" not in manifests.get(folder, {}):
        folder = posixpath.dirname(folder)
    return folder


def named(folder, manifests, kinds):
    """The folders of Axio's packages that the one in `folder` names, whatever it calls them."""
    folders = {manifest["package"]["name"]: place for place, manifest in manifests.items()
               if "package" in manifest}
    root = workspace(folder, manifests)
    shared = dict(dependencies(manifests[root]["workspace"], ("dependencies",)))
    found = set()
    for name, value in dependencies(manifests[folder], kinds):
        start = folder
        if value.get("workspace"):
            start, value = root, shared.get(name, {})
        place = posixpath.normpath(posixpath.join(start, value["path"])) if "path" in value else None
        found.add(place if place in manifests else folders.get(value.get("package", name)))
    return found - {None}


def reached(folder, manifests):
    """All that the package in `folder` names, tests included, and what is linked with that."""
    found, pending = set(), named(folder, manifests, (*LINKED, "dev-dependencies"))
    while pending:
        place = pending.pop()
        if place not in found:
            found.add(place)
            pending |= named(place, manifests, LINKED)
    return found


def reach_an_app(manifests):
    apps = {folder: {place for place in reached(folder, manifests) if place.startswith("apps/")}
            for folder in manifests}
    return {folder: found for folder, found in apps.items() if found}


def repository():
    listed = subprocess.run(["git", "ls-files", "-z", "--", "*Cargo.toml"], cwd=ROOT, check=True,
                            capture_output=True).stdout.decode()
    return {posixpath.dirname(path): tomllib.loads((ROOT / path).read_text(encoding="utf-8"))
            for path in listed.split("\0") if path}


class LayerTests(unittest.TestCase):
    def test_only_the_command_reaches_another_app(self):
        self.assertEqual(reach_an_app(repository()), REACH_AN_APP,
                         "What two apps need belongs in a package in crates/.")

    def test_desktop_does_not_link_what_runs_a_turn(self):
        manifests = repository()
        self.assertLessEqual(RUNS_A_TURN, set(manifests))
        self.assertEqual(reached("apps/desktop", manifests) & RUNS_A_TURN, set(),
                         "Desktop starts `axio` for each turn and never links the engine or the runtime.")

    def with_line(self, folder, text):
        """Today's manifests with one more table in that of `folder`."""
        manifests = repository()
        for key, table in tomllib.loads(text).items():
            manifests[folder] = manifests[folder] | {key: manifests[folder].get(key, {}) | table}
        return manifests

    def test_an_app_that_reaches_another_is_found(self):
        for folder, text in (
            ("apps/desktop", '[dependencies]\naxio-tui = { path = "../tui" }'),
            ("apps/desktop", '[dev-dependencies]\naxio = { path = "../cli" }'),
            ("apps/tui", '[dependencies]\nwindow = { path = "../desktop", package = "axio-desktop" }'),
            ("apps/cli", '[target."cfg(windows)".dependencies]\naxio-desktop = { path = "../desktop" }'),
            ("crates/axio-git", '[dependencies]\naxio-tui = { path = "../../apps/tui" }'),
        ):
            with self.subTest(folder=folder, text=text):
                self.assertNotEqual(reach_an_app(self.with_line(folder, text)), REACH_AN_APP)

    def test_every_way_for_desktop_to_link_the_engine_is_found(self):
        for folder, text in (
            ("apps/desktop", '[dependencies]\naxio-engine = { path = "../../crates/axio-engine" }'),
            ("apps/desktop", '[dependencies.axio-runtime]\npath = "../../crates/axio-runtime/"'),
            ("apps/desktop", '[build-dependencies]\nturn = { path = "../../crates/axio-engine", package = "axio-engine" }'),
            ("apps/desktop", '[dev-dependencies]\naxio-runtime = "1"'),
            ("apps/desktop", '[target."cfg(unix)".dependencies]\naxio-engine.workspace = true'),
            # By way of a package that Desktop does name.
            ("crates/axio-files", '[dependencies]\naxio-runtime = { path = "../axio-runtime" }'),
            ("apps/desktop", '[dependencies]\naxio-settings = { path = "../../crates/axio-settings" }'),
        ):
            with self.subTest(folder=folder, text=text):
                self.assertTrue(reached("apps/desktop", self.with_line(folder, text)) & RUNS_A_TURN)

    def test_another_name_for_the_whole_workspace_is_found(self):
        manifests = self.with_line("apps/desktop", '[dependencies]\nturn.workspace = true')
        manifests["apps/desktop"]["workspace"] = tomllib.loads(
            '[dependencies]\nturn = { path = "../../crates/axio-engine", package = "axio-engine" }')
        self.assertTrue(reached("apps/desktop", manifests) & RUNS_A_TURN)

    def test_each_workspace_has_its_own_names(self):
        engine, other = 'package = "axio-engine", path = "crates/axio-engine"', 'package = "serde_json", version = "1"'
        for folder, root, desktop, linked in (
            ("crates/axio-files", engine, other, True),
            ("crates/axio-files", other, engine.replace("crates", "../../crates"), False),
            ("apps/desktop", engine, other, False),
            # A path starts at the workspace that names it.
            ("crates/axio-files", 'path = "crates/axio-engine"', 'path = "dictation"', True),
        ):
            with self.subTest(folder=folder, root=root):
                manifests = self.with_line(folder, "[dependencies]\nturn.workspace = true")
                for place, line in (("", root), ("apps/desktop", desktop)):
                    manifests[place] = manifests[place] | {
                        "workspace": tomllib.loads(f"[dependencies]\nturn = {{ {line} }}")}
                self.assertEqual("crates/axio-engine" in reached("apps/desktop", manifests), linked)

    def test_what_only_the_tests_of_another_package_need_is_not_linked(self):
        manifests = self.with_line(
            "crates/axio-git", '[dev-dependencies]\naxio-runtime = { path = "../axio-runtime" }')
        self.assertEqual(reached("apps/desktop", manifests) & RUNS_A_TURN, set())


if __name__ == "__main__":
    unittest.main()
