import importlib.util
import json
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "nesting_trial", Path(__file__).with_name("measure.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class Controls(unittest.TestCase):
    def test_exact_width_and_depth(self):
        for size in m.SIZES:
            for shape in ["width", "depth"]:
                data = m.sources(shape, size)
                self.assertEqual(data["compiler"], data["previous"])
                for source in data.values():
                    if shape == "width":
                        self.assertEqual(source.count(b"a < b"), size)
                    else:
                        self.assertEqual(source.count(b" && "), size - 1)
        with self.assertRaises(ValueError):
            m.sources("depth", 2000)

    def test_requires_an_actual_footer_or_located_refusal(self):
        def wire(**kw):
            return json.dumps(kw).encode() + b"\n"

        data = wire(
            path="probe.spx",
            code="SPX-P207",
            severity="error",
            location=dict(start=1, end=2),
        )
        self.assertEqual(m.classify("compiler", 1, data, b"", b"xx"), "SPX-P207")
        for code, out, err, source in [
            (0, data, b"", b"xx"),
            (1, data, b"", b"x"),
            (1, data, b"warning", b"xx"),
            (1, data.replace(b"P207", b"P106"), b"", b"xx"),
            (0, b'{"status":"verified","status":"accepted"}\n', b"", b"xx"),
        ]:
            with self.assertRaises(ValueError):
                m.classify("compiler", code, out, err, source)
        good = wire(file="probe.ail", passed=True, error_count=0, errors=[])
        self.assertEqual(m.classify("ailang", 0, good, b"", b""), "accepted")
        with self.assertRaises(ValueError):
            m.classify("ailang", 0, good.replace(b"true", b"1"), b"", b"")

    def test_batch_requires_original_order_and_matching_single_responses(self):
        facts = [
            dict(outcome="accepted", source=s, response=m.sha(b'{"a":1}\n'))
            for s in ["a", "b"]
        ]
        items = [
            dict(index=i, source=s, exit=0, rows=[{"a": 1}])
            for i, s in enumerate(["a", "b"])
        ]

        def validate(rows):
            m.validate_batch(
                json.dumps(dict(schema="semaprax.check-batch.v1", items=rows)).encode()
                + b"\n",
                0,
                b"",
                facts,
            )

        validate(items)
        for rows in [
            items[::-1],
            items[:1],
            [items[0], items[0]],
            [items[0], dict(items[1], rows=[{"a": 2}])],
            [dict(items[0], exit=False), items[1]],
        ]:
            with self.assertRaises(ValueError):
                validate(rows)
