"""Controls for source, guide, lesson and replay bindings."""

import importlib.util
import json
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "teaching_measure", Path(__file__).with_name("measure.py")
)
measure = importlib.util.module_from_spec(spec)
spec.loader.exec_module(measure)

GUIDE = b"""# Guide

## Habits from other languages: diagnostic examples

<!-- expect: SPX-P220 -->
```semaprax
module bad.constructor;
```

## Next
End.
"""


def lesson():
    source = measure.source_for(GUIDE)
    row = measure.search.extract(GUIDE)[0]
    return source, dict(
        schema="semaprax.guide-context.v1",
        authority="none",
        mode="diagnostic",
        compiler="sha256:compiler",
        guide=measure.sha(GUIDE),
        source_sha256=measure.sha(source),
        code="SPX-P220",
        rows=[row],
    )


class Controls(unittest.TestCase):
    def test_live_lesson_requires_bound_guide_compiler_source_and_code(self):
        source, doc = lesson()

        def validate(d, guide=GUIDE, binary="sha256:compiler", data=source):
            return measure.validate_context(
                measure.search.encode(d),
                mode="diagnostic",
                binary=binary,
                guide=guide,
                source=data,
            )

        self.assertEqual(validate(doc)["code"], "SPX-P220")
        for field, value in (
            ("code", "SPX-P106"),
            ("compiler", "sha256:old"),
            ("guide", "sha256:old"),
            ("source_sha256", "sha256:old"),
        ):
            mutated = json.loads(measure.search.encode(doc))
            mutated[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                validate(mutated)
        changed = json.loads(measure.search.encode(doc))
        changed["rows"][0]["source_sha256"] = "sha256:wrong"
        with self.assertRaises(ValueError):
            validate(changed)
        with self.assertRaises(ValueError):
            validate(doc, data=b"different source\n")
        with self.assertRaises(ValueError):
            validate(doc, guide=GUIDE + b"changed\n")

    def test_section_exact_and_no_silent_substitution(self):
        content = measure.context.section(GUIDE, measure.SECTION).decode()
        doc = dict(
            schema="semaprax.guide-context.v1",
            authority="none",
            mode="section",
            compiler="sha256:compiler",
            guide=measure.sha(GUIDE),
            heading=measure.SECTION,
            section=content,
            rows=measure.search.extract(content.encode()),
        )
        wire = measure.search.encode(doc)
        measure.validate_context(
            wire, mode="section", binary="sha256:compiler", guide=GUIDE
        )
        doc["section"] += "stale"
        with self.assertRaises(ValueError):
            measure.validate_context(
                measure.search.encode(doc),
                mode="section",
                binary="sha256:compiler",
                guide=GUIDE,
            )

    def test_compact_section_reconstructs_checked_rows_and_refuses_drift(self):
        content = measure.context.section(GUIDE, measure.SECTION).decode()
        rows = measure.search.extract(content.encode())
        full = dict(
            schema="semaprax.guide-context.v1",
            authority="none",
            mode="section",
            compiler="sha256:compiler",
            guide=measure.sha(GUIDE),
            heading=measure.SECTION,
            section=content,
            rows=rows,
        )
        compact = dict(
            full,
            schema="semaprax.guide-context-compact.v1",
            rows=[{k: v for k, v in row.items() if k != "source"} for row in rows],
        )
        full_wire, compact_wire = (
            measure.search.encode(full),
            measure.search.encode(compact),
        )
        checked = measure.validate_compact_section(
            full_wire, compact_wire, binary="sha256:compiler", guide=GUIDE
        )
        self.assertEqual(checked["section"], full["section"])
        self.assertTrue(all("source" not in row for row in checked["rows"]))
        for mutation in (
            "heading",
            "digest",
            "expectation",
            "missing",
            "extra_source",
            "schema",
        ):
            broken = json.loads(compact_wire)
            if mutation == "heading":
                broken["rows"][0]["heading"] = "wrong"
            elif mutation == "digest":
                broken["rows"][0]["source_sha256"] = "sha256:wrong"
            elif mutation == "expectation":
                broken["rows"][0]["expected"] = "SPX-P203"
            elif mutation == "missing":
                broken["rows"] = []
            elif mutation == "extra_source":
                broken["rows"][0]["source"] = rows[0]["source"]
            else:
                broken["schema"] = "semaprax.guide-context.v1"
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                measure.validate_compact_section(
                    full_wire,
                    measure.search.encode(broken),
                    binary="sha256:compiler",
                    guide=GUIDE,
                )
        with self.assertRaises(ValueError):
            measure.validate_compact_section(
                full_wire, compact_wire + b" ", binary="sha256:compiler", guide=GUIDE
            )

    def test_wrong_and_ambiguous_source_fixture_refuse(self):
        with self.assertRaises(ValueError):
            measure.source_for(GUIDE.replace(b"SPX-P220", b"SPX-P203"))
        duplicate = GUIDE.replace(
            b"## Next",
            b"<!-- expect: SPX-P220 -->\n```semaprax\nmodule bad.constructor;\n```\n\n## Next",
        )
        with self.assertRaises(ValueError):
            measure.source_for(duplicate)

    def test_receipt_replay_is_exact(self):
        receipt = {"schema": "measurement", "sha256": "a", "cost": 7}
        wire = measure.encode(receipt)
        measure.verify_receipt(wire, receipt)
        for stale in (wire + b" ", wire.replace(b'"a"', b'"b"'), b"{}\n"):
            with self.assertRaises(ValueError):
                measure.verify_receipt(stale, receipt)

    def test_duplicate_json_and_noncanonical_receipt_refuse(self):
        source, doc = lesson()
        raw = measure.search.encode(doc)
        for broken in (raw[:-1], raw.replace(b"{", b'{"schema":"duplicate",', 1)):
            with self.assertRaises(ValueError):
                measure.validate_context(
                    broken,
                    mode="diagnostic",
                    binary="sha256:compiler",
                    guide=GUIDE,
                    source=source,
                )


if __name__ == "__main__":
    unittest.main()
