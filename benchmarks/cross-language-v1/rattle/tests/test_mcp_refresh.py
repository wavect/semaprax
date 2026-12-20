"""Check the cost of discovery, edit and retrieval as separate exchanges."""

from copy import deepcopy
import json
from pathlib import Path
import unittest

from . import _support  # noqa: F401
from rattle.brief_refresh import CONTROL, costs
from rattle.common import EvidenceError, parse, sha256
from rattle.mcp_refresh import check, totals, REFERENCE


class ByteCounter:
    def count(self, data, name):
        return len(data)


class McpRefreshTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.record = parse((Path(__file__).resolve().parents[1] / "local-mcp-refresh.json").read_bytes())
        cls.reference = parse(REFERENCE.read_bytes())

    def test_exact_identity_chain_and_independent_costs(self):
        record = self.record
        self.assertEqual(record["reference_sha256"], sha256(REFERENCE.read_bytes()))
        self.assertEqual(record["compiler_sha256"]["candidate"], self.reference["compiler_sha256"])
        self.assertEqual(
            record["compiler_sha256"]["previous"], parse(CONTROL.read_bytes())["compiler_sha256"]
        )
        check(record["calls"], self.reference)
        self.assertEqual(costs(record["calls"], ByteCounter())["bytes"], record["costs"]["bytes"])
        self.assertEqual(totals(record["costs"]), record["totals"])
        for unit, summary in record["totals"].items():
            with self.subTest(unit=unit):
                self.assertLess(summary["scoped"]["start"], summary["previous"]["start"])
                self.assertLess(summary["scoped"]["edit"], summary["full"]["edit"])
                self.assertEqual(summary["scoped"]["lookup"], summary["brief"]["lookup"])
                self.assertGreater(
                    summary["scoped"]["edit"] + summary["scoped"]["lookup"], summary["full"]["edit"]
                )

    def test_bad_ack_hidden_tools_and_changed_payload_fail(self):
        for step, mutate in (
            ("initialize", lambda r: r["capabilities"].pop("experimental")),
            ("list", lambda r: r["tools"].pop()),
            ("list", lambda r: r["tools"].append(r["tools"][0])),
            ("status", lambda r: r.update(isError=True)),
            ("edit", lambda r: r["content"][0].update(text='{"jsonrpc":"2.0","id":0,"result":{}}')),
            ("lookup", lambda r: r["content"].clear()),
        ):
            rows = deepcopy(self.record["calls"])
            item = rows["scoped"][step]
            envelope = json.loads(item["response"])
            mutate(envelope["result"])
            item["response"] = json.dumps(envelope) + "\n"
            with self.subTest(step=step), self.assertRaises(EvidenceError):
                check(rows, self.reference)

    def test_no_hidden_or_unpriced_turns(self):
        for field in ("initialized", "lookup", "status", "list"):
            rows = deepcopy(self.record["calls"])
            del rows["scoped"][field]
            with self.subTest(field=field), self.assertRaises(EvidenceError):
                check(rows, self.reference)
