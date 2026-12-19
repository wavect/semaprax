import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from audit_checkout_eol import audit


class IndexAudit(unittest.TestCase):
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
                git("add", "--all")
                # Modify the working copy after staging to show the audit reads the index.
                (root / "no-newline.spx").write_bytes(b"changed\r\n")
                result = audit(root)
                self.assertEqual(result["files"], 4)
                failures = {x["path"]: x["reasons"] for x in result["failures"]}
                self.assertEqual(failures["binary.rs"], ["binary_content"])
                self.assertEqual(
                    failures["override/source.spx"],
                    ["missing_lf_text_attributes", "carriage_return"],
                )
                self.assertNotIn("no-newline.spx", failures)


if __name__ == "__main__":
    unittest.main()
