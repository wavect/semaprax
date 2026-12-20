"""Verify installed workflow costs independently of the compiler."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compact
import installed as tool
from installed import c, live, draft


class Installed(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.enc = c.encoders()
        cls.data = json.loads((c.HERE / "installed.json").read_bytes())

    def test_page_controls(self):
        for raw in (
            b"",
            b"matches 0 start 0\ncomplete\n",
            b"matches 1 start 0\na\ncomplete",
            b"matches 1 start 1\na\ncomplete\n",
            b"matches 1 start 0\na\nnext x\n",
            b"matches 1 start 0\na\na\ncomplete\n",
            b"x" * 1025,
        ):
            with self.assertRaises(ValueError):
                tool.parse_page(raw, ["a"])
        tool.parse_page(b"matches 1 start 0\na\ncomplete\n", ["a"])

    def test_whole_request(self):
        expected = {}
        for key, _, pair in live.sources():
            if "thera" not in pair:
                continue
            raw = draft(pair["spx"])
            expected[key] = {
                k: c.measure(v, self.enc)
                for k, v in {
                    "draft": raw,
                    "reply": pair["spx"],
                    "thera": pair["thera"],
                    "request": b"semaprax editor-buffer create 4096\n" + raw,
                }.items()
            }
        self.assertEqual(len(expected), 12)
        self.assertEqual(self.data["cases"], expected)
        self.assertEqual(self.data["totals"], tool.totals(expected))

    def test_lookup_transcripts(self):
        self.assertEqual(set(self.data["library"]), set(tool.LOOKUPS))
        for query, ids in tool.LOOKUPS.items():
            body = (
                "\n".join([f"matches {len(ids)} start 0", *ids, "complete", ""])
            ).encode()
            request = f"semaprax help library find:{query}:0\n".encode()
            row = self.data["library"][query]
            self.assertEqual(
                row["discovery"],
                {
                    "request": c.measure(request, self.enc),
                    "reply": c.measure(body, self.enc),
                },
            )
            self.assertEqual(set(row["cards"]), set(ids))
            for key, card in row["cards"].items():
                self.assertEqual(
                    card["request"],
                    c.measure(f"semaprax help library {key}\n".encode(), self.enc),
                )

    def test_oracles_and_tool_binding(self):
        self.assertEqual(
            self.data["tools"]["drivers"][
                str((c.HERE / "installed.py").relative_to(c.ROOT))
            ],
            c.digest((c.HERE / "installed.py").read_bytes()),
        )
        self.assertEqual(
            self.data["tools"]["prior"],
            c.digest((c.HERE / "observed.json").read_bytes()),
        )
        rerun = json.loads((c.HERE / "integrated.json").read_bytes())
        old = json.loads((c.HERE / "observed.json").read_bytes())
        self.assertEqual(self.data["tools"]["compiler"], rerun["tools"]["compiler"])
        self.assertEqual(rerun["tools"]["drivers"], live.local_pins())
        self.assertEqual(rerun["upstream"], old["upstream"])
        self.assertEqual(rerun["totals"], old["totals"])
        self.assertEqual(set(rerun["cases"]), set(old["cases"]))
        for key, value, _ in live.sources():
            row = rerun["cases"][key]
            self.assertEqual(row["source"], old["cases"][key]["source"])
            self.assertEqual(row.get("thera"), old["cases"][key].get("thera"))
            c.agree(row["spx"]["lanes"], value)
        hints = self.data["diagnostics"]
        self.assertIn("repair", hints["local"])
        self.assertIn("std.int.decimal.canonicalize", hints["canonicaliz"]["hint"])
        self.assertIn("std.env.index-of", hints["index_of"]["hint"])
        self.assertNotIn("did you mean", hints["read_u16_xe"]["hint"])

    def test_receipt_bytes(self):
        for name, expected in {
            "installed": "3036d62c31ab363ac32a405c91349768fd957b00b419b00de78bdc9dc7ff4d00",
            "integrated": "d0b130e642e304cbf315c0b83d453f726b39791f9d3dd3685dc84eac9aff8bd5",
            "compact": "d8aa6929962a3b054e02b143df6da68aab2bda96d98c28553fc58baa7dafd01c",
            "guide": "c012ffbc3d6bc7851b46aacd99d502cb2d13cb6f77ca563702d9db3fb2cd79eb",
        }.items():
            self.assertEqual(
                c.digest((c.HERE / (name + ".json")).read_bytes()),
                "sha256:" + expected,
                name,
            )

    def test_whitespace_control(self):
        receipt = json.loads((c.HERE / "compact.json").read_bytes())
        expected = {
            k: compact.measure(pair, self.enc)
            for k, _, pair in live.sources()
            if "thera" in pair
        }
        self.assertEqual(receipt["cases"], expected)
        self.assertEqual(receipt["totals"], tool.totals(expected))
        paired = json.loads((c.HERE / "integrated.json").read_bytes())
        for name in ("compiler", "runtime", "frontend", "sdk"):
            self.assertEqual(receipt["tools"][name], paired["tools"][name])
        for path, digest in receipt["tools"]["drivers"].items():
            self.assertEqual(c.digest((c.ROOT / path).read_bytes()), digest, path)

    def test_guide_inventory(self):
        guide = json.loads((c.HERE / "guide.json").read_bytes())
        self.assertEqual(guide["compiler"], self.data["tools"]["compiler"])
        self.assertEqual(guide["requested"], [r["case"] for r in guide["results"]])
        self.assertEqual(len(guide["results"]), 11)
        self.assertEqual(
            {r["case"]: r["i64"] for r in guide["results"]},
            {
                "hello": 42,
                "convert": 25,
                "recursion": 55,
                "data": 30,
                "rules": 2,
                "static_text": 3,
                "buffer": 0,
                "buffer_loop": 0,
                "tally": 2,
                "constructor": 42,
                "vec": 42,
            },
        )
