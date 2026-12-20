"""Exact file-read primitive recognition and conservative unknown controls."""

import json
import os
from pathlib import Path
import tempfile
import unittest
import fs_sites

SPX = os.getenv("SPX")


def expr(identity, kind, **kwargs):
    value = dict(id=identity, kind=kind, type_id="i64", ownership_mode="value")
    value.update(kwargs)
    return value


def sample(target=fs_sites.OP):
    arg = expr(
        "arg",
        "place",
        type_id="str",
        ownership_mode="borrow",
        place={"root": "p", "projections": []},
    )
    call = expr(
        "call",
        "call",
        type_id="string",
        ownership_mode="own",
        callee=target,
        args=[arg],
    )
    fn = dict(
        kind="function",
        id="main",
        persistent=True,
        effects=["fs.read"],
        requires_graph=[],
        ensures_graph=[],
        body=call,
    )
    return fs_sites.review.encode(
        dict(
            schema="semaprax.graph.v23",
            view={"kind": "module"},
            revision="sha256:" + "a" * 64,
            permits=["fs.read"],
            nodes=[fn],
        )
    )


class Model(unittest.TestCase):
    def test_exact_primitive_only_and_unknown_bound(self):
        doc = json.loads(fs_sites.build(sample(), b"source", "compiler", "main"))
        self.assertEqual(len(doc["sites"]), 1)
        self.assertEqual(doc["sites"][0]["required_effect"], "fs.read")
        self.assertEqual(doc["numeric_bound"], "unknown")
        other = json.loads(
            fs_sites.build(
                sample(fs_sites.OP + "-extra"), b"source", "compiler", "main"
            )
        )
        self.assertEqual(other["sites"], [])
        self.assertFalse(other["complete"])

    def test_wrong_ownership_and_missing_effect_refuse(self):
        g = json.loads(sample())
        g["nodes"][0]["body"]["args"][0]["ownership_mode"] = "value"
        with self.assertRaises(ValueError):
            fs_sites.build(fs_sites.review.encode(g), b"source", "compiler", "main")
        g = json.loads(sample())
        g["nodes"][0]["effects"] = ["filesystem.read"]
        with self.assertRaises(ValueError):
            fs_sites.build(fs_sites.review.encode(g), b"source", "compiler", "main")


@unittest.skipUnless(SPX, "set SPX for live graph")
class Live(unittest.TestCase):
    def test_checked_file_primitive_without_io(self):
        source = (
            'module audit;\npermit { fs.read }\n@id("app.main") fn main() -> i64 uses { fs.read } '
            '{ let name = "fixture"; let path = string_as_str(name); '
            "let contents = file_read_text(path); string_len(contents) }\n"
        ).encode()
        with tempfile.TemporaryDirectory() as work:
            work = Path(work).resolve()
            path = work / "fixture.spx"
            path.write_bytes(source)
            wire = fs_sites.generate(Path(SPX), path, "app.main", work)
            doc = json.loads(wire)
            self.assertEqual(len(doc["sites"]), 1)
            self.assertEqual(doc["sites"][0]["operation"], "core.host.file-read-text")
            self.assertEqual(doc["numeric_bound"], "unknown")
            self.assertFalse((work / "fixture").exists())
