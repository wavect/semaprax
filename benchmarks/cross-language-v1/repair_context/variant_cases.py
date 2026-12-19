"""Finite case-order, grouping and checked-failure regression across three lanes."""

import argparse
from pathlib import Path
import platform
import shutil
import tempfile

from build_roots import RUNNER, observe
from common import (
    CheckedFailure,
    compiler_argv,
    compiler_identity,
    dumps,
    file_sha256,
    run,
    run_ok,
    sha256,
    strict_json,
)

# Expected values are independent of case indices, graph output and the three engines.
VALUES = {
    "Empty": ("Empty {}", 17),
    "Number": ("Number { value: 23 }", 48),
    "Pair": ("Pair { left: 7, right: 3 }", 73),
    "Stop": ("Stop {}", None),
}
ORDERS = (tuple(VALUES), ("Pair", "Stop", "Empty", "Number"))
FIELDS = {
    "Number": '@id("choice.number.value") value: i64,',
    "Pair": '@id("choice.pair.left") left: i64, @id("choice.pair.right") right: i64,',
}
# Use inline Wasm bounds checks under the child address-space limit.
NODE_FLAG = "--disable-wasm-trap-handler"
STOP = "Choice::Stop {} => shift(-1) + shift(101),"


def require(condition, label):
    if not condition:
        raise CheckedFailure("variant_replay", label)


def make_source(order, name, grouped):
    declarations = []
    for case in order:
        fields = " { " + FIELDS[case] + " }" if case in FIELDS else ""
        declarations.append(f'@id("choice.{case.lower()}") {case}{fields},')
    selector = "(item)" if grouped else "item"
    expr = "(n * 2) + 2" if grouped else "n * 2 + 2"
    return f"""module example;
@id("choice")
variant Choice {{
    {chr(10).join(declarations)}
}}
@id("example.shift")
fn shift(x: i64) -> i64
    requires x >= 0
    ensures result <= 100
{{ x }}
@id("example.select")
fn select(item: Choice) -> i64 {{
    match {selector} {{
        Choice::Number {{ value: n }} => {expr},
        Choice::Pair {{ left: a, right: b }} => a * 10 + b,
        Choice::Empty {{}} => match item {{ Choice::Empty {{}} => 17, _ => shift(-1), }},
        {STOP}
    }}
}}
@id("example.main")
fn main() -> i64 {{ select(Choice::{VALUES[name][0]}) }}
""".encode()


def inspect_graph(raw, order):
    nodes = strict_json(raw, "case graph")["nodes"]
    (variant,) = [node for node in nodes if node["id"] == "choice"]
    ids = ["choice." + name.lower() for name in order]
    require(variant["kind"] == "variant" and variant["cases"] == ids, "case inventory")
    for index, name in enumerate(order):
        (case,) = [node for node in nodes if node["id"] == ids[index]]
        require(
            case["kind"] == "variant_case"
            and case["owner"] == "choice"
            and case["name"] == name
            and case["index"] == index
            and case["persistent"],
            "case identity",
        )


def replay(compiler, root, node, clang):
    tools = dict(
        semaprax=compiler_identity(compiler, root, 15),
        system=platform.platform(),
        machine=platform.machine(),
        node=file_sha256(node),
        clang=file_sha256(clang),
        runner=file_sha256(RUNNER),
        node_flag=NODE_FLAG,
        node_version=run_ok([str(node), "--version"], root, timeout=10).decode().strip(),
        clang_version=run_ok([str(clang), "--version"], root, timeout=10).decode().splitlines()[0],
    )
    rows = []
    bad = root / "missing.spx"
    bad.write_bytes(make_source(ORDERS[0], "Stop", False).replace(STOP.encode(), b""))
    refusal = run([*compiler, "check", bad.name, "--json"], root, timeout=15)
    require(
        refusal.status == 1 and strict_json(refusal.stdout, "missing arm")["code"] == "SPX-M101",
        "expected missing-case diagnostic",
    )
    for order in ORDERS:
        for name, (_, expected) in VALUES.items():
            previous = None
            for grouped in (False, True):
                work = root / str(len(rows))
                work.mkdir()
                path = work / "example.spx"
                source = make_source(order, name, grouped)
                path.write_bytes(source)

                def invoke(*args):
                    return run_ok([*compiler, *map(str, args)], work, timeout=30)

                graph = invoke("graph", path.name)
                inspect_graph(graph, order)
                invoke("fmt", path.name)
                canonical = path.read_bytes()
                invoke("fmt", path.name, "--check")
                require(
                    path.read_bytes() == canonical and graph == invoke("graph", path.name),
                    "graph round trip",
                )
                if previous is not None:
                    require(previous == canonical, "redundant grouping changed canonical bytes")
                previous = canonical
                app = work / "app"
                pkg = work / "pkg"
                invoke("build", path, "--target", "native", "-o", app)
                invoke("build", path, "--target", "wasm", "-o", pkg)
                wasm = pkg / "app.wasm"
                lanes = dict(
                    interpreter=[*compiler, "run", path],
                    native=[app],
                    wasm=[node, NODE_FLAG, RUNNER, wasm, 1],
                )
                for lane, cmd in lanes.items():
                    if lane == "wasm" and expected is None:
                        # Aggregate Wasm sends selector 9 for a false precondition.
                        # The browser host maps it to contract.v1/1. A false
                        # postcondition from the later call would send 10.
                        result = run(list(map(str, cmd)), work, timeout=30)
                        data = strict_json(result.stdout, "aggregate failure")
                        require(
                            result.status == 0
                            and not result.stderr
                            and data["status"] == "contract_fail"
                            and data["code"] == 9,
                            "wrong aggregate failure",
                        )
                    else:
                        observe(cmd, work, lane, expected)
                    if not rows:
                        try:
                            observe(cmd, work, lane, 18)
                        except CheckedFailure as exc:
                            require("expected 18" in str(exc), "wrong negative control")
                        else:
                            require(False, "accepted wrong result")
                require(path.read_bytes() == canonical, "input drift")
                rows.append(
                    dict(
                        order=list(order),
                        selected=name,
                        grouped=grouped,
                        expected=expected,
                        source=sha256(source),
                        canonical=sha256(canonical),
                        graph=sha256(graph),
                        native=file_sha256(app),
                        wasm=file_sha256(wasm),
                        verified=list(lanes),
                    )
                )
    require(len(rows) == 16, "incomplete matrix")
    return dict(
        tools=tools,
        missing_arm="SPX-M101",
        wrong_result_rejected=list(rows[0]["verified"]),
        first_failure=dict(interpreter="contract.v1/1", native="requires x >= 0", wasm_selector=9),
        cases=rows,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        result = replay(
            compiler_argv(args.semaprax),
            Path(work),
            Path(shutil.which("node") or "").resolve(),
            Path(shutil.which("clang") or "").resolve(),
        )
        print(dumps(result).decode(), end="")
