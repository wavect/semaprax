#!/usr/bin/env python3
"""Input validation for explicitly selected package extensions."""

import copy
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent / "package_proposals"))
from extensions import parse_selection, resolve_hooks


SCHEMA = "semaprax.extensions.v1"
HOOK = {
    "slot": 1,
    "package": "vendor.left",
    "version": "1.0.0",
    "id": "vendor.left.apply",
    "config": 2,
}
DIGEST = "sha256:" + "a" * 64


def encoded(hooks, **extra):
    return json.dumps({"schema": SCHEMA, "hooks": hooks, **extra}).encode()


def provider():
    # Matches src/project/package_inspect.rs and its declarations renderer.
    return {
        "schema": "semaprax.package-inspect.v1",
        "project": "app",
        "lock_digest": DIGEST,
        "provider": "vendor.left",
        "private": [],
        "packages": [
            {
                "name": "vendor.left",
                "version": "1.0.0",
                "subject_digest": DIGEST,
                "direct": True,
                "range": "^1.0.0",
                "requires": [],
                "ranges": {},
                "targets": [],
                "availability": [],
                "interface": {},
                "capabilities": [],
                "aliases": [],
            }
        ],
        "exports": [
            {
                "id": "vendor.left.apply",
                "kind": "function",
                "name": "apply",
                "signature": '@id("vendor.left.apply")\nfn apply(value: i64, config: i64) -> i64\n',
                "effects": [],
                "requires": [],
                "ensures": [],
            }
        ],
    }


class SelectionTests(unittest.TestCase):
    def test_valid_boundaries(self):
        self.assertEqual(parse_selection(encoded([])), [])
        hooks = [
            {
                **HOOK,
                "slot": i + 1,
                "id": f"vendor.left.hook_{i}",
                "config": -(2**63) if i == 0 else 2**63 - 1,
            }
            for i in range(16)
        ]
        self.assertEqual(parse_selection(encoded(hooks)), hooks)

    def test_bad_schema_and_types(self):
        for raw in (
            b"{",
            b"\xff",
            b"[]",
            b"{}",
            b'{"schema":"semaprax.extensions.v1","hooks":[],"hooks":[]}',
            encoded([], extra=True),
            json.dumps({"schema": "other", "hooks": []}).encode(),
            encoded({}),
            encoded([None]),
            encoded([{**HOOK, "extra": 1}]),
            encoded([{k: v for k, v in HOOK.items() if k != "config"}]),
        ):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                parse_selection(raw)

    def test_bad_names_versions_and_integers(self):
        cases = [
            ("package", "Vendor.left"),
            ("package", "vendor..left"),
            ("package", "vendor/left"),
            ("id", "vendor.left.Bad"),
            ("id", "vendor.left;evil"),
            ("id", ""),
            ("version", "^1.0.0"),
            ("version", "4294967296.0.0"),
            ("version", None),
            ("slot", 0),
            ("slot", -1),
            ("slot", True),
            ("slot", 2**63),
            ("config", True),
            ("config", "2"),
            ("config", 2**63),
            ("config", -(2**63) - 1),
        ]
        for field, value in cases:
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                parse_selection(encoded([{**HOOK, field: value}]))

    def test_count_order_and_collisions(self):
        distinct = [
            {**HOOK, "slot": i + 1, "id": f"vendor.left.hook_{i}"} for i in range(17)
        ]
        for hooks in (
            distinct,
            [distinct[1], distinct[0]],
            [distinct[0], {**distinct[1], "slot": 1}],
            [HOOK, {**HOOK, "slot": 2}],
        ):
            with self.subTest(hooks=hooks), self.assertRaises(ValueError):
                parse_selection(encoded(hooks))


class ProviderTests(unittest.TestCase):
    def resolve(self, report):
        def run(*args):
            self.assertEqual(
                args,
                (
                    "package",
                    "inspect",
                    str(Path("project")),
                    "--provider",
                    "vendor.left",
                    "--json",
                    "--max-bytes",
                    "1048576",
                ),
            )
            return json.dumps(report).encode()

        return resolve_hooks([HOOK], Path("project"), run)

    def test_pure_direct_locked_provider(self):
        result = self.resolve(provider())
        self.assertEqual(len(result), 1)
        for key, value in HOOK.items():
            self.assertEqual(result[0][key], value)
        self.assertEqual(result[0]["sha256"], DIGEST)
        self.assertEqual(result[0]["effects"], [])
        self.assertEqual(result[0]["capabilities"], [])

    def test_refuses_effects_wrong_version_and_capability(self):
        base = provider()
        for section, field, value in (
            ("exports", "effects", ["io"]),
            ("exports", "requires", ["value > 0"]),
            ("exports", "signature", "fn apply() -> i64"),
            ("packages", "version", "2.0.0"),
            ("packages", "capabilities", ["host.clock"]),
            ("packages", "direct", False),
            ("exports", "id", "vendor.left.other"),
        ):
            report = copy.deepcopy(base)
            report[section][0][field] = value
            with (
                self.subTest(section=section, field=field),
                self.assertRaises(ValueError),
            ):
                self.resolve(report)


if __name__ == "__main__":
    unittest.main()
