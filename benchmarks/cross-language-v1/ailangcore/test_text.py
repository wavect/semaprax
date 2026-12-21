"""Verify the stored text comparison without invoking SDK binaries."""

from copy import deepcopy
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import text as t  # noqa: E402

s = t.s
ARCHIVE = "81536d600c729bc5069519cfc94e02d133d51ac1b072d83dd9a644731ea97f1f"


def check_bundle(d):
    s.require(
        d["mode"] == "off" and d["diagnostics"] == ["status=ok vm_code=AIVM000 pc=7"],
        "wrong debug mode",
    )
    s.require(
        d["exit"] == 0 and d["stdout"] == "Ok#ok1(type=int value=0)\n", "wrong root"
    )
    s.require(
        not d["matchesGolden"]
        and d["golden"] != d["stdout"]
        and "type=void" in d["golden"],
        "wrong golden",
    )
    s.require(
        d["modular"] == dict(exit=2, stdout=t.MODULAR, stderr=""), "wrong launcher"
    )
    s.require(
        d["structured"] == dict(events=[], syscalls=[], trace=[]), "invented events"
    )
    s.require(sorted(d["files"]) == list(t.ARTIFACTS), "partial capture")
    for f, body in (
        ("vm_trace.toml", b"trace = []\n"),
        ("events.toml", b"events = [\n]\n"),
        ("syscalls.toml", b"syscalls = []\n"),
    ):
        s.require(
            d["files"][f] == dict(bytes=len(body), sha256=s.digest(body)),
            "changed contents",
        )
    s.require(
        d["counters"]
        == dict(
            bytes_arena_high_water=0, string_arena_high_water=12, node_high_water=1
        ),
        "counter drift",
    )
    s.require(
        "<SDK>/ailang" in d["stderr"]
        and "enter target=sys.process.args" in d["stderr"],
        "missing runtime activity",
    )


def check_rows(rows):
    expected = {
        "count": 6,
        "width": 12,
        "octet": 240,
        "repeat": 5,
        "prefix": 7,
        "astral": 0x1F642,
        "past": -1,
    }
    s.require(set(expected) == set(rows), "missing cases")
    for key, n in expected.items():
        row = rows[key]
        s.require(type(row["expected"]) is int and row["expected"] == n, "bad oracle")
        spx = dict(exit=0, stdout=f"{n}\n", stderr="")
        s.require(
            row["semaprax"]["runs"] == dict(interpreter=spx, native=spx, web=spx),
            "SEMAPRAX drift",
        )
        target = t.CASES[key][1]
        s.require(
            row["semaprax"]["calls"] == (["unicode." + target] if target else []),
            "wrong callee",
        )
        other = row["ai"]
        if key in ("astral", "past"):
            s.require(
                other == dict(build=dict(exit=2, stderr=t.UNSUPPORTED, stdout="")),
                "invented run",
            )
        else:
            ai = dict(exit=n & 255, stdout=f"Ok#ok1(type=int value={n})\n", stderr="")
            s.require(
                other["build"]["exit"] == 0
                and other["runs"] == dict(nativeVM=ai, ai=ai, browser=ai),
                "VM drift",
            )


class Text(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raw = (t.e.HERE / "text.json").read_bytes()
        s.require(
            s.digest(raw) == ARCHIVE
            and b"/Volumes/" not in raw
            and b"/Users/" not in raw,
            "archive drift",
        )
        cls.doc = json.loads(raw)
        s.require(raw == s.encode(cls.doc) + b"\n", "noncanonical evidence")

    def test_sources_and_costs(self):
        self.assertEqual(self.doc["schema"], "semaprax.ailangcore-text.v1")
        self.assertEqual(self.doc["message"], "A\u00e9\U0001f642e\u0301\u00e9")
        enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}
        for rel, h in self.doc["tools"]["drivers"].items():
            self.assertEqual(s.pin(s.ROOT / rel), h)
        for key, row in self.doc["cases"].items():
            for name, data in zip(("app.aos", "app.spx"), t.sources(key), strict=True):
                record = row["source"][name]
                self.assertEqual(record["text"].encode(), data)
                self.assertEqual(record["bytes"], len(data))
                for k, codec in enc.items():
                    self.assertEqual(record[k], len(codec.encode(data.decode())))

    def test_debug_bundle(self):
        check_bundle(self.doc["debug"])
        for k, bad in (
            ("matchesGolden", True),
            ("mode", "record"),
            ("files", {}),
            ("structured", {"events": [{}]}),
        ):
            with self.assertRaises(ValueError):
                check_bundle({**self.doc["debug"], k: bad})

    def test_results_and_refusals(self):
        check_rows(self.doc["cases"])
        rows = deepcopy(self.doc["cases"])
        rows["astral"]["ai"]["runs"] = {}
        with self.assertRaisesRegex(ValueError, "invented run"):
            check_rows(rows)

    def test_missing_and_mutated_outputs(self):
        for lane, mode in [("semaprax", "interpreter"), ("ai", "browser")]:
            for changes in ({"exit": -1}, {"stdout": "wrong"}):
                rows = deepcopy(self.doc["cases"])
                rows["octet"][lane]["runs"][mode].update(changes)
                with self.assertRaises(ValueError):
                    check_rows(rows)
            rows = deepcopy(self.doc["cases"])
            del rows["octet"][lane]["runs"][mode]
            with self.assertRaises(ValueError):
                check_rows(rows)

    def test_batch_cost(self):
        import query_cost as q

        raw = (s.HERE / "query_cost.json").read_bytes()
        self.assertEqual(
            s.digest(raw),
            "f163b417e794005eacdde8394e9b8f9e1fe35321818cbb2875a585267b28c0e2",
        )
        doc = json.loads(raw)
        for rel, h in doc["tools"]["files"].items():
            self.assertEqual(s.pin(s.ROOT / rel), h)
        req = doc["request"]["text"].encode()
        reply = doc["reply"]["text"].encode()
        wasm = doc["artifacts"]["app.wasm"]["sha256"]
        self.assertEqual(
            [self.doc["cases"][name]["expected"] for name in doc["order"]],
            json.loads(reply)["results"],
        )
        rebuilt = q.record(req, reply, wasm)
        for k, v in rebuilt.items():
            self.assertEqual(doc[k], v)
        for a, b, h in (
            (req + b"\n", reply, wasm),
            (req, reply[:-1], wasm),
            (req, reply, "0" * 64),
            (req, reply.replace(b"240", b"241"), wasm),
        ):
            with self.assertRaises(ValueError):
                q.record(a, b, h)
