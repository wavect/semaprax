import json
from copy import deepcopy
import unittest
import xml.etree.ElementTree as ET

from junit import expected_status, inspect_xml


def report(observation):
    return {
        "schema": "semaprax.property-witness.v1",
        "authority": "none",
        "source_sha256": "sha256:" + "a" * 64,
        "revision": "sha256:" + "b" * 64,
        "stable_id": "demo<&",
        "seed": "42",
        "max_cases": 16,
        "max_probes": 256,
        "steps": 3,
        "observation": observation,
    }


def xml(doc):
    status, label, tag = expected_status(doc["observation"])
    root = ET.Element("testsuites")
    suite = ET.SubElement(
        root,
        "testsuite",
        {
            "name": "SEMAPRAX sampled property",
            "tests": "1",
            "failures": str(int(status == 3)),
            "errors": str(int(status == 4)),
            "skipped": "0",
        },
    )
    props = ET.SubElement(suite, "properties")
    for key in (
        "schema",
        "authority",
        "source_sha256",
        "revision",
        "stable_id",
        "seed",
        "max_cases",
        "max_probes",
        "steps",
    ):
        ET.SubElement(props, "property", {"name": key, "value": str(doc[key])})
    ET.SubElement(props, "property", {"name": "outcome", "value": label})
    case = ET.SubElement(
        suite,
        "testcase",
        {"classname": "semaprax.property.sampled", "name": doc["stable_id"]},
    )
    ET.SubElement(
        case, tag, {} if status == 0 else {"message": label}
    ).text = json.dumps(doc["observation"], separators=(",", ":"))
    return (
        b'<?xml version="1.0" encoding="UTF-8"?>\n'
        + ET.tostring(root, encoding="utf-8")
        + b"\n"
    )


class JUnit(unittest.TestCase):
    def test_outcome_mapping_and_escaping(self):
        for observation, status in [
            (
                {
                    "outcome": "counterexample",
                    "ensures_index": 0,
                    "original": {"arguments": [], "result": "bad<&"},
                    "reduced": {"arguments": [], "result": "bad<&"},
                },
                3,
            ),
            (
                {
                    "outcome": "no_counterexample_observed",
                    "passed": 1,
                    "runtime": 0,
                    "ensures": 1,
                },
                0,
            ),
            (
                {
                    "outcome": "no_counterexample_observed",
                    "passed": 0,
                    "runtime": 0,
                    "ensures": 1,
                },
                4,
            ),
            (
                {
                    "outcome": "no_counterexample_observed",
                    "passed": 1,
                    "runtime": 1,
                    "ensures": 1,
                },
                4,
            ),
            ({"outcome": "deferred", "reason": "unsupported"}, 4),
        ]:
            doc = report(observation)
            self.assertEqual(inspect_xml(xml(doc), doc), status)

    def test_wrong_identity_status_and_malformed_xml(self):
        doc = report(
            {
                "outcome": "counterexample",
                "ensures_index": 0,
                "original": {"arguments": [], "result": "100"},
                "reduced": {"arguments": [], "result": "100"},
            }
        )
        wire = xml(doc)
        altered = deepcopy(doc)
        altered["revision"] = "sha256:" + "c" * 64
        with self.assertRaises(ValueError):
            inspect_xml(wire, altered)
        start = wire.index(b"<testcase ")
        end = wire.index(b"</testcase>") + len(b"</testcase>")
        for bad in (
            wire[:start] + wire[end:],
            wire[:start] + wire[start:end] + wire[start:],
            wire.replace(b'"ensures_index":0', b'"ensures_index":false'),
            wire.replace(b"</testsuite>", b"wrong</testsuite>"),
            wire + b"x" * 65536,
            wire[:-3],
            wire.replace(b"<failure ", b"<skipped "),
            wire.replace(b'failures="1"', b'failures="0"'),
            wire.replace(b"<testsuites>", b"<!DOCTYPE x><testsuites>"),
            wire + b" ",
        ):
            with self.subTest(bad=bad[:100]), self.assertRaises(ValueError):
                inspect_xml(bad, doc)
        with self.assertRaises(ValueError):
            inspect_xml(wire, dict(doc, authority="write"))


if __name__ == "__main__":
    unittest.main()
