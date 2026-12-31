"""Check the real package boundary, with optional AILANG and token comparisons."""

import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
BUNDLED = HERE / "bundled"
REFERENCE = HERE.with_suffix(".ail")
WASM = """
import { readFileSync } from "node:fs";
import { instantiateBytes, semanticStatus } from "./site/semaprax.js";
const { instance } = await instantiateBytes(readFileSync("site/app.wasm"));
for (let i = 0; i < 2; i++) {
    try {
        console.log(String(instance.exports.semaprax_main()));
    } catch (e) {
        const status = semanticStatus(e);
        if (!status || status.code !== 1) throw e;
        if (status.domain_id === "semaprax.arithmetic.v1") console.log("addition overflow");
        else if (status.domain_id === "semaprax.contract.v1") console.log("semaprax.contract.v1/1");
        else throw e;
    }
}
"""


def run(root, *args, error=None):
    cmd = [str(arg) for arg in args]
    result = subprocess.run(cmd, cwd=root, capture_output=True, timeout=120)
    if error is not None:
        if (
            result.returncode != 1
            or error.encode() not in result.stderr
            or result.stdout
        ):
            raise AssertionError(
                (cmd, result.returncode, result.stdout[:200], result.stderr[:800])
            )
    elif result.returncode:
        raise AssertionError((cmd, result.returncode, result.stderr[:800]))
    return result.stdout if error is None else result.stderr


def check(spx, case, bundled):
    project = BUNDLED if bundled else HERE
    with tempfile.TemporaryDirectory(prefix="spx-pipeline-") as directory:
        root = Path(directory).resolve()
        shutil.copytree(project / "src", root / "src")
        shutil.copyfile(project / "semaprax.toml", root / "semaprax.toml")
        if not bundled:
            subject = run(
                root,
                spx,
                "package",
                "subject",
                HERE / "provider.spx",
                "--version",
                "1.0.0",
            )
            (root / "vendor").mkdir()
            (root / "vendor/pipeline.json").write_bytes(subject)
        app = root / "src/app.spx"
        source = app.read_text()
        expected, refusal, failure = "262668", None, None
        if case == "order":
            # 1..7 leaves 2, 4 and 6. Reversal or unordered folding changes 246.
            source = source.replace("left + right", "left * 10 + right")
            size = "7" if bundled else "7usize"
            source = (
                source[: source.index("    let zero =")] + f"    pipeline({size})\n}}\n"
            )
            expected = "246"
        elif case == "failure":
            # If map advances past item 1 it will instead divide by zero at item 2.
            source = source.replace(
                "    value + 1",
                "    if value == 1 { 9223372036854775807 + value } else { 42 / (value - 2) }",
            )
            expected = failure = "addition overflow"
        elif case == "wrong":
            source = source.replace(", increment)", ", even)")
            refusal = "SPX-T225" if bundled else "SPX-T205"
        elif case == "effect":
            source = source.replace(
                "fn increment(value: i64) -> i64\n{",
                'fn increment(value: i64) -> i64\n    uses { process.stdout.write }\n{\n    println("side effect");',
            )
            refusal = "SPX-T202"
        elif case == "bounds":
            source = (
                source[: source.index("    let zero =")]
                + """    let signed = fold(range(-3, 2), 0, add);
    let backwards = fold(range(9223372036854775807, -9223372036854775807 - 1), 7, add);
    let bottom = fold(range(-9223372036854775807 - 1, -9223372036854775807), 0, add);
    let top = fold(range(9223372036854775806, 9223372036854775807), 0, add);
    if signed == -5 && backwards == 7 && bottom == -9223372036854775807 - 1 && top == 9223372036854775806 { 42 } else { -1 }
}
"""
            )
            expected = "42"
        elif case in ("limit", "overflow"):
            ends = (
                "0, 16777217"
                if case == "limit"
                else "-9223372036854775807 - 1, 9223372036854775807"
            )
            source = source.replace("range(0, n)", f"range({ends})")
            expected = failure = "semaprax.contract.v1/1"
        elif case == "alias":
            source = source.replace("as map;", "as transform;").replace(
                "map(", "transform("
            )
        if case != "matched":
            if source == app.read_text():
                raise AssertionError("case did not change the workload")
            app.write_text(source)
            run(root, spx, "fmt", app)
        else:
            run(root, spx, "fmt", ".", "--check")
        if refusal:
            err = run(root, spx, "run", ".", error=refusal)
            if case == "effect" and not all(
                s in err
                for s in (
                    b"process.stdout.write",
                    b"pure",
                    b"fn(T) -> T" if bundled else b"fn(i64) -> i64",
                )
            ):
                raise AssertionError(err[:1200])
            print(case, refusal)
            return
        for extra in [[], ["--native"]]:
            native_contract = extra and failure == "semaprax.contract.v1/1"
            output = run(
                root,
                spx,
                "run",
                ".",
                *extra,
                error="SEMAPRAX contract failure" if native_contract else failure,
            )
            if native_contract and (
                b"contract: requires" not in output
                or b"in std.list.range" not in output
            ):
                raise AssertionError(output[:800])
            if not failure and output != (expected + "\n").encode():
                raise AssertionError((case, extra, output))
        run(root, spx, "build", ".", "--target", "web", "-o", "site")
        (root / "probe.mjs").write_text(WASM)
        output = run(root, "node", "probe.mjs")
        if output != ((expected + "\n") * 2).encode():
            raise AssertionError((case, output))
        print(case, expected, "on interpreter, native and WebAssembly")


def measure():
    import tiktoken

    for path in [
        REFERENCE,
        HERE / "src/app.spx",
        HERE / "provider.spx",
        HERE / "src/tests.spx",
        HERE / "semaprax.toml",
        BUNDLED / "src/app.spx",
        BUNDLED / "src/tests.spx",
        BUNDLED / "semaprax.toml",
    ]:
        data = path.read_bytes()
        print(
            path.relative_to(HERE.parent),
            len(data),
            *[
                len(tiktoken.get_encoding(name).encode_ordinary(data.decode()))
                for name in ("o200k_base", "cl100k_base")
            ],
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path)
    parser.add_argument("--ailang", type=Path)
    parser.add_argument("--tokens", action="store_true")
    cases = ["matched", "order", "wrong", "effect", "failure"]
    parser.add_argument("--bundled", action="store_true")
    bundled_cases = ["alias", "bounds", "limit", "overflow"]
    parser.add_argument("--case", choices=cases + bundled_cases)
    options = parser.parse_args()
    if not (options.compiler or options.ailang or options.tokens) or (
        options.case and not options.compiler
    ):
        parser.error(
            "select an engine or --tokens, and use --case only with --compiler"
        )
    if options.bundled:
        cases += bundled_cases
    elif options.case in bundled_cases:
        parser.error("this case needs --bundled")
    if options.compiler:
        for case in [options.case] if options.case else cases:
            check(options.compiler.resolve(strict=True), case, options.bundled)
    if options.ailang:
        result = run(
            HERE.parent,
            options.ailang.resolve(strict=True),
            "run",
            "--caps",
            "IO",
            "--entry",
            "main",
            REFERENCE.name,
        )
        if result.strip() != b"262668":
            raise AssertionError(result)
        print("AILANG", result.decode().strip())
    if options.tokens:
        measure()
