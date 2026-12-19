"""Check character spelling equivalence against scalar payloads and physical executions."""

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
from variant_cases import NODE_FLAG

CASES = [
    (0, r"\0"),
    (9, r"\t"),
    (10, r"\n"),
    (13, r"\r"),
    (0x301, r"\u{301}"),
    (0x1F600, r"\u{1f600}"),
    (0x10FFFF, r"\u{10ffff}"),
]
INVALID = {
    "": "SPX-P008",
    "ab": "SPX-P008",
    "a\u0301": "SPX-P008",
    r"\u{D800}": "SPX-P007",
    r"\u{110000}": "SPX-P007",
    r"\u{0000041}": "SPX-P007",
    r"\u{}": "SPX-P007",
    r"\q": "SPX-P007",
}


def require(ok, detail):
    if not ok:
        raise CheckedFailure("scalar_spelling", detail)


def source(body, expected):
    return f"""module spelling;
// Character under test.
@id("spelling.value")
fn symbol() -> char {{ '{body}' }}
// Cross-check one scalar.
@id("spelling.main")
fn main() -> i64 {{
    if symbol() == '\\u{{{expected:x}}}' {{ {expected + 1} }} else {{ -1 }}
}}
""".encode()


def exercise(compiler, root, node, clang):
    tools = dict(
        compiler=compiler_identity(compiler, root, 15),
        system=platform.platform(),
        node=file_sha256(node),
        clang=file_sha256(clang),
        runner=file_sha256(RUNNER),
        node_flag=NODE_FLAG,
        node_version=run_ok([str(node), "--version"], root, timeout=10).decode().strip(),
        clang_version=run_ok([str(clang), "--version"], root, timeout=10).decode().splitlines()[0],
    )
    rows = []
    bad = root / "bad.spx"
    for body, code in INVALID.items():
        data = source(body, 0)
        bad.write_bytes(data)
        for args in [["check", bad.name, "--json"], ["fmt", bad.name, "--check", "--edits"]]:
            result = run([*compiler, *args], root, timeout=15)
            require(
                result.status == 1
                and strict_json(result.stdout, "literal error")["code"] == code
                and bad.read_bytes() == data,
                f"wrong refusal for {body!r}",
            )
    for value, escape in CASES:
        previous = None
        for spelling, body in (("raw", chr(value)), ("escaped", escape)):
            work = root / str(len(rows))
            work.mkdir()
            path = work / "spelling.spx"
            data = source(body, value)
            path.write_bytes(data)

            def invoke(*args):
                return run_ok([*compiler, *map(str, args)], work, timeout=30)

            graph = invoke("graph", path.name)

            # Inspect the actual scalar value, independent of display spelling.
            def payloads(item):
                if isinstance(item, dict):
                    if item.get("kind") == "char" and type(item.get("value")) is int:
                        yield item["value"]
                    for child in item.values():
                        yield from payloads(child)
                elif isinstance(item, list):
                    for child in item:
                        yield from payloads(child)

            found = list(payloads(strict_json(graph, "scalar graph")))
            require(
                len(found) >= 2 and set(found) == {value}, f"wrong graph scalar {value} {found}"
            )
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
                observe(cmd, work, lane, value + 1)
                if not rows:
                    try:
                        observe(cmd, work, lane, 42)
                    except CheckedFailure as exc:
                        require("expected 42" in str(exc), "wrong negative control")
                    else:
                        require(False, "accepted wrong value")
            require(path.read_bytes() == data, "input drift")
            invoke("fmt", path.name)
            canonical = path.read_bytes()
            require(
                f"'{escape}'".encode() in canonical
                and b"// Character under test." in canonical
                and b"// Cross-check one scalar." in canonical,
                "canonical spelling or comment drift",
            )
            invoke("fmt", path.name, "--check")
            require(
                path.read_bytes() == canonical and graph == invoke("graph", path.name), "round trip"
            )
            if previous is not None:
                require(previous == (graph, canonical), "raw and escaped mismatch")
            previous = (graph, canonical)
            rows.append(
                dict(
                    value=value,
                    spelling=spelling,
                    expected=value + 1,
                    source=sha256(data),
                    graph=sha256(graph),
                    canonical=sha256(canonical),
                    native=file_sha256(app),
                    wasm=file_sha256(wasm),
                    verified=list(lanes),
                )
            )
    return dict(
        tools=tools, cases=rows, refusals=INVALID, wrong_value_rejected=list(rows[0]["verified"])
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        result = exercise(
            compiler_argv(args.semaprax),
            Path(work),
            Path(shutil.which("node") or "").resolve(),
            Path(shutil.which("clang") or "").resolve(),
        )
        print(dumps(result).decode(), end="")
