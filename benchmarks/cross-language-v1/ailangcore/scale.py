"""Replay paired bulk results, sorted ranks and relocation counts."""

import bisect
import json
from pathlib import Path
import shutil
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import map_pair as pair  # noqa: E402
import scale_vm as vm  # noqa: E402

s, e, require = vm.s, vm.e, vm.require
ROOT = vm.ROOT
SDK_CAPTURE = "300b2972e92e782db5cbc0b52257c16ef45bb7e2889af238bae70ad57f178d1f"
ORDERS = ("ordered", "reverse", "mixed")
STEPS = "25000000"


def rotation():
    table = {}
    h = 0
    for i in range(384):
        table[i * 17 % 31 - 15] = -i
        if i % 3 == 0:
            table.pop(i * 11 % 31 - 15, None)
        for k, v in sorted(table.items()):
            h = (h * 257 + (k + 16) * 512 - v) % 1000000007
    return h


def movement(order, n):
    # Independent reference, indexed by insertion rank. The SDK workload
    # splits the descending stream into two disjoint six-digit key ranges.
    sizes = [min(n, 50000), max(0, n - 50000)] if order == "string" else [n]
    growth = 0
    for count in sizes:
        limit = 4
        while limit < count:
            growth += limit
            limit *= 2
    old = new = 0
    if order == "mixed":
        keys = []
        for i in range(n):
            key = i * 7919 % n
            rank = bisect.bisect_left(keys, key)
            keys.insert(rank, key)
            old += i - rank
            new += min(i - rank, rank)
    elif order in ("reverse", "string"):
        old = sum(x * (x - 1) // 2 for x in sizes)
    else:
        require(order == "ordered", "unknown order")
    return old, new, 0 if order == "ordered" else growth


def validate(order, n, row):
    want = vm.reference(n) if order == "string" else (n - 1) ** 2 - 5
    old, new, growth = movement(order, n)
    a, b = row["before"], row["after"]
    require(
        a["graph"] == b["graph"]
        and a["artifacts"]["web/app.wasm"] == b["artifacts"]["web/app.wasm"],
        "core drift",
    )
    for item, shift, copies in ((a, old, 0), (b, new, growth)):
        stats = item["work"]
        require(
            item["native"] == dict(exit=0, stderr="", stdout=f"{want}\n")
            and stats["value"] == str(want)
            and stats["writes"] == n + 1
            and stats["reads"] == 2
            and stats["shifts"] == shift
            and stats["growth"] == copies
            and type(stats["comparisons"]) is int
            and stats["comparisons"] > 0,
            "wrong work or answer",
        )
    require(a["work"]["comparisons"] == b["work"]["comparisons"], "comparison drift")
    require(b["interpreter"] == b["native"], "interpreter drift")


def execute(args, base, compiler, raw, want, mode=None):
    row = pair.build(compiler, base, raw)
    output = f"{want}\n"
    row["native"] = e.observation(["./native"], base, 0, output)[0]
    if mode != "before":
        row["interpreter"] = e.observation(
            [compiler, "run", "app.spx", "--max-steps", STEPS], base, 0, output
        )[0]
    if mode is None:
        shutil.copyfile(ROOT / "invoke.mjs", base / "invoke.mjs")
        row["web"] = e.observation([args.node, "invoke.mjs", "spx"], base, 0, output)[0]
    else:
        shutil.copyfile(ROOT / "relocations.mjs", base / "relocations.mjs")
        row["work"] = json.loads(s.invoke([args.node, "relocations.mjs", mode], base))
    return row


def workload(args, base, order, n, enc):
    if order == "string":
        raw = vm.source(n, "spx")
        want = vm.reference(n)
    else:
        raw = pair.bulk(order, n)
        want = n * (n - 1) - (n - 1) - 5
    row = dict(source=s.costs(raw, enc))
    for mode, compiler in [("before", args.baseline), ("after", args.compiler)]:
        row[mode] = execute(
            args, base / f"{order}-{n}-{mode}", compiler, raw, want, mode
        )
    validate(order, n, row)
    return row


def cases():
    return [("string", n) for n in vm.SIZES] + [
        (order, n) for order in ORDERS for n in vm.SIZES[:2]
    ]


def pins(args):
    tools = pair.pins(args)
    tools["drivers"].update(
        {
            p: s.pin(ROOT / p)
            for p in (
                "scale.py",
                "scale_vm.py",
                "scale_vm.json",
                "scale.spx",
                "scale.aos",
                "rotate.spx",
                "range_index.spx",
                "relocations.mjs",
            )
        }
    )
    return tools


def capture(args):
    tools = pins(args)
    require(tools["baseline"] != tools["compiler"], "identical compilers")
    sdk = ROOT / "scale_vm.json"
    require(s.pin(sdk) == SDK_CAPTURE, "SDK archive drift")
    vm_tools = json.loads(sdk.read_bytes())["tools"]
    require(
        all(s.pin(ROOT / f) == digest for f, digest in vm_tools["drivers"].items()),
        "VM driver drift",
    )
    enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        controls = {}
        for name, value in [
            ("rotate", rotation()),
            ("range_index", sum(2 * i if i != 50000 else -5 for i in range(100000))),
        ]:
            controls[name] = execute(
                args,
                base / name,
                args.compiler,
                (ROOT / f"{name}.spx").read_bytes(),
                value,
            )
        failed = pair.capacity(args, base)
        results = {
            f"{order}:{n}": workload(args, base, order, n, enc) for order, n in cases()
        }
    require(tools == pins(args), "input drift")
    return dict(
        schema="semaprax.ailangcore-scale.v1",
        tools=tools,
        controls=controls,
        steps=int(STEPS),
        limit=failed,
        cases=results,
    )


if __name__ == "__main__":
    vm.main(("baseline", "compiler"), capture)
