"""Verify the eighth study offline from pinned source and recorded output."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from workspace import c, w, live, resident, unpack, encode
from test_scale import check_scale_replay


def archive(name):
    return json.loads((c.HERE / (name + ".json")).read_bytes())


class Workspace(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = archive("workspace")
        cls.paired = archive("eighth")
        cls.prior = archive("feedback")
        cls.enc = c.encoders()

    def test_pins(self):
        for name, value in {
            "workspace": "023a3880bd66698368737d20576a4a31a7c6f1ed0ea7e950b3b5e6f03ab1fdd3",
            "eighth": "1bba2bc98eae0d6cf7831b1561c99b64b6c0f86fa48fd37475af657cc9363a76",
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
        # The ninth run repeats this entire study with a newer adapter.
        # Keep the original receipt pinned above and verify all non-tool
        # observations byte-for-byte against the new live replay digest.
        replay = archive("discovery")
        self.assertEqual(
            c.digest((c.HERE / "discovery.json").read_bytes()),
            "sha256:a0aa86700ffee0dfb6f8c368bd6b5cc3c0d63e1b58a036e4d5b764a4c3164dd3",
        )
        self.assertEqual(
            replay["baseline"], c.digest((c.HERE / "workspace.json").read_bytes())
        )
        self.assertEqual(
            c.digest(encode(self.data | {"tools": replay["tools"]})), replay["replay"]
        )
        current = replay["tools"]["drivers"]
        self.assertTrue(tools["drivers"].keys() <= current.keys())
        for path, digest in tools["drivers"].items():
            if path not in {
                "scripts/editor_lsp/" + name
                for name in ("server.py", "session.py", "modules.py", "pull.py")
            }:
                self.assertEqual(current[path], digest, path)
        # The tenth receipt binds these same observations to the current
        # adapter. Verify both steps before accepting any changed driver.
        check_scale_replay(self)
        self.assertEqual(self.paired["tools"]["drivers"], live.local_pins())

    def test_outcomes(self):
        previous = archive("seventh")
        self.assertEqual(self.paired["thera_revision"], c.THERA)
        for key in ("upstream", "totals"):
            self.assertEqual(self.paired[key], previous[key])
        self.assertEqual(set(self.paired["cases"]), set(previous["cases"]))
        for key, value, _ in live.sources():
            row = self.paired["cases"][key]
            self.assertEqual(row["source"], previous["cases"][key]["source"])
            self.assertEqual(row.get("thera"), previous["cases"][key].get("thera"))
            c.agree(row["spx"]["lanes"], value)

    def measure(self, flow):
        for name, parts in (
            ("request", flow["requests"]),
            ("reply", flow["replies"]),
            ("combined", flow["requests"] + flow["replies"]),
        ):
            self.assertEqual(
                flow["costs"][name],
                {
                    key: sum(c.measure(part.encode(), self.enc)[key] for part in parts)
                    for key in w.UNITS
                },
            )

    def test_resident(self):
        resident.verify(self.data["resident"])

    def test_pulls(self):
        self.assertEqual(self.data["schema"], "semaprax.thera.workspace.v1")
        self.assertEqual(set(self.data["pulls"]), {"semaprax", "thera", "compact"})

        def packet(raw):
            value, left, _ = unpack(raw.encode())
            self.assertEqual(left, b"")
            return value

        for trace in self.data["pulls"].values():
            full = []
            for key in ["full", "delta"]:
                flow = trace[key]
                self.measure(flow)
                previous = None
                for i, (query, answer) in enumerate(
                    zip(flow["requests"], flow["replies"], strict=True)
                ):
                    request, reply = packet(query), packet(answer)
                    self.assertEqual(request["id"], i + 2)
                    self.assertEqual(request["method"], "textDocument/diagnostic")
                    self.assertEqual(reply["id"], i + 2)
                    result = reply["result"]
                    if key == "full":
                        full.append(result)
                        self.assertNotIn("previousResultId", request["params"])
                        self.assertEqual(result["kind"], "full")
                        self.assertEqual(bool(result["items"]), i < 2)
                    else:
                        self.assertEqual(
                            request["params"].get("previousResultId"), previous
                        )
                        if i % 2:
                            self.assertEqual(
                                result, dict(kind="unchanged", resultId=previous)
                            )
                        else:
                            self.assertEqual(result, full[i])
                            self.assertNotEqual(result["resultId"], previous)
                    previous = result["resultId"]
                self.assertEqual(len(flow["replies"]), 4)
            self.assertLess(
                trace["delta"]["costs"]["combined"]["o200k_base"],
                trace["full"]["costs"]["combined"]["o200k_base"],
            )

    def test_compact_content(self):
        pulls = self.data["pulls"]

        def first(mode):
            return unpack(pulls[mode]["delta"]["replies"][0].encode())[0]["result"][
                "items"
            ]

        self.assertEqual(
            first("compact"),
            [
                {k: row[k] for k in ("range", "severity", "message")}
                for row in first("semaprax")
            ],
        )
        self.assertEqual(
            pulls["compact"]["delta"]["requests"],
            pulls["semaprax"]["delta"]["requests"],
        )
        self.assertLess(
            pulls["compact"]["delta"]["costs"]["combined"]["o200k_base"],
            pulls["semaprax"]["delta"]["costs"]["combined"]["o200k_base"],
        )

    def test_references(self):
        refs = self.data["references"]
        for key in ("id", "position", "pages"):
            self.measure(refs[key])
        self.assertEqual(refs["id"]["replies"], refs["position"]["replies"])
        target = json.loads(refs["id"]["replies"][0])
        self.assertEqual(target["target"], "calculator.add")
        self.assertEqual(target["total"], 8)
        self.assertEqual(refs["stale"], "SPX-G533")
        cursor = None
        rows = []
        for request, raw in zip(
            refs["pages"]["requests"], refs["pages"]["replies"], strict=True
        ):
            self.assertLessEqual(len(raw.encode()), 850)
            part = json.loads(raw)
            self.assertEqual(part["offset"], len(rows))
            if cursor:
                self.assertTrue(request.endswith("--after " + cursor + "\n"))
            for k in ("schema", "total", "target", "graph_digest", "project_revision"):
                self.assertEqual(target[k], part[k])
            rows.extend(part["sites"])
            cursor = part["next"]
        self.assertIsNone(cursor)
        self.assertEqual(rows, target["sites"])
        self.assertEqual(
            {row["kind"] for row in rows},
            {"declaration_id", "declaration", "import_id", "alias", "call"},
        )
        for row in rows:
            data = (c.ROOT / "examples/calculator-project" / row["path"]).read_bytes()
            self.assertEqual(
                c.digest(
                    b"semaprax.semantic-review.source-digest.v1\0"
                    + len(data).to_bytes(8, "little")
                    + data
                ),
                row["source_digest"],
            )
            self.assertEqual(data[row["start"] : row["end"]].decode(), row["text"])

    def test_closed_consumers(self):
        row = self.data["thera_references"]
        self.assertIn("unrelated.thera", row["files"])
        self.assertEqual([k for k, _ in row["calls"]], ["app.thera", "other.thera"])
        self.assertEqual(
            [k for k, _ in row["including_declaration"]],
            ["app.thera", "core.thera", "other.thera"],
        )
        for name, span in row["including_declaration"]:
            a, b = span["start"], span["end"]
            self.assertEqual(a["line"], b["line"])
            self.assertEqual(
                row["files"][name].splitlines()[a["line"]][
                    a["character"] : b["character"]
                ],
                "add",
            )
