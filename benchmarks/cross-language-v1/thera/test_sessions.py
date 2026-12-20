"""Verify the sixth study offline from pinned source and recorded output."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import repairs as r
from repairs import c, w, f, live


def archive(name):
    return json.loads((c.HERE / (name + ".json")).read_bytes())


class Sessions(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = archive("sessions")
        cls.paired = archive("sixth")
        cls.prior = archive("feedback")
        cls.enc = c.encoders()

    def test_pins(self):
        for name, value in {
            "sessions": "4e3bdc00fd3321672a4aa1cf923c591a82e1921d23f32b49eec8e7dc47bddb07",
            "sixth": "34da7654f33d4b23a33a126f1c41fa8eda70576cb18a19ab7c5ddd4152fb263c",
        }.items():
            self.assertEqual(
                c.digest((c.HERE / (name + ".json")).read_bytes()), "sha256:" + value
            )
        tools = self.data["tools"]
        self.assertEqual(
            tools["baseline"], c.digest((c.HERE / "feedback.json").read_bytes())
        )
        for key in ["compiler", "runtime", "sdk", "frontend"]:
            self.assertEqual(tools[key], self.paired["tools"][key])
        for path, digest in tools["drivers"].items():
            self.assertEqual(c.digest((c.ROOT / path).read_bytes()), digest, path)
        self.assertEqual(self.paired["tools"]["drivers"], live.local_pins())

    def test_outcomes(self):
        previous = archive("fifth")
        self.assertEqual(self.paired["thera_revision"], c.THERA)
        for key in ("upstream", "totals"):
            self.assertEqual(self.paired[key], previous[key])
        self.assertEqual(set(self.paired["cases"]), set(previous["cases"]))
        for key, value, _ in live.sources():
            row = self.paired["cases"][key]
            self.assertEqual(row["source"], previous["cases"][key]["source"])
            self.assertEqual(row.get("thera"), previous["cases"][key].get("thera"))
            c.agree(row["spx"]["lanes"], value)

    def test_transcripts(self):
        def counts(*parts):
            return {k: sum(c.measure(x, self.enc)[k] for x in parts) for k in w.UNITS}

        def verify(requests, replies, record):
            self.assertEqual(
                record,
                {
                    "request": counts(*requests),
                    "reply": counts(*replies),
                    "combined": counts(*requests, *replies),
                },
            )

        for label, suffix in (("original", ""), ("edited", "-edited")):
            before = self.prior["phases"][label]
            row = self.data["phases"][label]
            local, foreign = zip(*f.payloads(suffix), strict=True)
            fixed = w.batch_bytes(local)

            def change(files):
                result = []
                for data, name in zip(files, c.PAIRS, strict=True):
                    i = data.rindex(name.encode() + b"(") + len(name) - 1
                    result.append(data[:i] + b"z" + data[i + 1 :])
                return result

            batch = w.batch_bytes(change(local))
            expected = archive("repairs")["phases"][label]["edits"]
            plan = expected["response"]
            self.assertEqual(r.apply(batch, plan), fixed)
            self.assertEqual(
                row["resend"],
                {"semaprax": expected["costs"], "thera": before["costs"]["thera"]},
            )

            def frame(raw):
                return str(len(raw)).encode() + b"\n" + raw

            first = b"semaprax editor-buffer sketch-session 4096\n" + frame(batch)
            accept = f"accept 0 {c.digest(batch)[7:]}\n".encode()
            replies = [
                json.dumps(plan, separators=(",", ":")).encode() + b"\n",
                b"ok 1 6\n",
            ]
            cmd = b"thera check .\n"
            outputs = [s.encode() for s in before["thera"]]
            for mode, requests, responses in [
                ("session", [first, accept], replies),
                ("thera_free_edits", [cmd, *change(foreign), cmd], outputs),
            ]:
                flow = row[mode]
                self.assertEqual(flow["requests"], [x.decode() for x in requests])
                self.assertEqual(flow["replies"], [x.decode() for x in responses])
                verify(requests, responses, flow["costs"])
            verify([cmd, cmd], outputs, row["thera_preloaded_free_edits"])
            verify(
                [b"semaprax editor-buffer sketch-session 4096\n", accept],
                replies,
                row["session_preloaded"],
            )
            verify(
                [
                    b"semaprax editor-buffer sketch-review 4096 --edits\n",
                    b"semaprax editor-buffer sketch-check\n",
                ],
                [replies[0], b"ok 6\n"],
                row["semaprax_preloaded_free_edits"],
            )
            audit = [
                [accept, b"stale\n"],
                [f"edit 1 {len(fixed)} {len(fixed)} 1\n+".encode(), b"invalid 6\n"],
                [b"read 1\n", frame(fixed)],
            ]
            self.assertEqual(row["audit"], [[x.decode(), y.decode()] for x, y in audit])
            verify(
                [first, accept, *[x for x, _ in audit]],
                [*replies, *[y for _, y in audit]],
                row["with_audit"],
            )
            for index in (1, 2, 3):
                bad = json.loads(json.dumps(plan))
                if index == 1:
                    bad[1] = "0" * 64
                if index == 2:
                    bad[2] -= 1
                if index == 3:
                    bad[3][-1][1] += 1
                with self.assertRaises(ValueError):
                    r.apply(batch, bad)

    def test_fixes(self):
        local = self.data["lint"]["semaprax"]
        plan = local["plan"]
        self.assertEqual(plan["source"], c.digest(local["original"].encode()))
        self.assertEqual(
            plan["candidate"]["source"], c.digest(local["preview"].encode())
        )
        self.assertEqual(
            local["preview"], local["original"].replace("let hint", "let _hint")
        )
        self.assertIn("SPX-LINT003", local["strict"])
        self.assertEqual(
            json.loads(local["rechecked"].splitlines()[-1])["lint"]["total"], 0
        )
        first, fix, after = self.data["lint"]["thera"]
        self.assertEqual(first[:2], ["--fatal-warnings", 1])
        self.assertEqual(fix[:2], ["--fix", 0])
        self.assertEqual(fix[3], after[3])
        self.assertEqual(after[1], int("unused-variable" in after[2]))

    def test_links(self):
        for key in ("same", "renamed", "missing", "reused"):
            pair = self.data["links"][key]
            raw, report = pair["semaprax"]
            self.assertEqual(report["source_digest"], c.digest(raw.encode()))
            self.assertEqual(len(report["links"]), 1)
            row = report["links"][0]
            self.assertEqual(row["reference"], "calc.value")
            if key == "missing":
                self.assertIsNone(row["target"])
            else:
                self.assertEqual(row["target"]["id"], "calc.value")
                self.assertEqual(
                    row["target"]["name"], "value" if key == "same" else "amount"
                )
            source, code, out = pair["thera"]
            self.assertIn("See [value]", source)
            self.assertEqual(code, int(key in ("renamed", "missing")))
            self.assertEqual(out.count("(doc-reference)"), code)
