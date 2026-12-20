"""Verify the seventh study offline from pinned source and recorded output."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from incremental import c, w, f, live


def archive(name):
    return json.loads((c.HERE / (name + ".json")).read_bytes())


class Incremental(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = archive("incremental")
        cls.paired = archive("seventh")
        cls.prior = archive("feedback")
        cls.enc = c.encoders()

    def test_pins(self):
        for name, value in {
            "incremental": "d74eef8223c889670d7b658736e90aef4ec1acded2e93b72494c101af55e0eca",
            "seventh": "eef097b00a863c3114e99dd88c32ff2ca26bb55cd013acd2cc3b5276f300cce8",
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
        previous = archive("sixth")
        self.assertEqual(self.paired["thera_revision"], c.THERA)
        for key in ("upstream", "totals"):
            self.assertEqual(self.paired[key], previous[key])
        self.assertEqual(set(self.paired["cases"]), set(previous["cases"]))
        for key, value, _ in live.sources():
            row = self.paired["cases"][key]
            self.assertEqual(row["source"], previous["cases"][key]["source"])
            self.assertEqual(row.get("thera"), previous["cases"][key].get("thera"))
            c.agree(row["spx"]["lanes"], value)

    def test_dependents(self):
        for path, digest in self.data["overlay"]["sources"].items():
            self.assertEqual(
                c.digest((c.ROOT / "examples/calculator-project" / path).read_bytes()),
                digest,
            )
        checks = self.data["overlay"]["checks"]
        self.assertEqual(checks["same"], checks["restored"])
        for key, (request, response) in checks.items():
            self.assertTrue(response["cold"]["matched"])
            self.assertEqual(response["base_revision"], request["base_revision"])
            if key == "broken":
                self.assertEqual(response["status"], "rejected")
                self.assertNotIn("revision", response)
                self.assertGreater(response["total"], 0)
            else:
                changed = key == "body"
                self.assertEqual(response["status"], "verified")
                self.assertEqual(
                    response["revision"] != response["base_revision"], changed
                )
                self.assertEqual(response["work"]["modules_parsed"], int(changed))
                self.assertEqual(response["work"]["modules_reused"], 3 - int(changed))
                self.assertEqual(response["cold"]["work"]["modules_parsed"], 3)
                for flag in [
                    "full_cross_file_checks",
                    "full_link_and_profile_admission",
                    "full_HIR_validation",
                ]:
                    self.assertTrue(response["work"][flag])
        self.assertEqual(
            checks["body"][1]["dependencies"]["base"]["direct"],
            ["src/app.spx", "src/tests.spx"],
        )
        self.assertEqual(
            self.data["server"]["requests"], self.data["unsaved"]["requests"]
        )
        self.assertEqual(
            [len(x["items"]) for x in self.data["server"]["results"][4:8]], [0, 0, 1, 0]
        )
        for reply in self.data["unsaved"]["results"][4:8]:
            self.assertIn("cannot resolve import", reply["items"][0]["message"])

    def test_method_slots(self):
        self.assertEqual(self.data["thera_revision"], c.THERA)
        for i, (raw, reply, check) in enumerate(self.data["methods"]):
            upstream = self.data["server"]["results"][i + 1]
            self.assertEqual(upstream["activeParameter"], min(i, 1))
            self.assertEqual(
                [p["label"] for p in upstream["signatures"][0]["parameters"]],
                ["left: Int", "right: Int"],
            )
            if i == 2:
                self.assertIsNone(reply)
                self.assertIn("refused", check)
                continue
            self.assertEqual(reply["source_sha256"], c.digest(raw.encode()))
            item = reply["projection"]
            self.assertEqual(item["active"], i)
            self.assertEqual(item["target"], "counter.add")
            self.assertEqual(item["receiver"], "counter")
            option = item["options"][0]
            text = raw[: item["start"]] + option["text"] + raw[item["end"] :]
            self.assertEqual(option["candidate_sha256"], c.digest(text.encode()))
            self.assertEqual(check["source_sha256"], option["candidate_sha256"])
            self.assertEqual(check["projection"]["status"], "valid")

    def test_exchanges(self):
        traces = self.data["traces"]
        original = [a for a, _ in f.payloads("")]
        edited = [a for a, _ in f.payloads("-edited")]
        states = [w.batch_bytes(edited[:i] + original[i:]) for i in range(7)]
        states.append(states[0])
        self.assertEqual(
            traces["resend"]["requests"],
            ["semaprax editor-buffer sketch-check\n" + x.decode() for x in states],
        )

        def count(parts):
            return {
                k: sum(c.measure(x.encode(), self.enc)[k] for x in parts)
                for k in w.UNITS
            }

        def verify(flow):
            for name, parts in (
                ("request", flow["requests"]),
                ("reply", flow["replies"]),
                ("combined", flow["requests"] + flow["replies"]),
            ):
                self.assertEqual(flow["costs"][name], count(parts))

        verify(traces["resend"])
        for key in ["cold", "warm"]:
            flow = traces[key]
            verify(flow["exchange"])
            verify(flow["audit"])
            for i, (state, stats, readback) in enumerate(
                zip(
                    states,
                    flow["observations"],
                    flow["audit"]["replies"][1::2],
                    strict=True,
                )
            ):
                reused = 5 if key == "warm" and 1 <= i <= 6 else 0
                self.assertEqual(stats, f"checked {6 - reused} reused {reused}")
                self.assertEqual(readback, f"{stats}\n{len(state)}\n" + state.decode())
                if i:
                    self.assertEqual(flow["exchange"]["replies"][i], f"ok {i} 6\n")
        self.assertEqual(
            traces["cold"]["exchange"]["replies"], traces["warm"]["exchange"]["replies"]
        )
        self.assertEqual(
            traces["cold"]["exchange"]["requests"][1:],
            traces["warm"]["exchange"]["requests"][1:],
        )

    def test_rename(self):
        names = self.data["rename"]
        raw, plan, checked, error = names["semaprax"]
        self.assertIn("get", raw)
        self.assertTrue(error)
        self.assertEqual(c.digest(raw.encode()), plan["source_sha256"])
        candidate = raw.replace("fn get", "fn fetch", 1).replace("a.get()", "a.fetch()")
        self.assertEqual(c.digest(candidate.encode()), checked["source_sha256"])
        self.assertEqual(
            plan["projection"]["candidate_sha256"], checked["source_sha256"]
        )
        self.assertEqual(checked["projection"]["status"], "valid")
        self.assertEqual(names["thera"]["fetch"][1], 0)
        self.assertIn("a.fetch() + b.get()", names["thera"]["fetch"][0])
        if names["thera"]["other"] is not None:
            self.assertEqual(names["thera"]["other"][1], 1)
            self.assertIn("a.other() + b.get()", names["thera"]["other"][0])
