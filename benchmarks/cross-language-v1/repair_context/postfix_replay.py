"""Validate postfix translation against an independent oracle on three engines."""

import argparse
from pathlib import Path
import shutil
import tempfile

from build_roots import RUNNER, observe
from common import (
    CheckedFailure,
    REPO_ROOT,
    compiler_argv,
    compiler_identity,
    dumps,
    file_sha256,
    run,
    run_ok,
    sha256,
)
from postfix_oracle import Refusal, evaluate, validate
from variant_cases import NODE_FLAG

COMPILER = REPO_ROOT / "proofs/postfix/compiler.spx"
SAMPLE = REPO_ROOT / "proofs/postfix/sample.post"


def require(condition, detail):
    if not condition:
        raise CheckedFailure("postfix_replay", detail)


def replay(argv: list[str], root: Path, on_case=None):
    root = root.resolve()
    root.mkdir(parents=True, exist_ok=True)
    node = shutil.which("node")
    clang = shutil.which("clang")
    require(node is not None and clang is not None, "node and clang are required")
    translator = root / "translator"
    require(not translator.exists(), "translator destination must be fresh")
    run_ok(
        [*argv, "build", str(COMPILER), "--target", "native", "-o", str(translator)],
        root,
        timeout=60,
    )
    cases = [
        ("sample", SAMPLE.read_bytes()),
        ("subtract", b"72-"),
        ("negative", b"2\t7\r\n-"),
        ("balanced", b"56-92-*"),
        ("zero", b"0"),
        ("depth", b"98765432+++++++"),
        ("multiplication", b"99*" + b"9*" * 14),
        ("token_limit", b"1" + b"~" * 30),
        ("whitespace", b"1" + b" " * 127),
    ]
    evidence = []
    for number, (name, source) in enumerate(cases):
        work = root / ("case-" + str(number))
        work.mkdir()
        (work / "input.post").write_bytes(source)
        result = run([str(translator), "input.post"], work, timeout=30)
        require(result.status == 0 and not result.stderr, f"{name} translator refused")
        generated = result.stdout
        rows = validate(source, generated)
        expected = rows[-1]["value"]
        if name == "sample":
            require(expected == -21, "sample changed")
            require(generated == SAMPLE.with_suffix(".spx").read_bytes(), "published example drift")
        module = work / "compiled.spx"
        module.write_bytes(generated)
        run_ok([*argv, "check", module.name], work, timeout=30)
        run_ok([*argv, "fmt", module.name, "--check"], work, timeout=30)
        graph = run_ok([*argv, "graph", module.name], work, timeout=30)
        run_ok([*argv, "fmt", module.name], work, timeout=30)
        require(
            graph == run_ok([*argv, "graph", module.name], work, timeout=30), f"{name} graph drift"
        )
        require(module.read_bytes() == generated, f"{name} source drift")
        if on_case is not None:
            on_case(name, source, generated, graph)
        native, wasm = work / "app", work / "package"
        for target, output in [("native", native), ("wasm", wasm)]:
            run_ok(
                [*argv, "build", module.name, "--target", target, "-o", str(output)],
                work,
                timeout=60,
            )
        commands = [
            ("interpreter", [*argv, "run", module.name]),
            ("native", [str(native)]),
            ("wasm", [node, NODE_FLAG, str(RUNNER), str(wasm / "app.wasm"), "1"]),
        ]
        for lane, command in commands:
            observe(command, work, lane, expected)
        require(module.read_bytes() == generated, f"{name} source changed after execution")
        evidence.append(
            {
                "name": name,
                "value": expected,
                "tokens": len(rows),
                "source": sha256(source),
                "generated": sha256(generated),
                "graph": sha256(graph),
                "native": file_sha256(native),
                "wasm": file_sha256(wasm / "app.wasm"),
            }
        )
    invalid = [
        (COMPILER.parent / "rejected.post").read_bytes(),
        b'@id("fake")',
        "π".encode(),
        b"",
        b"1+",
        b"12",
        b"1x",
        b"123456789",
        b"1" + b"~" * 31,
        b"1" + b" " * 128,
        b"~",
        b"1 2 + +",
    ]
    negative = root / "invalid.post"
    for i, source in enumerate(invalid):
        negative.write_bytes(source)
        try:
            evaluate(source)
        except Refusal:
            pass
        else:
            raise CheckedFailure("postfix_replay", f"invalid control {i} accepted by oracle")
        response = run([str(translator), negative.name], root, timeout=30)
        require(
            (response.status, response.stdout, response.stderr)
            == (2, b"", b"invalid expression\n"),
            f"invalid control {i}",
        )
    for args in ([], ["invalid.post", "invalid.post"]):
        response = run([str(translator), *args], root, timeout=30)
        require(
            (response.status, response.stdout, response.stderr)
            == (2, b"", b"invalid expression\n"),
            "usage control",
        )
    return {
        "schema": "semaprax.postfix-replay.v1",
        "compiler": compiler_identity(argv, root, 30),
        "translator_source": file_sha256(COMPILER),
        "translator": file_sha256(translator),
        "runner": file_sha256(RUNNER),
        "node": file_sha256(Path(node)),
        "clang": file_sha256(Path(clang)),
        "node_flag": NODE_FLAG,
        "cases": evidence,
        "negative_controls": len(invalid) + 2,
        "engine_observations": len(cases) * 3,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    args = parser.parse_args()
    argv = compiler_argv(args.semaprax)
    with tempfile.TemporaryDirectory() as tmp:
        print(dumps(replay(argv, Path(tmp))).decode(), end="")


if __name__ == "__main__":
    main()
