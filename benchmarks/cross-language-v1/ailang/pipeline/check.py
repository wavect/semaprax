"""Check the real package boundary, with optional AILANG and token comparisons."""

import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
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
        if (!status || status.domain_id !== "semaprax.arithmetic.v1" || status.code !== 1) throw e;
        console.log("addition overflow");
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
    return result.stdout


def check(spx, case):
    with tempfile.TemporaryDirectory(prefix="spx-pipeline-") as directory:
        root = Path(directory).resolve()
        shutil.copytree(HERE / "src", root / "src")
        shutil.copyfile(HERE / "semaprax.toml", root / "semaprax.toml")
        subject = run(
            root, spx, "package", "subject", HERE / "provider.spx", "--version", "1.0.0"
        )
        (root / "vendor").mkdir()
        (root / "vendor/pipeline.json").write_bytes(subject)
        app = root / "src/app.spx"
        source = app.read_text()
        expected, refusal, failure = "262668", None, None
        if case == "order":
            # 1..7 leaves 2, 4 and 6. Reversal or unordered folding changes 246.
            source = source.replace("left + right", "left * 10 + right")
            source = (
                source[: source.index("    let zero =")] + "    pipeline(7usize)\n}\n"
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
            source = source.replace("values, increment", "values, even")
            refusal = "SPX-T205"
        elif case == "effect":
            source = source.replace(
                "fn increment(value: i64) -> i64\n{",
                'fn increment(value: i64) -> i64\n    uses { process.stdout.write }\n{\n    println("side effect");',
            )
            refusal = "SPX-T202"
        if case != "matched":
            if source == app.read_text():
                raise AssertionError("case did not change the workload")
            app.write_text(source)
            run(root, spx, "fmt", app)
        else:
            run(root, spx, "fmt", ".", "--check")
        if refusal:
            run(root, spx, "run", ".", error=refusal)
            print(case, refusal)
            return
        for extra in [[], ["--native"]]:
            output = run(root, spx, "run", ".", *extra, error=failure)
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
    ]:
        data = path.read_bytes()
        print(
            path.name,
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
    parser.add_argument("--case", choices=cases)
    options = parser.parse_args()
    if not (options.compiler or options.ailang or options.tokens) or (
        options.case and not options.compiler
    ):
        parser.error(
            "select an engine or --tokens, and use --case only with --compiler"
        )
    if options.compiler:
        for case in [options.case] if options.case else cases:
            check(options.compiler.resolve(strict=True), case)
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
