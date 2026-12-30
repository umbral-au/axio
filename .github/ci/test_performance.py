import unittest
from unittest.mock import patch

from performance import checkout


class PerformanceTests(unittest.TestCase):
    @patch("performance.command", return_value="a" * 40)
    def test_failed_revision_check_removes_the_checkout(self, command):
        with self.assertRaisesRegex(RuntimeError, "revision"):
            with checkout("synthetic", "b" * 40):
                self.fail("Unexpected checkout accepted")
        command.assert_called_with("git", "worktree", "remove", "--force", "synthetic")
