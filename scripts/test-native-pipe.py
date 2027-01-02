"""Exercise the native boolean stream adapter with a live writer (#4008)."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest


MANIFEST = """schema = "semaprax.project.v23"
name = "stream-check"
version = "0.1.0"
profile = "language-command-io.stream.v1"
entry = "stream.app"
sources = ["a/app.spx", "b/tests.spx"]
web_exports = ["stream.command"]
command = "stream.command"
input = "argv-utf8+stdin-stream.v1"
capabilities = ["process.args.read", "process.stderr.write", "process.stdin.read", "process.stdout.write"]
tests = ["stream.tests"]
"""

APP = """module stream.app;

permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }

@id("stream.command")
fn command() -> bool
    uses { process.stdin.read }
{
    let reader = stdin_stream_open();
    let chunk = stdin_stream_chunk(reader);
    byte_len(chunk) == 1usize
}

@id("stream.app.main")
fn main() -> i64
{
    0
}
"""

TESTS = """module stream.tests;

@id("stream.tests.main")
fn main() -> i64
{
    0
}
"""


class NativePipe(unittest.TestCase):
    def test_prefill_before_writer_close(self):
        compiler = Path(os.environ["SPX"]).resolve(strict=True)
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
            root = Path(tmp).resolve()
            for name, text in [
                ("semaprax.toml", MANIFEST),
                ("a/app.spx", APP),
                ("b/tests.spx", TESTS),
            ]:
                path = root / name
                path.parent.mkdir(exist_ok=True)
                path.write_bytes(text.encode())
            binary = root / ("first.exe" if os.name == "nt" else "first")
            subprocess.run(
                [compiler, "build", ".", "--target", "native", "-o", binary],
                cwd=root, check=True, timeout=180,
            )
            # The same command sees an empty chunk at EOF.
            empty = subprocess.run([binary], input=b"", capture_output=True, timeout=15)
            self.assertEqual((empty.returncode, empty.stdout, empty.stderr), (1, b"", b""))
            with subprocess.Popen(
                [binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE
            ) as child:
                try:
                    child.stdin.write(b"x")
                    child.stdin.flush()
                    self.assertEqual(child.wait(timeout=15), 0)
                    self.assertFalse(child.stdin.closed)
                    self.assertEqual((child.stdout.read(), child.stderr.read()), (b"", b""))
                finally:
                    if child.poll() is None:
                        child.kill()
                        child.wait()


if __name__ == "__main__":
    unittest.main()
