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


class Join(unittest.TestCase):
    """A throwaway repository whose main has one squash commit for each change."""

    CANDIDATE = CHANGELOG.replace("16 December 2026", "unreleased candidate").replace(
        "### Added\n\n- Not in this release.\n\n", "")

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name) / "repo"
        self.root.mkdir()
        self.env = dict(
            os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
            GIT_AUTHOR_NAME="Example", GIT_AUTHOR_EMAIL="example@example.com",
            GIT_COMMITTER_NAME="Example", GIT_COMMITTER_EMAIL="example@example.com")
        self.git("init", "-q", "-b", "main")
        self.changelog = self.root / "CHANGELOG.md"
        self.start(self.CANDIDATE)

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.root, env=self.env, check=True,
                       capture_output=True)

    def commit(self, subject):
        self.git("add", "-A")
        self.git("commit", "-q", "-m", subject, "-m", "The body names (#999)")

    def start(self, changelog):
        self.changelog.write_text(changelog, encoding="utf-8")
        self.commit("docs: start the changelog (#1)")

    def entry(self, name, text, subject):
        path = self.root / "changelog.d" / name
        path.parent.mkdir(exist_ok=True)
        path.write_text(text, encoding="utf-8")
        if subject:
            self.commit(subject)
        return path

    def section(self):
        """The version's section after joining, without its heading."""
        text = self.changelog.read_text(encoding="utf-8")
        return text.split("(unreleased candidate)\n\n")[1].split("\n## ")[0]

    def refused(self, reason):
        before = self.changelog.read_bytes(), sorted((self.root / "changelog.d").glob("*"))
        with self.assertRaisesRegex(ValueError, reason):
            release.join(self.root)
        after = self.changelog.read_bytes(), sorted((self.root / "changelog.d").glob("*"))
        self.assertEqual(after, before)

    def link(self, number):
        return f"  ([#{number}](https://github.com/{release.REPOSITORY}/pull/{number}))."

    def test_entries_join_their_parts_with_the_link_from_git(self):
        self.entry("fixed-b.md", "- Fixed later.\n", 'Revert "fix: b (#7)" (#12)')
        self.entry("fixed-c.md", "- Fixed first,\n  on two lines.\n", "fix: c (#9)")
        self.entry("added-d.md", "- Added\n", "feat: d (#10)")
        self.entry("breaking-e.md", "- Broken.\n", "feat!: e (#11)")
        self.entry("fixed-c.md", "- Fixed first,\n  on two better lines.\n", "docs: say it better (#13)")
        self.assertEqual(release.join(self.root), 4)
        self.assertEqual(self.section(), f"""\
The first alpha. See [decision 8](docs/decisions.md#8--data-location-and-earlier-data).

### Breaking

- A breaking change ([#1](https://github.com/example/axio/pull/1)).
- Broken
{self.link(11)}

### Added

- Read [the guide](docs/guides/first-task.md) and [below](#added).
- Added
{self.link(10)}

### Fixed

- Fixed first,
  on two better lines
{self.link(9)}
- Fixed later
{self.link(12)}
""")
        self.assertFalse((self.root / "changelog.d").exists())
        self.assertIn("\n- A later version whose number starts the same way.\n",
                      self.changelog.read_text(encoding="utf-8"))
        joined = self.changelog.read_text(encoding="utf-8").replace("unreleased candidate", "today")
        release.notes(joined, VERSION, BASE)

    def test_new_parts_go_in_order(self):
        self.start(f"# Changelog\n\n## {VERSION} (unreleased candidate)\n\nIntro.\n\n### Changed\n\n- Old.\n")
        for number, part in enumerate(("fixed", "removed", "added", "breaking"), 2):
            self.entry(f"{part}-a.md", f"- {part}.\n", f"fix: a (#{number})")
        release.join(self.root)
        text = self.changelog.read_text(encoding="utf-8")
        parts = [f"### Breaking\n\n- breaking\n{self.link(5)}", f"### Added\n\n- added\n{self.link(4)}",
                 "### Changed\n\n- Old.", f"### Removed\n\n- removed\n{self.link(3)}",
                 f"### Fixed\n\n- fixed\n{self.link(2)}"]
        self.assertEqual(text.split("Intro.\n\n")[1], "\n\n".join(parts) + "\n")

    def test_only_breaking_changes_join_a_finished_release_page(self):
        self.start(f"# Changelog\n\n## {VERSION} (unreleased candidate)\n\nIntro.\n\n"
                   "### What is new\n\nMuch.\n\n### Every change\n\n#### Fixed\n\n- Old.\n")
        for number, part in enumerate(("fixed", "added", "breaking"), 2):
            self.entry(f"{part}-a.md", f"- {part}.\n", f"fix: a (#{number})")
        release.join(self.root)
        text = self.changelog.read_text(encoding="utf-8")
        self.assertEqual([line for line in text.splitlines() if line.startswith("###")],
                         ["### Breaking", "### What is new", "### Every change", "#### Added",
                          "#### Fixed"])
        self.assertIn(f"- Old.\n- fixed\n{self.link(2)}\n", text)

    def test_what_is_under_unreleased_joins_too_and_keeps_its_links(self):
        self.start(self.CANDIDATE.replace("## Unreleased\n", "## Unreleased\n\n### Changed\n\n- Old (#5).\n\n### Removed\n"))
        self.entry("changed-a.md", "- New.\n", "ci: a (#6)")
        release.join(self.root)
        self.assertIn(f"### Changed\n\n- Old (#5).\n- New\n{self.link(6)}\n", self.section())
        self.assertNotIn("### Removed", self.section())
        self.assertNotIn("## Unreleased", self.changelog.read_text(encoding="utf-8"))

    def test_other_text_under_unreleased_is_never_lost(self):
        for text in ("Read this first.\n", "### Security\n\n- One.\n"):
            with self.subTest(text=text):
                self.start(self.CANDIDATE.replace("## Unreleased\n", f"## Unreleased\n\n{text}"))
                self.refused("by hand")

    def test_a_file_without_a_pull_request_is_named_and_nothing_changes(self):
        self.entry("added-a.md", "- Fine.\n", "feat: a (#2)")
        for subject in ("feat: b", "feat: b (#3) again", "feat: b (#x)"):
            path = self.entry("added-b.md", "- No number.\n", subject)
            with self.subTest(subject=subject):
                self.refused("changelog.d/added-b.md")
            path.unlink()
            self.commit("chore: take it back (#4)")

    def test_a_file_that_is_not_committed_never_gets_an_older_number(self):
        self.entry("added-a.md", "- Old.\n", "feat: a (#2)").unlink()
        self.commit("chore: release (#3)")
        self.entry("added-a.md", "- New.\n", None)
        self.refused("Commit")

    def test_a_shallow_checkout_is_refused(self):
        """Its oldest commit seems to have added every file."""
        self.entry("added-a.md", "- One.\n", "feat: a (#2)")
        self.git("commit", "-q", "--allow-empty", "-m", "fix: other (#3)")
        self.git("clone", "-q", "--depth", "1", self.root.as_uri(), "../shallow")
        self.root = self.root.parent / "shallow"
        self.changelog = self.root / "CHANGELOG.md"
        self.refused("whole history")

    def test_a_dated_section_is_never_changed(self):
        self.start(CHANGELOG)
        self.entry("added-a.md", "- One.\n", "feat: a (#2)")
        self.refused("has a date")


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

    def test_without_a_tag_it_says_what_a_release_would_refuse(self):
        # Files that wait to be joined come last, since they stay.
        for changelog, releases, waiting, said in (
                (CHANGELOG, [], "", ""), (CHANGELOG, [TAG], "", "already exists"),
                (CHANGELOG.replace("(16 December 2026)", "(unreleased candidate)"), [], "", "still marks"),
                (CHANGELOG, [], "added-find-it.md", "still holds added-find-it.md")):
            if waiting:
                (self.root / "changelog.d").mkdir()
                (self.root / "changelog.d" / waiting).write_text("- Find it.\n", encoding="utf-8")
            self.changelog.write_text(changelog, encoding="utf-8")
            _, run = fake(releases=releases)
            with self.subTest(said=said), patch("builtins.print") as printed:
                self.check(run, TAG="")
                text = "".join(str(call.args[0]) for call in printed.call_args_list)
                self.assertRegex(text, f"^::notice.*{said}" if said else "^$")

    def test_a_rehearsal_too_needs_main_and_the_dispatched_commit(self):
        for env, reason in ((dict(GITHUB_REF="refs/heads/feature"), "from main"),
                            (dict(GITHUB_SHA="d" * 40), "dispatched commit")):
            _, run = fake()
            with self.subTest(env=env), self.assertRaisesRegex(ValueError, reason):
                self.check(run, TAG="", **env)

    def test_a_blank_tag_is_a_wrong_tag_and_no_rehearsal(self):
        for tag in (" ", "\n"):
            _, run = fake()
            with self.subTest(tag=tag), self.assertRaisesRegex(ValueError, "must be"):
                self.check(run, TAG=tag)

    def test_small_files_left_over_are_refused_before_any_notes(self):
        folder = self.root / "changelog.d"
        folder.mkdir()
        for name in ("added-find-it.md", "stray.txt"):
            (folder / name).write_text("- Find it.\n", encoding="utf-8")
        _, run = fake()
        with self.assertRaisesRegex(ValueError, "added-find-it.md, stray.txt.*release.py join"):
            self.check(run)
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
