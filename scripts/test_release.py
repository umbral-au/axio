"""Synthetic changelogs and a fake gh. Nothing here reaches GitHub."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import release

VERSION = release.VERSION
TAG = f"v{VERSION}"
SHA = "c" * 40
BASE = f"https://github.com/example/axio/blob/{SHA}"
README = f'version={VERSION}\nversion={VERSION}\n    $version = "{VERSION}"\n'
CHANGELOG = f"""# Changelog

## Unreleased

### Added

- Not in this release.

## {VERSION} (16 December 2026)

The first alpha. See [decision 8](docs/decisions.md#8--data-location-and-earlier-data).

### Breaking

- A breaking change ([#1](https://github.com/example/axio/pull/1)).

### Added

- Read [the guide](docs/guides/first-task.md) and [below](#added).

## {VERSION}0 (later)

- A later version whose number starts the same way.
"""


class Notes(unittest.TestCase):
    def test_notes_are_the_version_section_with_links_pinned_to_the_commit(self):
        text = release.notes(CHANGELOG, VERSION, BASE, ready=True)
        self.assertTrue(text.startswith("The first alpha."))
        self.assertIn(f"[decision 8]({BASE}/docs/decisions.md#8--data-location-and-earlier-data)", text)
        self.assertIn(f"[the guide]({BASE}/docs/guides/first-task.md)", text)
        self.assertIn("[below](#added)", text)
        self.assertIn("[#1](https://github.com/example/axio/pull/1)", text)
        self.assertNotIn("Not in this release", text)
        self.assertNotIn("A later version", text)
        self.assertNotIn(f"## {VERSION}", text)
        self.assertTrue(text.endswith("\n"))

    def test_the_full_list_stays_in_the_changelog_behind_a_link(self):
        """The release page is for somebody who has never seen Axio."""
        changelog = (f"## {VERSION}\n\nWhat it is.\n\n### Breaking\n\n- Rename it.\n\n"
                     "### Every change\n\n#### Added\n\n- A small detail.\n\n## 0.0.1\n\nOld.\n")
        text = release.notes(changelog, VERSION, BASE)
        self.assertIn("- Rename it.", text)
        self.assertNotIn("A small detail", text)
        self.assertIn(f"]({BASE}/CHANGELOG.md)", text)
        self.assertLess(text.index("Rename it"), text.index("### Verify downloads"))

    def test_notes_say_what_is_unsigned_and_what_checksums_show(self):
        for ready in (False, True):
            text = release.notes(CHANGELOG, VERSION, BASE, ready)
            notice = " ".join(text.split("### Verify downloads\n", 1)[1].split())
            self.assertIn("The Linux and Windows archives are unsigned.", notice)
            self.assertIn("`SHA256SUMS` shows that a download matches what this release published, "
                          "not who built it", notice)
            self.assertIn(f"({BASE}/docs/alpha.md#verify-a-download)", notice)

    def test_only_a_ready_release_says_its_mac_files_are_signed(self):
        draft = release.notes(CHANGELOG, VERSION, BASE)
        self.assertTrue(draft.startswith("> **Not ready to publish.** The Mac files are missing."))
        self.assertNotIn("Mac files are signed", draft)
        final = release.notes(CHANGELOG, VERSION, BASE, ready=True)
        self.assertNotIn("Not ready", final)
        self.assertIn("The Mac files are signed with a Developer ID and approved by Apple.", final)

    def test_a_missing_unreleased_repeated_or_empty_section_is_refused(self):
        cases = {
            "no section for": CHANGELOG.replace(f"## {VERSION} (16", "## 0.0.9 (16"),
            "still marks": CHANGELOG.replace("(16 December 2026)", "(unreleased candidate)"),
            "more than one section": CHANGELOG + f"\n## {VERSION}\n\n- Again.\n",
            "is empty": f"## {VERSION}\n\n\n## 0.0.1\n\n- Old.\n",
            "Breaking changes first": f"## {VERSION}\n\n### Added\n\n- New.\n\n### Breaking\n\n- Old.\n",
        }
        for reason, changelog in cases.items():
            with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason):
                release.notes(changelog, VERSION, BASE)


class Waiting(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.folder = Path(scratch.name) / "changelog.d"

    def write(self, name, text="- An entry.\n"):
        self.folder.mkdir(exist_ok=True)
        path = self.folder / name
        path.write_bytes(text if isinstance(text, bytes) else text.encode())
        return path

    def refused(self, name, reason):
        with self.assertRaisesRegex(ValueError, reason) as caught:
            release.waiting(self.folder)
        self.assertIn(f"changelog.d/{name}", str(caught.exception))

    def test_no_folder_means_no_entries(self):
        self.assertEqual(release.waiting(self.folder), {})

    def test_the_name_says_the_part_and_the_content_is_the_entry(self):
        for part in release.PARTS:
            text = f"- [Find it](README.md#find) with `#5`.\n  - More of {part}.\n\n  The end."
            path = self.write(f"{part.lower()}-find-it-2.md", text + "\n")
            self.assertEqual(release.waiting(self.folder)[path], (part, text))

    def test_a_wrong_name_or_place_is_refused(self):
        for name in ("find-it.md", "Added-find-it.md", "added.md", "added-.md", "added-find it.md",
                     "security-find-it.md", "added-find-it.txt", "added-find-it", "README.md",
                     "added-find-it.MD", ".added-find-it.md"):
            with self.subTest(name=name):
                path = self.write(name)
                self.refused(name, "breaking, added, changed, removed or fixed")
                path.unlink()
        (self.folder / "added-folder.md").mkdir()
        self.refused("added-folder.md", "a file")

    def test_content_that_is_not_one_entry_is_refused(self):
        name = "added-find-it.md"
        for text in ("", "\n \n", "-", "Find it.\n", b"- \xff\xfe\n", "- One.\n- Two.\n",
                     "- One.\nNot indented.\n", "### Added\n\n- One.\n", "- One.\n\n## 0.0.1\n",
                     "- # One\n", "- One.\n\n  ### More\n", "- One\n  ===\n", "- One\n  ---\n"):
            with self.subTest(text=text):
                self.write(name, text)
                self.refused(name, "one entry")

    def test_a_link_to_a_pull_request_is_left_to_the_release(self):
        self.write("added-find-it.md", f"- One ([#9](https://github.com/{release.REPOSITORY}/pull/9)).")
        self.refused("added-find-it.md", "adds the link")

    def test_every_wrong_file_is_named_at_once(self):
        self.write("one.md")
        self.write("added-two.md", "")
        self.write("added-three.md")
        with self.assertRaises(ValueError) as caught:
            release.waiting(self.folder)
        self.assertIn("one.md", str(caught.exception))
        self.assertIn("added-two.md", str(caught.exception))
        self.assertNotIn("added-three.md", str(caught.exception))


class Tag(unittest.TestCase):
    def test_the_tag_is_v_and_the_cargo_version(self):
        release.check_tag(TAG)
        for tag in (VERSION, f"V{VERSION}", f"v{VERSION}.1", f"{TAG} ", f"{TAG}\n",
                    f"refs/tags/{TAG}", "v0.0.1", ""):
            with self.subTest(tag=tag), self.assertRaisesRegex(ValueError, "must be"):
                release.check_tag(tag)


def fake(head=SHA, refs=(), releases=()):
    """Answer git and gh as GitHub would, recording each call."""
    calls = []

    def run(argv, **kwargs):
        calls.append(argv)
        assert kwargs.get("check"), "every call must check its exit status"
        if argv[:2] == ["git", "rev-parse"]:
            out = head + "\n"
        elif argv[:2] == ["gh", "api"] and "matching-refs" in " ".join(argv):
            out = "".join(f"{ref}\n" for ref in refs)
        elif argv[:2] == ["gh", "api"] and any(a.endswith("/releases") for a in argv):
            out = "".join(f"{tag}\n" for tag in releases)
        else:
            raise AssertionError(f"unexpected command {argv}")
        return subprocess.CompletedProcess(argv, 0, stdout=out)

    return calls, run


class Unused(unittest.TestCase):
    def test_an_unused_tag_passes_even_beside_longer_tags(self):
        calls, run = fake(refs=[f"refs/tags/{TAG}0"], releases=[f"{TAG}0", "v0.0.1"])
        with patch.object(release.subprocess, "run", side_effect=run):
            release.check_unused(TAG, "example/axio")
        self.assertIn(["gh", "api", f"repos/example/axio/git/matching-refs/tags/{TAG}",
                       "--jq", ".[].ref"], calls)
        self.assertIn(["gh", "api", "--paginate", "repos/example/axio/releases",
                       "--jq", ".[].tag_name"], calls)

    def test_an_existing_tag_or_release_is_refused(self):
        for refs, releases, reason in [
            ([f"refs/tags/{TAG}"], [], "tag .* already exists"),
            ([], [TAG], "release for .* already exists"),
        ]:
            _, run = fake(refs=refs, releases=releases)
            with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason), \
                    patch.object(release.subprocess, "run", side_effect=run):
                release.check_unused(TAG, "example/axio")


class Check(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.changelog = self.root / "CHANGELOG.md"
        self.changelog.write_text(CHANGELOG, encoding="utf-8")
        self.readme = self.root / "README.md"
        self.readme.write_text(README, encoding="utf-8")
        self.out = self.root / "notes.md"
        self.env = dict(GITHUB_REF="refs/heads/main", GITHUB_SHA=SHA, TAG=TAG,
                        GITHUB_REPOSITORY="example/axio",
                        GITHUB_SERVER_URL="https://github.com")

    def check(self, run, **env):
        with patch.object(release.subprocess, "run", side_effect=run):
            release.check(dict(self.env, **env), self.changelog, self.readme, self.out)

    def test_a_dispatch_from_main_writes_the_notes(self):
        calls, run = fake()
        self.check(run)
        self.assertEqual(self.out.read_text(encoding="utf-8"),
                         release.notes(CHANGELOG, VERSION, BASE))
        self.assertEqual(calls[0], ["git", "rev-parse", "HEAD"])

    def test_another_ref_commit_or_tag_is_refused_before_any_notes(self):
        for env, reason in [
            (dict(GITHUB_REF="refs/heads/feature"), "from main"),
            (dict(GITHUB_REF=f"refs/tags/{TAG}"), "from main"),
            (dict(GITHUB_SHA="d" * 40), "dispatched commit"),
            (dict(GITHUB_SHA="main"), "full commit"),
            (dict(TAG="v0.0.1"), "must be"),
        ]:
            _, run = fake()
            with self.subTest(env=env), self.assertRaisesRegex(ValueError, reason):
                self.check(run, **env)
            self.assertFalse(self.out.exists())

    def test_an_existing_release_is_refused_before_any_notes(self):
        _, run = fake(releases=[TAG])
        with self.assertRaisesRegex(ValueError, "already exists"):
            self.check(run)
        self.assertFalse(self.out.exists())

    def test_a_guide_that_installs_another_release_is_refused(self):
        steps = README.splitlines(keepends=True)
        for step in range(len(steps)):
            changed = list(steps)
            changed[step] = steps[step].replace(VERSION, "0.0.1")
            self.readme.write_text("".join(changed), encoding="utf-8")
            _, run = fake()
            with self.subTest(step=step), self.assertRaisesRegex(ValueError, "does not install"):
                self.check(run)
            self.assertFalse(self.out.exists())
