"""Replay the captured stream without a compiler or tokenizer."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import update_trace as trace


class UpdateReplay(unittest.TestCase):
    def setUp(self):
        self.rows, _ = trace.load("strict-law-trace.log.gz", b"DELTA_TRACE ")
        self.updates, _ = trace.load("strict-update.log.gz", b"UPDATE_TRACE ")

    def test_complete(self):
        trace.validate(self.rows, self.updates)

    def test_drop_failures_and_swap_handles(self):
        for index in (0, 25):
            for key, substitute in [
                ("rows", {}),
                ("base", "wrong"),
                ("current", "wrong"),
                ("omitted", 1),
                ("policy_digest", "other"),
            ]:
                updates = self.updates.copy()
                doc = json.loads(updates[index]["update"])
                doc[key] = substitute
                updates[index] = dict(updates[index], update=json.dumps(doc) + "\n")
                with self.subTest(index=index, key=key), self.assertRaises(ValueError):
                    trace.validate(self.rows, updates)


if __name__ == "__main__":
    unittest.main()
