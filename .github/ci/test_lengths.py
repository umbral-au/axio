import unittest

import lengths
from lengths import LIMIT, faults, lowered


class LengthTests(unittest.TestCase):
    def test_no_source_file_grows_past_the_limit_or_its_listed_length(self):
        listed = lengths.read(lengths.LIST.read_text(encoding="utf-8"))
        if wrong := faults(lengths.lengths(), listed):
            self.fail("\n".join(wrong))

    def test_a_file_that_grows_too_long_is_named(self):
        self.assertEqual(faults({"reef.rs": LIMIT}, {}), [])
        for found, listed in (({"reef.rs": LIMIT + 1}, {}),
                              ({"reef.rs": LIMIT + 6}, {"reef.rs": LIMIT + 5})):
            with self.subTest(listed=listed):
                wrong, = faults(found, listed)
                self.assertTrue(wrong.startswith("reef.rs has "), wrong)

    def test_the_list_only_goes_down(self):
        listed = {"reef.rs": LIMIT + 5}
        self.assertEqual(faults({"reef.rs": LIMIT + 5}, listed), [])
        for found, left in (({"reef.rs": LIMIT + 4}, {"reef.rs": LIMIT + 4}), ({"reef.rs": LIMIT}, {}),
                            ({}, {})):
            with self.subTest(found=found):
                wrong, = faults(found, listed)
                self.assertIn("Run `python3", wrong)
                self.assertEqual(lowered(found, listed), left)
                self.assertEqual(faults(found, left), [])
        # The script neither raises a number nor adds a file.
        self.assertEqual(lowered({"reef.rs": LIMIT + 9, "tide.rs": LIMIT + 9}, listed), listed)

    def test_the_list_reads_as_it_was_written(self):
        listed = {"tide pool.rs": 1200, "reef.rs": 1100}
        self.assertEqual(lengths.written(listed), "1100 reef.rs\n1200 tide pool.rs\n")
        self.assertEqual(lengths.read(lengths.written(listed)), listed)

    def test_source_files_are_counted_and_tests_are_not(self):
        found = lengths.lengths()
        for path in ("apps/desktop/src/main.rs", "apps/desktop/src/TextView.m", "scripts/live.py"):
            self.assertIn(path, found)
        for path in ("apps/cli/tests/cli.rs", "apps/desktop/src/agent/tests.rs", ".github/ci/test_lengths.py"):
            self.assertNotIn(path, found)


if __name__ == "__main__":
    unittest.main()
