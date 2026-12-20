import copy
import json
import unittest

import measure


def encode(operation, source, projection):
    return (
        json.dumps(
            {
                "schema": "semaprax.editor-buffer.v1",
                "operation": operation,
                "source_sha256": measure.sha(source),
                "projection": projection,
            },
            ensure_ascii=False,
            separators=(",", ":"),
        ).encode()
        + b"\n"
    )


class DiagnosticCostTests(unittest.TestCase):
    def test_utf16_and_excerpt_byte_boundaries(self):
        source = "x😀y\nz".encode()
        self.assertEqual(measure.utf16_position(source, 5), [0, 3])
        self.assertEqual(measure.utf16_position(source, 7), [1, 0])
        self.assertEqual(
            measure.excerpt(source, 5),
            {"start": 0, "end": len(source), "text": source.decode()},
        )
        with self.assertRaises(UnicodeDecodeError):
            measure.utf16_position(source, 2)

    def test_page_checks_status_spans_and_cursor(self):
        source = "x😀y\n".encode()
        rows = [
            {
                "code": "SPX-T001",
                "severity": "error",
                "message": "bad",
                "start": 1,
                "end": 5,
            },
            {
                "code": "SPX-T002",
                "severity": "warning",
                "message": "warn",
                "start": 5,
                "end": 6,
            },
        ]
        check = encode("check", source, {"status": "rejected", "diagnostics": rows})
        self.assertEqual(measure.validate_check(check, source, "rejected", 1), rows)
        enriched = dict(
            rows[0],
            **{
                "from": [0, 1],
                "to": [0, 3],
                "excerpt": measure.excerpt(source, 1),
                "help": None,
            },
        )
        page = {
            "status": "rejected",
            "errors": 1,
            "warnings": 1,
            "total": 2,
            "offset": 0,
            "next": 1,
            "diagnostics": [enriched],
        }
        self.assertEqual(
            measure.validate_page(
                encode("explain", source, page), source, "rejected", rows, 0
            )[1],
            1,
        )
        for field in ("from", "excerpt", "next", "errors", "code"):
            bad = copy.deepcopy(page)
            if field == "from":
                bad["diagnostics"][0]["from"] = [0, 2]
            if field == "excerpt":
                bad["diagnostics"][0]["excerpt"]["text"] = "bad"
            if field == "next":
                bad["next"] = None
            if field == "errors":
                bad["errors"] = True
            if field == "code":
                bad["diagnostics"][0]["code"] = "SPX-T999"
            with self.subTest(field=field), self.assertRaises(ValueError):
                measure.validate_page(
                    encode("explain", source, bad), source, "rejected", rows, 0
                )

    def test_ailang_exact_type_error_and_status(self):
        data = measure.validate_ailang(1, measure.BASELINE, b"", False)
        self.assertEqual(data["check"]["error_count"], 1)
        for status, err in ((0, b""), (1, b"warning")):
            with self.assertRaises(ValueError):
                measure.validate_ailang(status, measure.BASELINE, err, False)
        self.assertEqual(
            measure.AILANG_BAD,
            b"module bad\nexport pure func answer() -> int { false }\n",
        )


if __name__ == "__main__":
    unittest.main()
