import copy
import importlib.util
import json
from pathlib import Path
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "module_costs", Path(__file__).with_name("costs.py")
)
c = importlib.util.module_from_spec(spec)
spec.loader.exec_module(c)


def synthetic(padding):
    sources = c.fixture(padding)
    request = c.compact({"modules": [s.decode() for s in sources]})
    names = (
        [("lib.score", "score", 0)]
        + [(f"lib.pad{i}", f"pad{i}", 0) for i in range(padding)]
        + [("app.main", "main", 1)]
    )
    functions = []
    for ident, name, doc in names:
        start = sources[doc].index(b"fn " + name.encode() + b"(")
        end = sources[doc].index(b"}", start) + 1
        ns = start + 3
        functions.append(
            {
                "doc": doc,
                "id": ident,
                "name": name,
                "start": start,
                "end": end,
                "name_start": ns,
                "name_end": ns + len(name),
            }
        )
    source = sources[1]
    starts = [source.index(b"compute(1)"), source.index(b"compute(2)")]
    calls = [
        {
            "doc": 1,
            "caller": "app.main",
            "target": "lib.score",
            "name": "compute",
            "start": start,
            "end": start + 7,
        }
        for start in starts
    ]
    alias = source.index(b"as compute") + 3
    imports = [
        {
            "doc": 1,
            "target": "lib.score",
            "name": "compute",
            "start": alias,
            "end": alias + 7,
        }
    ]
    report = {"functions": functions, "calls": calls, "imports": imports}
    envelope = {
        "schema": "semaprax.editor-modules.v1",
        "request": c.m.sha(request),
        "projection": report,
    }
    raw = json.dumps(envelope, separators=(",", ":")).encode() + b"\n"
    output = c.module_context.encode(
        sources, request, report, "lib.score", c.module_context.LIMIT
    )
    return sources, request, report, raw, output


class CostTests(unittest.TestCase):
    def test_paired_fixtures_and_full_wires(self):
        for padding in (0, 32):
            sources, request, report, raw, output = synthetic(padding)
            with patch.object(c.modules, "validate", return_value=report) as validate:
                self.assertEqual(
                    c.validate(sources, padding, request, raw, output), report
                )
                self.assertEqual(validate.call_args.args[:2], (sources, request))
            self.assertEqual(len(report["functions"]), padding + 2)
            self.assertEqual(len(report["calls"]), 2)
            self.assertEqual(len(report["imports"]), 1)
        with self.assertRaises(ValueError):
            c.fixture(True)

    def test_inventory_and_neighborhood_mutations_refused(self):
        sources, request, report, raw, output = synthetic(0)
        variants = []
        bad = copy.deepcopy(report)
        bad["calls"].pop()
        variants.append((bad, output))
        bad = copy.deepcopy(report)
        bad["imports"][0]["start"] += 1
        variants.append((bad, output))
        bad = copy.deepcopy(report)
        bad["functions"][0]["name_start"] += 1
        variants.append((bad, output))
        modified = json.loads(output)
        modified[4].pop()
        variants.append((report, json.dumps(modified).encode() + b"\n"))
        for i, (bad, compact) in enumerate(variants):
            with (
                self.subTest(case=i),
                patch.object(c.modules, "validate", return_value=bad),
            ):
                with self.assertRaises(ValueError):
                    c.validate(sources, 0, request, raw, compact)
        with self.assertRaises(ValueError):
            c.validate(sources, 0, request, raw.rstrip(b"\n"), output)


if __name__ == "__main__":
    unittest.main()
