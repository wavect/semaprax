"""Opt-in record proofs over bounded literal text prefixes."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
COMPILER = os.environ.get("SPX")


def fixture(body):
    return r"""module textproof;
@id("textproof.doc") record Doc { @id("textproof.title") title: Option<string>, }
@id("textproof.check") fn check(d: own Doc) -> bool
    ensures result == true
{
    match own d {
        Doc { title } => match own title {
            Some(text) => BODY,
            None => true,
        },
    }
}
@id("app.main") fn main() -> i64 { 0 }
""".replace("BODY", body)


@unittest.skipUnless(
    COMPILER and Path(COMPILER).is_absolute() and importlib.util.find_spec("z3"),
    "absolute SPX and Z3 required",
)
class LiveRecordText(unittest.TestCase):
    def test_prefixes_witnesses_and_replay(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            path, receipt = root / "input.spx", root / "full.json"

            def run(source, codes, *extra):
                path.write_text(source)
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        str(HERE / "verify_contracts.py"),
                        "--record-contracts",
                        "--source",
                        str(path),
                        "--compiler",
                        COMPILER,
                        "--scratch",
                        str(root),
                        *map(str, extra),
                    ],
                    capture_output=True,
                    timeout=120,
                )
                self.assertIn(proc.returncode, codes, (proc.stderr, proc.stdout[-900:]))
                if proc.returncode == 2:
                    self.assertEqual(proc.stdout, b"")
                    return proc.stdout, None
                return proc.stdout, json.loads(proc.stdout)

            good = fixture(
                'string_starts_with(text, "") && (if string_starts_with(text, "é🙂") { string_starts_with(text, "é") } else { true })'
            )
            raw, report = run(good, (0,))
            self.assertEqual(report["status"], "proved")
            receipt.write_bytes(raw)
            self.assertEqual(run(good, (0,), "--verify", receipt)[0], raw)
            run(good + "\n", (2,), "--verify", receipt)

            empty = fixture(
                'if string_starts_with(text, "") && string_len(text) == 0 { false } else { true }'
            )
            raw, report = run(empty, (3,))
            self.assertEqual(report["status"], "refuted")
            witness = report["functions"][0]["witness"]
            self.assertEqual(witness["argument"], 'Doc { title: Some("") }')
            self.assertEqual(witness["replay"]["status"]["code"], 2)
            receipt.write_bytes(raw)
            altered = json.loads(raw)
            altered["functions"][0]["witness"]["argument"] = "Doc { title: None }"
            receipt.write_text(json.dumps(altered))
            run(empty, (2,), "--verify", receipt)

            nul = fixture(
                r'if string_starts_with(text, "\u{0}") && string_len(text) == 1 { false } else { true }'
            )
            _, report = run(nul, (3,))
            witness = report["functions"][0]["witness"]
            self.assertEqual(witness["argument"], r'Doc { title: Some("\u{0}") }')
            self.assertEqual(witness["replay"]["status"]["code"], 2)
            unsupported = fixture("string_starts_with(text, text)")
            _, report = run(unsupported, (2, 4))
            if report is not None:
                self.assertEqual(report["status"], "incomplete")

            # A solver proposal is never accepted when independent execution disagrees.
            sys.path.insert(0, str(HERE))
            import verify_contracts

            verify_contracts.tool_ids()
            import record_contracts
            import record_replay

            path.write_text(empty)
            with patch.object(
                record_replay.regression,
                "evaluate",
                return_value={"outcome": {"kind": "returned"}},
            ):
                with self.assertRaisesRegex(ValueError, "witness did not reproduce"):
                    record_contracts.generate(
                        Path(COMPILER), path, verify_contracts.tool_ids
                    )


if __name__ == "__main__":
    unittest.main()
