from copy import deepcopy
import unittest

from common import CheckedFailure
from independent_evidence import records, verify


class IndependentEvidence(unittest.TestCase):
    def test_inventory_and_substitution(self):
        original = records()
        verify(*original)
        for key, mutate in (
            ("native_case", lambda p, f, d: p["native"]["cases"].pop()),
            ("wasm_bytes", lambda p, f, d: p["wasm"]["cases"][0].update(generated="other")),
            ("source_proof", lambda p, f, d: p["native"]["cases"][3]["axioms"].pop("projection")),
            ("helper", lambda p, f, d: p["native"]["cases"][5]["functions"].pop("spx_rt_add")),
            ("model", lambda p, f, d: f["cases"][7]["folded"]["guest"]["runs"].pop()),
            ("output", lambda p, f, d: f["cases"][8]["folded"].update(write_failure=0)),
            ("count", lambda p, f, d: d.update(proved=9)),
            ("scope", lambda p, f, d: d["comparison"].update(layouts_per_case=1)),
            ("size", lambda p, f, d: d.update(sizes=[512, 511])),
        ):
            data = deepcopy(original)
            mutate(*data)
            with self.subTest(key=key), self.assertRaises(CheckedFailure):
                verify(*data, published=False)
