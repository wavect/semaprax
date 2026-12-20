"""Drift controls for the disconnected mutual recursion experiment."""

from copy import deepcopy
import json
import unittest

import module


class AuditComparison(unittest.TestCase):
    def test_disconnect_and_scope_are_observed(self):
        disconnected = dict(
            path=None, reachable=False, cyclic=True, component="coverage.ping"
        )
        current = dict(
            reachable=2,
            total=4,
            covered=3,
            complete=True,
            violations=["coverage.ping"],
            functions={
                "app.main": {},
                "coverage.identity": {},
                "coverage.ping": disconnected,
                "coverage.pong": disconnected.copy(),
            },
        )
        doc = dict(
            schema="semaprax.module-contract-coverage.v1",
            authority="none",
            root="app.main",
            policy="any",
            current=current,
        )

        def validate(data):
            return module.validate("cycle", "module", 3, json.dumps(data))

        self.assertEqual(validate(doc), ["coverage.ping"])
        for field, value in (
            ("path", ["app.main"]),
            ("reachable", True),
            ("cyclic", False),
            ("component", "coverage.pong"),
        ):
            changed = deepcopy(doc)
            changed["current"]["functions"]["coverage.pong"][field] = value
            with self.assertRaises(ValueError):
                validate(changed)
        for data in (
            dict(doc, schema="semaprax.contract-coverage.v1"),
            dict(doc, current=dict(current, complete=False)),
            dict(doc, current=dict(current, violations=[])),
        ):
            with self.assertRaises(ValueError):
                validate(data)
