"""Reconstruct summaries and both token counts without executing either SDK."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import study as s  # noqa: E402

ARCHIVE = "6e8fa3a8659995c9600b4c0897962615ac2d82dec003f67058768543779774f0"


def sha(raw):
    return "sha256:" + s.digest(raw)


def span(d):
    loc = d["location"]
    return None if loc is None else [loc["start"], loc["end"]]


class Study(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raw = (s.HERE / "local.json").read_bytes()
        if s.digest(raw) != ARCHIVE:
            raise ValueError("archive drift")
        cls.doc = json.loads(raw)
        cls.enc = {n: s.tiktoken.get_encoding(n) for n in s.ENCODINGS}

    def cost(self, raw, counts):
        self.assertEqual(
            counts,
            {
                "bytes": len(raw),
                **{n: len(codec.encode(raw.decode())) for n, codec in self.enc.items()},
            },
        )

    def test_driver_bytes_and_cli_identity(self):
        self.assertEqual(self.doc["schema"], "semaprax.ailangcore-study.v1")
        tools = self.doc["tools"]
        for name, value in tools["drivers"].items():
            self.assertEqual(s.pin(s.ROOT / name), value, name)
        review = self.doc["reviews"]
        cli = json.loads(review["compatibility"]["wire"])
        self.assertEqual(cli["probes"], 11)
        self.assertEqual(cli["authority"], "none")
        for key in ["compatibility", "handoff"]:
            self.assertEqual(
                json.loads(review[key]["wire"])["compiler"],
                "sha256:" + tools["compiler"],
            )

    def test_sdk_front_door_and_private_parser(self):
        sdk = self.doc["sdk"]
        self.assertEqual((sdk["sha256"], sdk["upstream"]), (s.SDK_SHA, s.UPSTREAM))
        self.assertEqual(sdk["runtime"]["aivmVersion"], "0.0.1-rc.9")
        self.assertIn("doctor", sdk["manifest"])
        self.assertNotIn("doctor", sdk["payloads"])
        self.assertIn("parse-check", sdk["payloads"])
        p = sdk["probes"]
        for k, r in p.items():
            self.cost(r["out"].encode(), r["cost"])
        for k in ("doctor", "publicParse"):
            self.assertTrue(p[k]["public"])
            self.assertEqual(p[k]["status"], 2)
            self.assertIn("CLI001", p[k]["out"])
        self.assertIn("0.0.1-dev", p["version"]["out"])
        self.assertEqual(p["clean"]["out"], p["name"]["out"])
        self.assertEqual(p["multi"]["out"], p["syntax"]["out"])
        self.assertNotIn("second.aos", p["multi"]["out"])
        self.assertIn("second.aos", p["reverse"]["out"])
        self.assertIn("AILANG007", p["missing"]["out"])
        for name, data in s.AOS.items():
            self.cost(data.encode(), sdk["inputs"][name])

    def test_every_run_and_focused_message(self):
        self.assertEqual(set(self.doc["batches"]), set(s.CASES))
        for name, sequence in s.CASES.items():
            record = self.doc["batches"][name]
            replies = record["replies"]
            inputs = [s.SOURCES[k] for k in sequence]
            request = s.encode(inputs)
            self.cost(request, record["request"])
            docs = {}
            for mode, r in replies.items():
                self.cost(r["wire"].encode(), r["cost"])
                docs[mode] = json.loads(r["wire"])
            for mode in ("triage", "verdict"):
                self.assertEqual(docs[mode]["request"], sha(request))
            runs = []
            errors = 0
            verdict = []
            for i, (src, item) in enumerate(
                zip(inputs, docs["batch"]["items"], strict=True)
            ):
                self.assertEqual(
                    (item["index"], item["source"]), (i, sha(src.encode()))
                )
                rows = [d for d in item["rows"] if d.get("status") != "verified"]
                bad = [d for d in rows if d["severity"] == "error"]
                errors += len(bad)
                self.assertEqual(item["exit"], int(bool(bad)))
                verdict.append([item["exit"], *rows])
                fields = []
                if rows:
                    first = (bad or rows)[0]
                    fields = [
                        len(bad),
                        len(rows) - len(bad),
                        first["code"],
                        span(first),
                    ]
                if runs and runs[-1][1:] == fields:
                    runs[-1][0] += 1
                else:
                    runs.append([1, *fields])
            self.assertEqual(record["exit"], int(errors > 0))
            self.assertEqual(docs["triage"]["runs"], runs)
            self.assertEqual(docs["verdict"]["items"], verdict)
            if errors:
                i = replies["focus"]["index"]
                self.cost(inputs[i].encode(), replies["focus"]["request"])
                status, *rows = verdict[i]
                self.assertEqual(
                    docs["focus"],
                    [
                        status,
                        *[
                            [d["severity"], d["code"], span(d), d["message"]]
                            for d in rows
                        ],
                    ],
                )
            else:
                self.assertNotIn("focus", replies)

    def test_review_boundaries(self):
        review = self.doc["reviews"]
        self.assertIs(review["sameVersionRefused"], True)
        for k, row in review.items():
            if k != "sameVersionRefused":
                self.cost(row["wire"].encode(), row["cost"])
        for state in ("missing", "unavailable"):
            lines = review[state + "Lines"]["wire"].splitlines()
            self.assertEqual(
                lines[0], f"all failed {state} " + sha(review[state]["wire"].encode())
            )
            self.assertEqual(len(lines), 4)
            self.assertTrue(all(" unobserved " in line for line in lines[1:]))
        change = json.loads(review["adapterCompact"]["wire"])
        self.assertFalse(change["match"])
        self.assertEqual(
            change["baseline"], sha(review["adapterBaseline"]["wire"].encode())
        )
        delta = change["changes"]["platform.token.finalize"]
        for field in ("effects", "required_authority", "interface_permits"):
            self.assertEqual(
                delta[field],
                dict(
                    excess=["platform.token.audit"],
                    shortfall=["platform.token.release"],
                ),
            )
        wire = review["handoff"]["wire"].encode()
        subjects = json.loads(wire)["project"]["subjects"]
        head, *rows = map(json.loads, review["relocated"]["wire"].splitlines())
        self.assertEqual(head[1:], [sha(wire), 4])
        self.assertEqual([r[0] for r in rows], ["acme.d", "acme.b", "acme.c", "acme.a"])
        self.assertEqual(
            rows,
            [
                [r[k] for k in ("name", "version", "direct", "subject_digest")]
                for r in subjects
            ],
        )
        self.assertEqual(
            subjects[0]["paths"],
            [["acme.a", mid, "acme.d"] for mid in ("acme.b", "acme.c")],
        )
