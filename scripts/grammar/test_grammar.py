"""The grammar admits every committed source the parser admits (#3009)."""

import pathlib
import subprocess
import unittest

import check

ROOT = pathlib.Path(__file__).resolve().parents[2]
# Committed sources that the parser refuses.
INVALID = {
    "benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-overflow-v1.spx",
    "benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-success-v1.spx",
    "benchmarks/hot-reload-v1/fixtures/invalid/src/app.spx",
    "examples/native-law-project/src/LAWS.spx",
    "tests/project_owned_failure_fsm_v1/source.spx",
}


class Grammar(unittest.TestCase):
    def test_gbnf_is_current(self):
        written = (check.HERE / "semaprax.gbnf").read_text()
        self.assertEqual(written, check.gbnf(check.rules()))

    def test_every_committed_source_is_admitted(self):
        listed = subprocess.check_output(["git", "ls-files", "*.spx"], cwd=ROOT, text=True)
        paths = [str(ROOT / name) for name in listed.splitlines() if name not in INVALID]
        self.assertEqual(check.main(paths), 0)


if __name__ == "__main__":
    unittest.main()
