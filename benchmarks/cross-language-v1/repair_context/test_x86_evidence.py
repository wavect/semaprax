import json
import unittest

from common import CheckedFailure, dumps
from x86_evidence import RECORDS, verify


class Evidence(unittest.TestCase):
    def test_compare_and_reject_drift(self):
        machine = (RECORDS / "x86-observations.json").read_bytes()
        upstream = (RECORDS / "exprc-observations.json").read_bytes()
        verify(machine, upstream)
        record = json.loads(machine)
        record["translator"] = "relinked"
        verify(dumps(record), upstream)
        for key in ("image", "name", "source", "stdout", "value"):
            record = json.loads(machine)
            record["cases"][0][key] = "altered"
            with self.assertRaises(CheckedFailure):
                verify(dumps(record), upstream)
        for key in ("elf_sha256", "stdout_sha256"):
            record = json.loads(upstream)
            record["cases"][0]["execution"][key] = "altered"
            with self.assertRaises(CheckedFailure):
                verify(machine, dumps(record))
        record = json.loads(upstream)
        record["cases"][0]["semaprax_spaced"]["cl100k_base"] -= 1
        with self.assertRaises(CheckedFailure):
            verify(machine, dumps(record))
