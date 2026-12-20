"""Offline mutation controls for declaration diagnostic reconciliation."""

import copy
import json
import unittest

import measure


def wire(value):
    return (json.dumps(value, separators=(",", ":")) + "\n").encode()


def envelope(operation, source, projection):
    return wire(
        {
            "schema": "semaprax.editor-buffer.v1",
            "operation": operation,
            "source_sha256": measure.m.sha(source),
            "projection": projection,
        }
    )


class DeclarationEvidence(unittest.TestCase):
    def test_matched_controls_differ_only_in_target_expression(self):
        cases = list(measure.fixtures())
        self.assertEqual(len(cases), 6)
        self.assertEqual({row["case"] for row in cases}, {"argument", "arity", "field"})
        for row in cases:
            self.assertIn(row["target"], row["semaprax"])

    def test_spans_and_unchanged_diagnostics_reject_mutations(self):
        source = b'module x;\nadd(1, "two")\n'
        start = source.index(b'"two"')
        end = start + len(b'"two"')
        base = {
            "code": "SPX-T205",
            "severity": "error",
            "message": "type mismatch",
            "start": start,
            "end": end,
        }
        line = {
            "code": base["code"],
            "severity": "error",
            "message": base["message"],
            "path": "probe.spx",
            "location": {"line": 2, "column": 8, "start": start, "end": end},
            "help": None,
        }
        enriched = {
            **base,
            "from": measure.m.utf16_position(source, start),
            "to": measure.m.utf16_position(source, end),
            "excerpt": measure.m.excerpt(source, start),
            "help": None,
        }
        check = envelope("check", source, {"status": "rejected", "diagnostics": [base]})
        page = {
            "status": "rejected",
            "errors": 1,
            "warnings": 0,
            "total": 1,
            "offset": 0,
            "next": None,
            "diagnostics": [enriched],
        }
        explain = envelope("explain", source, page)
        measure.validate_spx(
            wire(line), 1, b"", source, check, explain, True, b'add(1, "two")'
        )
        for field in ("code", "message", "start", "end", "excerpt", "from"):
            changed = copy.deepcopy(page)
            value = changed["diagnostics"][0][field]
            changed["diagnostics"][0][field] = (
                value + 1 if type(value) is int else "forged"
            )
            with self.assertRaises((ValueError, KeyError, TypeError)):
                measure.validate_spx(
                    wire(line),
                    1,
                    b"",
                    source,
                    check,
                    envelope("explain", source, changed),
                    True,
                    b'add(1, "two")',
                )
        altered = {**line, "message": "changed"}
        with self.assertRaises(ValueError):
            measure.validate_spx(
                wire(altered), 1, b"", source, check, explain, True, b'add(1, "two")'
            )

    def test_ailang_refuses_wrong_exit_and_missing_error(self):
        good = {"file": "probe.ail", "passed": True, "error_count": 0, "errors": []}
        measure.ailang_check(0, wire(good), b"", False)
        for rc, doc in (
            (1, good),
            (0, {**good, "passed": False}),
            (1, {**good, "passed": False}),
        ):
            with self.assertRaises(ValueError):
                measure.ailang_check(rc, wire(doc), b"", True)
        parse_error = {
            "file": "probe.ail",
            "passed": False,
            "error_count": 1,
            "errors": [{"code": "PAR001", "message": "bad syntax"}],
        }
        with self.assertRaises(ValueError):
            measure.ailang_check(1, wire(parse_error), b"", True)

    def test_exact_context_and_source_spans_reject_mutations(self):
        case = next(
            row
            for row in measure.fixtures()
            if row["case"] == "argument" and row["bad"]
        )
        source = case["semaprax"]
        code, context = measure.expected_context(source, case["case"], case["target"])
        start = source.index(b'"two"')
        end = start + len(b'"two"')
        prefix = source[:start]
        base = {
            "code": code,
            "severity": "error",
            "message": "bad",
            "start": start,
            "end": end,
        }
        line = {
            "code": code,
            "severity": "error",
            "message": "bad",
            "path": "probe.spx",
            "location": {
                "line": prefix.count(b"\n") + 1,
                "column": len(prefix.rsplit(b"\n", 1)[-1]) + 1,
                "start": start,
                "end": end,
            },
            "help": None,
        }
        check = envelope("check", source, {"status": "rejected", "diagnostics": [base]})
        enriched = {
            **base,
            "from": measure.m.utf16_position(source, start),
            "to": measure.m.utf16_position(source, end),
            "excerpt": measure.m.excerpt(source, start),
            "help": None,
            "context": context,
        }
        page = {
            "status": "rejected",
            "errors": 1,
            "warnings": 0,
            "total": 1,
            "offset": 0,
            "next": None,
            "diagnostics": [enriched],
        }
        _, _, observations = measure.validate_spx(
            wire(line),
            1,
            b"",
            source,
            check,
            envelope("explain", source, page),
            True,
            case["target"],
            (code, context),
        )
        self.assertEqual(observations[0]["field_count"], len(context))
        for key in context:
            changed = copy.deepcopy(page)
            changed["diagnostics"][0]["context"][key] = "forged"
            with self.assertRaises((ValueError, KeyError, TypeError)):
                measure.validate_spx(
                    wire(line),
                    1,
                    b"",
                    source,
                    check,
                    envelope("explain", source, changed),
                    True,
                    case["target"],
                    (code, context),
                )
        del page["diagnostics"][0]["context"]
        with self.assertRaises(ValueError):
            measure.validate_spx(
                wire(line),
                1,
                b"",
                source,
                check,
                envelope("explain", source, page),
                True,
                case["target"],
                (code, context),
            )
