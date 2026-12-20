import unittest
import tempfile
from common import CheckedFailure
from pathlib import Path
from unittest.mock import patch

from module_pair import compare, sizes, verify


class ModulePair(unittest.TestCase):
    def test_sizes(self):
        rows = [
            {"rattle": {"bytes": a}, "module": {"bytes": b}}
            for a, b in [(1, 0), (1, 1), (1, 2)]
        ]
        self.assertEqual(
            sizes(rows, "rattle"),
            {"baseline": 3, "module": 3, "wins": 1, "ties": 1, "losses": 1},
        )

    def test_bad_inventory_before_execution(self):
        with (
            tempfile.TemporaryDirectory() as root,
            patch("module_pair.run_fixed") as run,
        ):
            with self.assertRaises(CheckedFailure):
                compare(
                    Path("/missing"),
                    Path("/missing"),
                    [],
                    Path(root),
                    check_branch=None,
                )
            run.assert_not_called()

    def test_wrong_schema(self):
        with self.assertRaises(CheckedFailure):
            verify({"schema": "wrong"}, {})


if __name__ == "__main__":
    unittest.main()
