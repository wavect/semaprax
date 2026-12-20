import unittest
from copy import deepcopy
from common import CheckedFailure
from process_evidence import HERE, read, verify


class ProcessEvidence(unittest.TestCase):
    def test_artifacts_and_mutations(self):
        original = [
            read(HERE / f"{stem}-observations.json")
            for stem in ("process", "decimal", "portable-images")
        ]
        verify(*original)
        for key, mutate in (
            ("omit", lambda p, d, i: p["cases"].pop()),
            ("substitute", lambda p, d, i: i.__setitem__(0, i[1])),
            ("model", lambda p, d, i: d["cases"][0]["semaprax"]["model"]["runs"].pop()),
            ("theorem", lambda p, d, i: p["cases"][1]["axioms"].pop("prints1")),
            ("projection", lambda p, d, i: p["cases"][0].update(plan="1")),
            ("native", lambda p, d, i: d["cases"][3]["rattle"].update(native_status=1)),
            ("bypass", lambda p, d, i: p["bridge_axioms"]["Portable.certified"].append("sorryAx")),
            ("missing_control", lambda p, d, i: p["rejected"].pop()),
        ):
            data = deepcopy(original)
            mutate(*data)
            with self.subTest(key=key), self.assertRaises(CheckedFailure):
                verify(*data, published=False)
