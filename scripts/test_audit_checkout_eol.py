import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from audit_checkout_eol import audit, frozen


class IndexAudit(unittest.TestCase):
    def test_frozen_scope(self):
        for path in (
            b"docs/evidence/a.spx",
            b"e/one.rs",
            b"benchmarks/bend2-law-v1/evidence/law16-unified-case/x.rs",
            b"benchmarks/bend2-law-v1/evidence/law16-guest-cache-pilot/x.spx",
        ):
            self.assertTrue(frozen(path))
        for path in (
            b"docs/evidence-backup/a.rs",
            b"src/e/a.rs",
            b"benchmarks/bend2-law-v1/evidence/law16-other/x.rs",
        ):
            self.assertFalse(frozen(path))

    def test_index_attributes_and_content(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
            env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_ATTR_NOSYSTEM="1")

            def git(*args):
                subprocess.run(
                    ["git", "-C", str(root), *args],
                    env=env,
                    check=True,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                )

            with patch.dict(os.environ, env, clear=True):
                git("init", "-q")
                with self.assertRaisesRegex(ValueError, "no exact-source"):
                    audit(root)
                (root / ".gitattributes").write_text("*.spx text eol=lf\n*.rs text eol=lf\n")
                (root / "empty.spx").write_bytes(b"")
                (root / "no-newline.spx").write_bytes(b"module a;")
                (root / "binary.rs").write_bytes(b"abc\0x")
                (root / "override").mkdir()
                (root / "override" / ".gitattributes").write_text("*.spx -text\n")
                (root / "override" / "source.spx").write_bytes(b"one\r\ntwo\n")
                evidence = root / "docs" / "evidence"
                evidence.mkdir(parents=True)
                (evidence / ".gitattributes").write_text("*.rs -text\n")
                (evidence / "pinned.rs").write_bytes(b"frozen\r\n")
                (evidence / "unprotected.spx").write_bytes(b"module e;")
                git("add", "--all")
                # Modify the working copy after staging to show the audit reads the index.
                (root / "no-newline.spx").write_bytes(b"changed\r\n")
                result = audit(root)
                self.assertEqual(result["files"], 6)
                self.assertEqual(result["lf_inputs"], 4)
                self.assertEqual(result["frozen"]["files"], 2)
                self.assertEqual(result["frozen"]["carriage_return"], 1)
                failures = {x["path"]: x["reasons"] for x in result["failures"]}
                self.assertEqual(failures["binary.rs"], ["binary_content"])
                self.assertEqual(
                    failures["override/source.spx"],
                    ["missing_lf_text_attributes", "carriage_return"],
                )
                self.assertNotIn("no-newline.spx", failures)
                self.assertNotIn("docs/evidence/pinned.rs", failures)
                self.assertEqual(
                    failures["docs/evidence/unprotected.spx"], ["missing_byte_preservation"]
                )


if __name__ == "__main__":
    unittest.main()
