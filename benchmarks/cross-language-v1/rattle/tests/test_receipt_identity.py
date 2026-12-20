import hashlib
import json
from copy import deepcopy
from pathlib import Path
import unittest

from . import _support  # noqa: F401
from rattle.common import EvidenceError, canonical
from rattle.receipt_identity import digest, verify_receipt


class ReceiptIdentity(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        archive = Path(__file__).resolve().parents[1] / "local-edit-tokens.json"
        doc = json.loads(archive.read_bytes())
        cls.cases = [
            (
                json.loads(row["response"]["frame"])["result"],
                json.loads(row["full_request"]["frame"])["params"]["expected_workspace_revision"],
            )
            for case in doc["cases"]
            for row in case["events"]
            if row["event"] in ("valid", "recovery")
        ]

    def test_real_archived_refreshes(self):
        self.assertEqual(len(self.cases), 4)
        for receipt, base in self.cases:
            self.assertTrue(verify_receipt(receipt, base=base))

    def test_digest_domain_and_little_endian_length(self):
        receipt, base = self.cases[0]
        value = receipt["payload"]["value"]
        data = canonical(value)
        domain = b"semaprax.semantic-workspace-service.refresh.digest.v1\0"
        exact = "sha256:" + hashlib.sha256(domain + len(data).to_bytes(8, "little") + data).hexdigest()
        self.assertEqual(digest(value, "refresh"), exact)
        for hashed in (
            hashlib.sha256(domain + len(data).to_bytes(8, "big") + data),
            hashlib.sha256(domain[:-1] + len(data).to_bytes(8, "little") + data),
            hashlib.sha256(domain + len(data[:-1]).to_bytes(8, "little") + data[:-1]),
        ):
            changed = deepcopy(receipt)
            changed["payload"]["receipt_digest"] = "sha256:" + hashed.hexdigest()
            with self.assertRaises(EvidenceError):
                verify_receipt(changed, base=base)

    def test_tampering_and_base(self):
        receipt, base = self.cases[0]
        mutations = []
        for target, key, value in [
            ("envelope", "authority", True),
            ("value", "authority", True),
            ("envelope", "workspace_revision", "sha256:" + "0" * 64),
            ("payload", "generation_reused", True),
            ("value", "old_workspace_revision", "sha256:" + "0" * 64),
            ("value", "schema", "wrong"),
        ]:
            changed = deepcopy(receipt)
            obj = (
                changed
                if target == "envelope"
                else changed["payload"]
                if target == "payload"
                else changed["payload"]["value"]
            )
            obj[key] = value
            mutations.append(changed)
        for changed in mutations:
            with self.assertRaises(EvidenceError):
                verify_receipt(changed, base=base)
        with self.assertRaises(EvidenceError):
            verify_receipt(receipt, base="sha256:" + "0" * 64)

    def test_consistent_digest_cannot_mask_contradictory_reuse(self):
        item, base = self.cases[0]
        changed = deepcopy(item)
        payload = changed["payload"]
        payload["generation_reused"] = payload["value"]["generation_arc_reused"] = True
        payload["receipt_digest"] = digest(payload["value"], "refresh")
        with self.assertRaisesRegex(EvidenceError, "receipt_transition"):
            verify_receipt(changed, base=base)

    def test_open_digest_domain(self):
        identity = "sha256:" + "a" * 64
        value = {
            "schema": "semaprax.semantic-workspace-service-work.v1",
            "authority": False,
            "workspace_revision": identity,
            "project_revision": identity,
            "image_digest": identity,
        }
        result = {
            "schema": "semaprax.semantic-workspace-service-transport-result.v1",
            "protocol": "semaprax.semantic-workspace-service-transport.v1",
            "authority": False,
            "workspace_revision": identity,
            "project_revision": identity,
            "image_digest": identity,
            "payload": {"receipt_digest": digest(value, "work"), "value": value},
        }
        self.assertTrue(verify_receipt(result))
        result["payload"]["receipt_digest"] = digest(value, "refresh")
        with self.assertRaises(EvidenceError):
            verify_receipt(result)


if __name__ == "__main__":
    unittest.main()
