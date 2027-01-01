"""Compare actual project products with independently computed binary64 cells."""

from pathlib import Path
import os
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent
SPX = Path(os.environ["SPX"]).resolve(strict=True)
PAGE = """import {readFileSync} from "node:fs";
import {instantiateBytes} from "./web/semaprax.js";
const {instance, output} = await instantiateBytes(readFileSync("web/app.wasm"), {args: []});
if (Number(instance.exports.semaprax_main()) !== 0) throw Error("failed check");
process.stdout.write(new TextDecoder().decode(output().stdout));
"""


def execute(*command, cwd=None):
    run = subprocess.run(command, cwd=cwd, capture_output=True, timeout=120)
    if run.returncode:
        raise RuntimeError((run.returncode, run.stdout[:1000], run.stderr[:1400]))
    return run.stdout


def reference():
    # Build row lists independently of SEMAPRAX offsets, then store the left
    # input by column and interleave a sentinel before each right-hand row.
    rows = [[1.5, -2.0, 0.125], [2.0**53, 1.0, -(2.0**53)], [3.25, 4.5, -0.75]]
    columns = [[1.0, 1.0, 1.0], [0.25, 0.5, -1.0]]
    expected = []
    for row in rows:
        for column in columns:
            total = 0.0
            for x, y in zip(row, column, strict=True):
                total = total + x * y
            expected.append(total)
    left = [x for chunk in zip(*rows) for x in chunk]
    right = [x for chunk in zip(*columns) for x in (-123.5, *chunk)]
    return left, right, expected


def joined_entry():
    left, right, expected = reference()

    def literals(numbers):
        return ", ".join(map(repr, numbers))

    # Exercise all the same refusal and rounding cases on the compiled targets.
    suite = (ROOT / "src/tests.spx").read_text().replace("matrix.tests", "matrix.app")
    suite = suite.replace(
        '@id("matrix.app.main")',
        'permit { process.stdout.write }\n@id("matrix.app.suite")',
    ).replace("fn main()", "fn suite()")
    checks = " && ".join(
        f"vec_get<f64>(answer.values, {i}usize) == {x!r}"
        for i, x in enumerate(expected)
    )
    return (
        suite
        + f"""
@id("matrix.app.main")
fn main() -> i64 uses {{ process.stdout.write }}
{{
    let checks = suite();
    let a = vec_of<f64>({literals(left)});
    let b = vec_of<f64>({literals(right)});
    let answer = matmul(a, layout(0usize, 3usize, 3usize, 1usize, 3usize), b, layout(1usize, 3usize, 2usize, 3usize, 1usize));
    let good = checks == 0 && answer.status == 0 && vec_len<f64>(answer.values) == 6usize && {checks};
    if good {{ println("verified"); 0 }} else {{ 1 }}
}}
"""
    )


def stage(folder):
    shutil.copyfile(ROOT / "semaprax.toml", folder / "semaprax.toml")
    (folder / "src").mkdir()
    shutil.copyfile(ROOT / "src/product.spx", folder / "src/product.spx")
    (folder / "src/tests.spx").write_text(
        'module matrix.tests;\n@id("matrix.tests.main") fn main() -> i64 { 0 }\n'
    )


def main():
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
        folder = Path(tmp)
        stage(folder)
        (folder / "src/app.spx").write_text(joined_entry())
        (folder / "page.mjs").write_text(PAGE)
        execute(SPX, "fmt", folder)
        for engine, command in (
            ("interpreter", [SPX, "run", folder]),
            ("native", [folder / "native"]),
            ("web", ["node", folder / "page.mjs"]),
        ):
            if engine != "interpreter":
                execute(SPX, "build", folder, "--target", engine, "-o", folder / engine)
            out = execute(*command, cwd=folder)
            if out != b"verified\n":
                raise ValueError((engine, out[:200]))
            print(engine, "passed", flush=True)


if __name__ == "__main__":
    main()
