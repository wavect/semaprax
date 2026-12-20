"""Reconstruct the archived repair exchanges without invoking either compiler."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import feedback as f
from feedback import live, c, w
import lint_examples as examples


def archive(name):
    return json.loads((c.HERE / (name + ".json")).read_bytes())


class Feedback(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = archive("feedback")
        cls.paired = archive("fourth")
        cls.sweep = archive("lint_examples")
        cls.enc = c.encoders()

    def test_pins(self):
        for name, expected in {
            "feedback": "493a138fc93e9d3de077a2fd27dbc0acf1c3d501909e923f230e9454776f13f5",
            "fourth": "5b43237c5a6a53be87e17eb5f360efcc996b5bba9e2d5d0ce86c3542dc83348f",
            "lint_examples": "5aed047a5492ddd200c7934a8d11cc2c8fba0abe94ee10b24c3d8df5853ed1b0",
        }.items():
            self.assertEqual(
                c.digest((c.HERE / (name + ".json")).read_bytes()), "sha256:" + expected
            )
        for key in ["compiler", "runtime", "sdk", "frontend"]:
            self.assertEqual(self.data["tools"][key], self.paired["tools"][key])
        for path, digest in self.data["tools"]["drivers"].items():
            self.assertEqual(c.digest((c.ROOT / path).read_bytes()), digest, path)
        self.assertEqual(self.paired["tools"]["drivers"], live.local_pins())
        self.assertEqual(self.sweep["compiler"], self.data["tools"]["compiler"])
        self.assertEqual(
            self.sweep["driver"], c.digest(Path(examples.__file__).read_bytes())
        )

    def test_outcomes(self):
        previous = archive("third")
        self.assertEqual(self.paired["thera_revision"], c.THERA)
        for key in ("upstream", "totals"):
            self.assertEqual(self.paired[key], previous[key])
        self.assertEqual(set(self.paired["cases"]), set(previous["cases"]))
        for key, value, _ in live.sources():
            row = self.paired["cases"][key]
            self.assertEqual(row["source"], previous["cases"][key]["source"])
            self.assertEqual(row.get("thera"), previous["cases"][key].get("thera"))
            c.agree(row["spx"]["lanes"], value)

    def test_review(self):
        def counts(parts):
            return {k: sum(c.measure(x, self.enc)[k] for x in parts) for k in w.UNITS}

        def verify(cost, inputs, outputs):
            self.assertEqual(
                cost,
                {
                    "request": counts(inputs),
                    "reply": counts(outputs),
                    "combined": counts(inputs + outputs),
                },
            )

        def typo(source, name):
            left, marker, right = source.rpartition(name.encode() + b"(")
            self.assertTrue(marker)
            return left + name[:-1].encode() + b"z(" + right

        cases = {k: p for k, _, p in live.sources()}
        for label, suffix in (("original", ""), ("edited", "-edited")):
            row = self.data["phases"][label]
            local, other, broken, foreign = [], [], [], []
            for key in c.PAIRS:
                draft, control = w.compact.inputs(cases[key + suffix])
                helper, entry = draft.split(b"fn main()->i64\n")
                local.append(helper + b"return " + entry.splitlines()[1] + b"\n")
                other.append(control)
                broken.append(typo(local[-1], key))
                foreign.append(typo(control, key))
            batch = b"---\n".join(broken)
            fixed = b"---\n".join(local)
            review = row["review"]
            self.assertEqual(review["source_sha256"], c.digest(batch))
            self.assertEqual(review["projection"]["members"], 6)
            failures = review["projection"]["failures"]
            self.assertEqual([x["member"] for x in failures], list(range(1, 7)))
            brief = []
            offset = 0
            for i, (name, err, part) in enumerate(
                zip(c.PAIRS, failures, broken, strict=True), 1
            ):
                bad = name[:-1] + "z"
                start = offset + part.rindex(bad.encode() + b"(")
                end = offset + part.rindex(b")") + 1
                offset += len(part) + 4
                self.assertEqual(err["range"], [start, end])
                self.assertEqual(err["code"], "SPX-T203")
                hint = "did you mean " + chr(96) + name + chr(96) + "?"
                self.assertEqual(err["help"], hint)
                brief.append(f"{i}@{start}..{end} SPX-T203 {hint}\n")
                self.assertIn(f"{name}.thera:", row["thera"][0])
                self.assertIn("undefined name: " + bad, row["thera"][0])
            self.assertEqual(row["brief"], "".join(brief))
            report = (
                json.dumps(
                    review, sort_keys=True, ensure_ascii=False, separators=(",", ":")
                ).encode()
                + b"\n"
            )
            for mode, opt, reply in (
                ("structured", b"", report),
                ("brief", b" --brief", row["brief"].encode()),
            ):
                verify(
                    row["costs"][mode],
                    [
                        b"semaprax editor-buffer sketch-review 4096"
                        + opt
                        + b"\n"
                        + batch,
                        b"semaprax editor-buffer sketch-check\n" + fixed,
                    ],
                    [reply, b"ok 6\n"],
                )
            check = b"thera check .\n"
            self.assertEqual(
                row["thera"][1], "Checked 6 source files; 0 issues found.\n"
            )
            verify(
                row["costs"]["thera"],
                [check, *foreign, check, *other],
                [s.encode() for s in row["thera"]],
            )

    def test_warnings(self):
        self.assertEqual(set(self.data["lint"]), set(f.PROBES))
        for key, (prefix, tail, expected) in f.PROBES.items():
            probe = self.data["lint"][key]
            local = (
                'module lint;\n@id("app.main") fn main() -> i64 { '
                + prefix
                + tail
                + " }\n"
            )
            other = "fn main() -> Int { " + prefix + "return " + tail + "; }\n"
            self.assertEqual(
                probe["inputs"], [c.digest(x.encode()) for x in (local, other)]
            )
            self.assertEqual(
                [
                    r["code"]
                    for r in probe["semaprax"]
                    if r["code"].startswith("SPX-LINT")
                ],
                expected,
            )
            self.assertEqual(
                "unused-variable" in probe["thera"]["check"], key == "unused"
            )
            self.assertEqual(probe["thera"]["lint"], "0 suggestion(s)\n")

    def test_examples(self):
        rows = self.sweep["results"]
        self.assertEqual(set(rows), {p.name for p in examples.examples()})
        for path in examples.examples():
            row = rows[path.name]
            self.assertEqual(row["source"], c.digest(path.read_bytes()))
            self.assertEqual(row["exit"], 0, path.name)
            self.assertEqual(row["diagnostics"], [], path.name)
