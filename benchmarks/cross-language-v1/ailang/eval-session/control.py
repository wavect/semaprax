"""Focused process tests for the terminal and controlled entry points."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

MODULE = """module scratch;

@id("slow")
fn slow() -> i64
{
    let mut i = 0;
    while i < 1000000 { i = i + 1; i < 1000000 }
    i
}

@id("main")
fn main() -> i64
{
    0
}
"""


def frame(**fields):
    return json.dumps(fields, separators=(",", ":")).encode() + b"\n"


def require(condition, detail):
    if not condition:
        raise RuntimeError(detail)


def check(compiler, scratch):
    args = [compiler, "interpret", "--session-controlled"]
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        with subprocess.Popen(args, cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
            def exchange(data):
                child.stdin.write(data)
                child.stdin.flush()
                return json.loads(child.stdout.readline())

            try:
                first = exchange(frame(op="reset", at=0, source=MODULE))
                require(first["version"] == 1, first)
                slow = dict(op="let", at=1, name="n", expr="slow()")
                for limit in [0, 1]:
                    result = exchange(frame(**slow, timeout_ms=limit))
                    require(result.get("code") == "timed_out" and result["version"] == 1, result)
                request = frame(**slow)
                key = "sha256:" + hashlib.sha256(request[:-1]).hexdigest()
                cancel = frame(op="cancel", request=key)
                result = exchange(request + cancel)
                require(result.get("code") == "cancelled" and result["version"] == 1, result)
                receipt = json.loads(child.stdout.readline())
                require(receipt.get("cancelled") == key and receipt["version"] == 1, receipt)
                late = exchange(cancel)
                require(late.get("code") == "not_running", late)
                keep = exchange(frame(op="let", at=1, name="n", expr="42"))
                require(keep.get("value") == "42" and keep["version"] == 2, keep)
                exported = exchange(frame(op="export", at=2, expr="n"))
                require(exported.get("value") == "42" and exported["version"] == 2, exported)
                child.stdin.close()
                require(child.wait(timeout=10) == 0, "controlled session failed")
            finally:
                if child.poll() is None:
                    child.kill()
        duplicate = subprocess.run(args, cwd=root, input=b'{"op":"reset","at":0,"at":1}\n',
                                   capture_output=True, timeout=30)
        require(duplicate.returncode == 2 and not duplicate.stdout, duplicate)
        terminal = subprocess.run(
            [compiler, "interpret", "--session"], cwd=root,
            input=b"let x = 7\n:type x\nx * 6\n:undo\n:export 2\n:quit\n",
            capture_output=True, timeout=30,
        )
        require(terminal.returncode == 0, terminal)
        for marker in (b"version 1", b"i64 at ", b"i64 = 42", b"version 3", b"session_eval"):
            require(marker in terminal.stdout, terminal)
        require(not list(Path(root).iterdir()), "unexpected files")
    print("deadline, cancellation, rollback, late refusal and terminal replay passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    options = parser.parse_args()
    check(options.compiler.resolve(strict=True), options.scratch)
