"""Opt-in: run one order intake on the interpreter, native C11 and Node Wasm."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import audit

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
PROJECT = Path(__file__).with_name("reference_workflow")
ORDERS = b"""{"id":1,"qty":12,"at":1709164800}
{"id":2,"qty":5,"at":1709251200}
{"id":2,"qty":5,"at":1709251200}
{"id":3,"qty":0,"at":1709251200}
{"id":4,"qty":
{"id":5,"id":6,"qty":1,"at":1709251200}
{"at":1709164800,"qty":7,"id":7}
{"id":8,"qty":20,"at":1709251200}
{"id":9,"qty":1,"at":1709251200}
"""
REPORT = (
    "accepted=4 malformed=2 invalid=1 repeated=1 over=1\n"
    "units=44 bulk=32 cartons=4 freight=28 audit=3\n"
    "days=2 first=20240229 due=1\n"
)
NOTHING = (
    "accepted=0 malformed=1 invalid=0 repeated=0 over=0\n"
    "units=0 bulk=0 cartons=0 freight=0 audit=0\n"
    "days=0 first=0 due=1\n"
)
# name, settings, standard input, exit status, output
CASES = (
    ("mixed", "BATCH_LIMIT=4\n", ORDERS, 0, REPORT),
    ("empty", "BATCH_LIMIT=4\n", b"", 0, NOTHING),
    ("lines", "BATCH_LIMIT=4\n", b"x\n" * 256 + b"x", 0, "refused: more than 256 lines\n"),
    ("settings", "BATCH_LIMIT=0\n", ORDERS, 2, "invalid settings\n"),
)
NOT_UTF8 = b'{"id":\xff}\n'
PROBE = """import {readFileSync} from 'node:fs';
import {instantiateBytes, semanticStatus} from './web/semaprax.js';
const {instance, output} = await instantiateBytes(readFileSync('web/app.wasm'), {
  stdin: new Uint8Array(readFileSync(0)),
  files: {'intake.env': readFileSync('intake.env', 'utf8')},
  clockMs: 1800000000000,
});
let status, failure = null;
try {
  status = Number(instance.exports.semaprax_main());
} catch (error) {
  const found = semanticStatus(error);
  if (!found) throw error;
  status = 1;
  failure = [found.domain_id, Number(found.code)];
}
const text = new TextDecoder('utf-8', {fatal: true}).decode(output().stdout);
console.log(JSON.stringify([status, text, failure]));
"""


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class ReferenceWorkflow(unittest.TestCase):
    def call(self, command, stdin=b"", ok=True):
        done = subprocess.run(
            [str(part) for part in command],
            cwd=self.root,
            input=stdin,
            capture_output=True,
            timeout=300,
        )
        if ok:
            self.assertEqual(done.returncode, 0, (command, done.stdout, done.stderr))
        return done

    def test_targets_agree(self):
        with tempfile.TemporaryDirectory(prefix="reference-workflow-", dir=TMPDIR) as work:
            self.root = Path(work).resolve()
            shutil.copytree(PROJECT / "src", self.root / "src")
            shutil.copy(PROJECT / "semaprax.toml", self.root)
            (self.root / "probe.mjs").write_text(PROBE)
            compiler = audit.file_digest(Path(SPX))
            self.call([SPX, "check", "."])
            self.call([SPX, "test", "."])
            native = self.root / "intake-native"
            self.call([SPX, "build", ".", "--target", "native", "-o", native])
            self.call([SPX, "build", ".", "--target", "web", "-o", self.root / "web"])
            settings = self.root / "intake.env"
            engines = {"interpreter": [SPX, "run", "."], "native": [native]}
            for name, text, stdin, status, expected in CASES:
                settings.write_text(text)
                for engine, command in engines.items():
                    with self.subTest(case=name, engine=engine):
                        done = self.call(command, stdin, ok=False)
                        self.assertEqual(
                            (done.returncode, done.stdout.decode()),
                            (status, expected),
                            done.stderr,
                        )
                        if status == 0:
                            self.assertEqual(done.stderr, b"", (engine, name, done.stderr))
                with self.subTest(case=name, engine="wasm"):
                    seen = json.loads(self.call(["node", "probe.mjs"], stdin).stdout)
                    self.assertEqual(seen, [status, expected, None])
            # Input that is not UTF-8 is a checked failure without any output.
            settings.write_text("BATCH_LIMIT=4\n")
            for engine, command in engines.items():
                with self.subTest(case="utf8", engine=engine):
                    done = self.call(command, NOT_UTF8, ok=False)
                    self.assertEqual((done.returncode, done.stdout), (1, b""), done.stderr)
            with self.subTest(case="utf8", engine="wasm"):
                seen = json.loads(self.call(["node", "probe.mjs"], NOT_UTF8).stdout)
                self.assertEqual(seen, [1, "", ["semaprax.convert.v1", 1]])
            self.assertEqual(audit.file_digest(Path(SPX)), compiler)
            clang = self.call([os.environ.get("CLANG", "clang"), "--version"])
            print(json.dumps({
                "compiler": compiler,
                "project": {
                    path.name: audit.file_digest(path)
                    for path in sorted([*PROJECT.glob("src/*.spx"), PROJECT / "semaprax.toml"])
                },
                "clang": clang.stdout.decode().splitlines()[0],
                "node": self.call(["node", "--version"]).stdout.decode().strip(),
            }, sort_keys=True))


if __name__ == "__main__":
    unittest.main()
