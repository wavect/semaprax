import unittest
from pathlib import Path
from unittest.mock import patch

from exprc_pair import CASES
from release_pair import compare, verify


class ReleasePair(unittest.TestCase):
    def test_inventory_fails_before_execution(self):
        with patch("release_pair.run_fixed") as run:
            with self.assertRaises(Exception):
                compare(Path("/missing"), [], [], Path("/tmp"))
            run.assert_not_called()

    def test_verify_rejects_bad_schema(self):
        with self.assertRaises(Exception):
            verify({"schema": "wrong", "cases": []}, {"rounds": []})

    def test_no_silent_zip_truncation(self):
        with patch("release_pair.run_fixed") as run:
            with self.assertRaises(Exception):
                compare(
                    Path("/missing"),
                    [b""] * len(CASES),
                    [b""] * (len(CASES) - 1),
                    Path("/tmp"),
                )
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
