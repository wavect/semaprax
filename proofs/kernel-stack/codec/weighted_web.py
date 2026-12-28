"""One real scalar Web build and batch. This is a witness, not certification."""

import argparse
import json
from pathlib import Path
import shutil
import sys
import tempfile

STACK = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(STACK))
sys.path.insert(0, str(STACK.parents[1] / "benchmarks/cross-language-v1/ailangcore"))
import seeded_sum as batch  # noqa: E402
from artifacts import Reader, need  # noqa: E402

# Independent exact bytes for rows 0, 3 and 4 of weighted_depth.py.
RESET = bytes.fromhex("41 00 24 00")
ENTER = bytes.fromhex("23 00 41 02 6a 24 00 23 00 41 80 02 4b 04 40 41 12 10 06 00 0b")
LEAVE = bytes.fromhex("23 00 41 02 6b 24 00")
EXPORT = "app.large"


def fixture():
    # 16 * 96 additions. For n > 0 omitting even one term changes
    # the quotient from 1 to 0. The recursive call has a pending addition.
    sums = ("    t = t" + " + n" * 96 + ";\n") * 16
    return ("""module weighted;

@id("app.large")
fn large(n: i64) -> i64
    requires n >= 0
{
    let mut t = 0;
""" + sums + """    if n == 0 { 0 } else { t / (1536 * n) + large(n - 1) }
}

@id("app.main")
fn main() -> i64
{
    0
}
""").encode()


def inspect(raw):
    module = Reader(raw)
    need(module.take(8) == b"\0asm\1\0\0\0", "Wasm header")
    parts = {}
    for tag in (1, 2, 3, 6, 7, 10):
        need(module.byte() == tag, "unexpected scalar layout")
        parts[tag] = module.vector()
    module.done()
    need(parts[6] == bytes.fromhex("01 7f 01 41 00 0b"), "depth global")
    imports = Reader(parts[2]).integer()
    need(imports == 7, "expected seven scalar imports")
    exports = Reader(parts[7])
    symbol = "spx_scalar_" + EXPORT.encode().hex()
    need(exports.integer() == 1 and exports.vector() == symbol.encode()
         and exports.byte() == 0, "expected single scalar function export")
    index = exports.integer()
    exports.done()
    code = Reader(parts[10])
    bodies = [code.vector() for _ in range(code.integer())]
    code.done()
    need(index == imports + len(bodies) - 1, "expected last body as wrapper")
    wrapper = Reader(bodies[-1])
    need(wrapper.take(8) == b"\0" + RESET + b"\x20\0\x10", "reset and forward")
    target = wrapper.integer()
    need(imports <= target < index and wrapper.byte() == 11, "wrapper target")
    wrapper.done()
    body = Reader(bodies[target - imports])
    for _ in range(body.integer()):
        body.integer()
        body.byte()
    need(body.take(len(ENTER)) == ENTER, "two-unit prologue")
    need(body.data[body.pos:].endswith(LEAVE + b"\x20\1\x0b"), "two-unit exit")
    return dict(wrapper=index, worker=target, units=2)


def witness(args, work):
    source = fixture()
    (work / "probe.spx").write_bytes(source)
    pkg = work / "pkg"
    batch.check(batch.invoke(work, args.compiler, "build", "probe.spx", "--target",
                             "web", "--export", EXPORT, "-o", "pkg"),
                0, "built web package pkg\n")
    raw = (pkg / "app.wasm").read_bytes()
    layout = inspect(raw)
    request = [EXPORT, [["127"], ["128"], ["127"]]]
    data = batch.encode(request)
    expected = dict(schema="semaprax.scalar-batch.v1", request=batch.digest(data),
                    package=batch.pin(pkg / "semaprax.scalar-exports.json"),
                    results=["127", ["semaprax.runtime.v1", 1], "127"])
    actual = batch.invoke(work, args.node, batch.BATCH, pkg, data=data)
    batch.check(actual, 1, batch.encode(expected).decode())
    need((pkg / "app.wasm").read_bytes() == raw and
         (work / "probe.spx").read_bytes() == source, "subject drift")
    return dict(schema="semaprax.weighted-web.v1", source=batch.digest(source),
                wasm=batch.digest(raw), compiler=batch.pin(args.compiler),
                node=batch.pin(args.node), layout=layout, request=request,
                exit=actual["exit"], reply=json.loads(actual["stdout"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--node", type=Path, default=shutil.which("node"))
    args = parser.parse_args()
    need(all(p and p.is_absolute() for p in vars(args).values()), "need absolute paths")
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        sys.stdout.buffer.write(batch.encode(witness(args, Path(dest))))
