import json
from copy import deepcopy
import unittest
from unittest.mock import patch

from common import CheckedFailure, sha256
from decimal_pair import CASES, images_from_json


class DecimalPair(unittest.TestCase):
    def setUp(self):
        self.elf = b"\x7fELF\x02\x01\x01" + b"\0" * 11 + b"\x3e\x00" + b"\0" * 44
        self.receipt = {
            "cases": [
                {
                    "name": name,
                    "value": value,
                    "semaprax_input": {"sha256": sha256(source)},
                    "execution": {
                        "elf_sha256": sha256(self.elf),
                        "stdout_sha256": sha256(f"{value}\n".encode()),
                    },
                }
                for name, source, value in CASES
            ]
        }
        self.raw = json.dumps([self.elf.hex()] * len(CASES)).encode()

    def test_receipt_binds_all_cases_before_replay(self):
        self.assertEqual(images_from_json(self.raw, self.receipt), [self.elf] * len(CASES))
        receipt = deepcopy(self.receipt)
        receipt["cases"][8]["execution"]["elf_sha256"] = "sha256:" + "0" * 64
        with patch("decimal_pair.run_fixed") as run, self.assertRaises(CheckedFailure):
            images_from_json(self.raw, receipt)
        run.assert_not_called()

    def test_bad_image_and_receipt(self):
        for raw in (
            b"[]",
            json.dumps([self.elf.hex().upper()] * 9).encode(),
            json.dumps(["aa"] * 9).encode(),
            b"[null]",
        ):
            with self.subTest(raw=raw[:24]), self.assertRaises(CheckedFailure):
                images_from_json(raw, self.receipt)
        receipt = deepcopy(self.receipt)
        receipt["cases"][0]["semaprax_input"]["sha256"] = "bad"
        with self.assertRaises(CheckedFailure):
            images_from_json(self.raw, receipt)


if __name__ == "__main__":
    unittest.main()
