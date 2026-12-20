import copy
import json
import os
from pathlib import Path
import unittest

import audit


def fake_catalog():
    declarations = [
        {
            "id": identity,
            "name": identity.rsplit(".", 1)[-1],
            "kind": "function",
            "head": [f"fn f{i}(x: i64) -> i64", "    ensures result == x"],
            "effects": [],
            "requires": 0,
            "ensures": 1,
            "description": ["test"],
        }
        for i, identity in enumerate(audit.IDS)
    ]
    return {
        "modules": [
            {
                "module": "std.int.decimal",
                "dependency": "std.int.decimal = x",
                "required_profile": "owned-data-api.v1",
                "declarations": declarations,
            }
        ]
    }


def fake_doc(entries):
    rows = []
    for identity, (_, item) in entries.items():
        rows.append(
            {
                "id": identity,
                "name": item["name"],
                "kind": item["kind"],
                "persistent": True,
                "signature": '@id("'
                + identity
                + '")\n'
                + "\n".join(item["head"])
                + "\n",
                "description": item["description"],
                "facts": [{"label": "Ensures", "values": ["result == x"]}],
            }
        )
    return {
        "schema": "semaprax.doc.v1",
        "module": "std.int.decimal",
        "declarations": rows,
    }


class SurfaceAuditTests(unittest.TestCase):
    def test_selected_registry_doc_help_and_metadata_mutations(self):
        catalog = fake_catalog()
        entries = audit.catalog_rows(catalog)
        doc = fake_doc(entries)
        audit.validate_doc(doc, entries)
        item = entries[audit.IDS[0]]
        help_text = audit.expected_help(*item)
        self.assertIn(b"dependency std.int.decimal = x\n", help_text)
        self.assertIn(b"    ensures result == x\n", help_text)
        for field in ("signature", "description", "persistent", "id"):
            bad = copy.deepcopy(doc)
            if field == "description":
                bad["declarations"][0][field] = ["comment only"]
            elif field == "persistent":
                bad["declarations"][0][field] = False
            else:
                bad["declarations"][0][field] = "altered"
            with self.subTest(field=field), self.assertRaises(ValueError):
                audit.validate_doc(bad, entries)
        duplicate = copy.deepcopy(catalog)
        duplicate["modules"][0]["declarations"].append(
            copy.deepcopy(duplicate["modules"][0]["declarations"][0])
        )
        with self.assertRaises(ValueError):
            audit.catalog_rows(duplicate)
        missing = copy.deepcopy(catalog)
        missing["modules"][0]["declarations"].pop()
        with self.assertRaises(ValueError):
            audit.catalog_rows(missing)

    def test_check_result_rejects_bad_footer_and_diagnostics(self):
        row = {"code": "SPX-E102", "severity": "error"}
        failure = json.dumps(row).encode() + b"\n"
        self.assertEqual(audit.check_result(1, failure, b""), ["SPX-E102"])
        footer = b'{"status":"verified"}\n'
        self.assertEqual(audit.check_result(0, footer, b""), [])
        for status, output, error in (
            (0, failure, b""),
            (1, footer, b""),
            (0, footer + footer, b""),
            (0, footer, b"error"),
        ):
            with self.assertRaises(ValueError):
                audit.check_result(status, output, error)

    def test_manifest_digest_source_and_claim_controls(self):
        source = b"module sample;\n"
        body = {
            "source": {
                "sha256": audit.framed(
                    b"semaprax.capability-manifest.source.v1\0", source
                )
            },
            "module_permits": ["filesystem.read"],
            "ambient_authority": {"filesystem": "declared"},
        }
        payload = json.dumps(body, separators=(",", ":")).encode()
        envelope = (
            b'{"schema":"semaprax.capability-manifest.v1","digest":"'
            + audit.framed(
                b"semaprax.capability-manifest.payload.v1\0", payload
            ).encode()
            + b'","bytes":'
            + str(len(payload)).encode()
            + b',"payload":'
            + payload
            + b"}\n"
        )
        audit.validate_manifest(envelope, source, "filesystem.read")
        for bad, contents, capability in (
            (envelope.replace(b'"declared"', b'"none"'), source, "filesystem.read"),
            (envelope, b"changed", "filesystem.read"),
            (envelope, source, "fs.read"),
        ):
            with self.assertRaises(ValueError):
                audit.validate_manifest(bad, contents, capability)

    @unittest.skipUnless(
        os.environ.get("SPX") and os.environ.get("SEMAPRAX_AUDIT_SCRATCH"),
        "set SPX and SEMAPRAX_AUDIT_SCRATCH",
    )
    def test_live_surface_report(self):
        compiler = Path(os.environ["SPX"])
        scratch = Path(os.environ["SEMAPRAX_AUDIT_SCRATCH"])
        first = audit.audit(compiler, scratch)
        self.assertEqual(len(first["selected_library_lookups"]), len(audit.IDS))
        self.assertEqual(len(first["capability_matrix"]), 8)
        self.assertEqual(first["manifest_vocabulary"][0]["manifest_exit"], 1)
        self.assertEqual(first["manifest_vocabulary"][1]["manifest_exit"], 0)


if __name__ == "__main__":
    unittest.main()
