import copy
import unittest

import failure_evidence as evidence


class FailureEvidenceTests(unittest.TestCase):
    def setUp(self):
        self.raw = "😀\r\nx > 0\n".encode()
        self.nodes = {
            "f": dict(
                params=[dict(name="x", type_id="i64")],
                return_type_id="i64",
                calls=["g"],
                requires_graph=[dict(id="fr")],
                ensures_graph=[dict(id="fe")],
            ),
            "g": dict(
                params=[dict(name="y", type_id="i64")],
                return_type_id="i64",
                calls=[],
                requires_graph=[dict(id="gr")],
                ensures_graph=[],
            ),
        }
        self.doc = dict(
            schema="semaprax.failure-site.v1",
            authority="none",
            revision="rev",
            source=evidence.regression.framed(
                b"semaprax.interpret.source.v1", self.raw
            ),
            function="f",
            arguments=[dict(name="x", type="i64", value="1")],
            max_bytes=65536,
            max_steps=1000000,
            steps_used=10,
            outcome=dict(
                kind="failed",
                status=dict(
                    schema="semaprax.status.v1",
                    domain_id="semaprax.contract.v1",
                    code=2,
                    **{"class": "contract"},
                    retryable=False,
                ),
            ),
            site=dict(
                function="f",
                phase="ensures",
                index=0,
                clause="fe",
                arguments=[dict(name="x", type="i64", value="1")],
                start=6,
                end=11,
                text="x > 0",
                range=dict(
                    start=dict(line=1, character=0), end=dict(line=1, character=5)
                ),
            ),
        )

    def validate(self, doc, status=1):
        return evidence.validate(doc, status, self.raw, "rev", self.nodes, "f", ["1"])

    def test_contract_and_nested_requires(self):
        self.assertEqual(self.validate(self.doc), "ensures")
        doc = copy.deepcopy(self.doc)
        doc["outcome"]["status"]["code"] = 1
        doc["site"].update(
            function="g",
            phase="requires",
            clause="gr",
            arguments=[dict(name="y", type="i64", value="2")],
        )
        self.assertEqual(self.validate(doc), "runtime")
        doc["site"].update(
            function="f", clause="fr", arguments=[dict(name="x", type="i64", value="2")]
        )
        self.assertEqual(self.validate(doc), "runtime")
        doc["site"]["arguments"][0]["value"] = "1"
        self.assertEqual(self.validate(doc), "requires")

    def test_return_and_resource_failures(self):
        doc = copy.deepcopy(self.doc)
        doc["site"] = None
        doc["outcome"] = dict(kind="returned", type="i64", value="42")
        self.assertEqual(self.validate(doc, 0), "returned")
        doc["outcome"] = dict(kind="fuel_exhausted")
        doc["steps_used"] = 1000000
        self.assertEqual(self.validate(doc), "runtime")
        doc["outcome"] = dict(kind="call_depth_exceeded")
        self.assertEqual(self.validate(doc), "runtime")
        doc["outcome"] = dict(
            kind="failed",
            status=dict(
                schema="semaprax.status.v1",
                domain_id="semaprax.arithmetic.v1",
                code=4,
                **{"class": "arithmetic"},
                retryable=False,
            ),
        )
        self.assertEqual(self.validate(doc), "runtime")

    def test_malformed_fields_refuse(self):
        for mutate in (
            lambda d: d.update(source="wrong"),
            lambda d: d.update(revision="wrong"),
            lambda d: d.update(extra=1),
            lambda d: d["arguments"][0].update(value="01"),
            lambda d: d["outcome"]["status"].update(code=True),
            lambda d: d["outcome"]["status"].update(retryable=0),
            lambda d: d["site"].update(clause="wrong"),
            lambda d: d["site"].update(index=True),
            lambda d: d["site"].update(text="x > 1"),
            lambda d: d["site"].update(start=1),
            lambda d: d["site"]["range"]["start"].update(line=True),
            lambda d: d["site"]["arguments"][0].update(type="bool"),
        ):
            doc = copy.deepcopy(self.doc)
            mutate(doc)
            with (
                self.subTest(doc=doc),
                self.assertRaises((ValueError, KeyError, TypeError)),
            ):
                self.validate(doc)
        with self.assertRaises(ValueError):
            self.validate(self.doc, 0)


if __name__ == "__main__":
    unittest.main()
