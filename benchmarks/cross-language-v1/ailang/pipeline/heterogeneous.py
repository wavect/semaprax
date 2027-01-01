"""Exercise bundled heterogeneous list callbacks through real Project backends."""

import argparse
from pathlib import Path
import shutil
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check  # noqa: E402

CASES = (
    "explicit",
    "inferred",
    "failure",
    "wrong-return",
    "wrong-argument",
    "partial",
    "surplus",
)
IMPORTS = """use function @id("std.list.map_to") from std.list as convert_items;
use function @id("std.list.fold_into") from std.list as reduce_items;
"""
CALLBACKS = """
@id("consumer.count_true")
fn count_true(total: i64, item: bool) -> i64
{
    if item { total + 1 } else { total }
}

@id("consumer.digits")
fn digits(total: i64, item: bool) -> i64
{
    if item { total * 10 + 1 } else { total * 10 }
}

@id("consumer.wrong_argument")
fn wrong_argument(total: bool, item: bool) -> i64
{
    if total && item { 1 } else { 0 }
}
"""


def run_case(compiler, case):
    with tempfile.TemporaryDirectory(prefix="spx-heterogeneous-") as directory:
        root = Path(directory).resolve()
        shutil.copytree(check.BUNDLED / "src", root / "src")
        shutil.copyfile(check.BUNDLED / "semaprax.toml", root / "semaprax.toml")
        app = root / "src/app.spx"
        source = app.read_text(encoding="utf-8")
        marker = '@id("consumer.main")'
        if source.count(marker) != 1 or source.count("module consumer.app;\n") != 1:
            raise AssertionError("unexpected bundled consumer")
        source = source.replace(
            "module consumer.app;\n", "module consumer.app;\n" + IMPORTS, 1
        )
        source = source[: source.index(marker)] + CALLBACKS
        types_map = "<i64, bool>" if case != "inferred" else ""
        types_fold = "<bool, i64>" if case != "inferred" else ""
        convert = f"convert_items{types_map}"
        reduce = f"reduce_items{types_fold}"
        expected = "42"
        refusal = None
        failure = None
        if case in ("explicit", "inferred"):
            # Four items yield true,false,true,false: 1010; count is two.
            body = f"""    let ordered = {reduce}({convert}(range(0, 4), even), 0, digits);
    let count = {reduce}({convert}(range(0, 4), even), 0, count_true);
    let empty = {reduce}({convert}(range(0, 0), even), 7, count_true);
    if ordered == 1010 && count == 2 && empty == 7 {{ 42 }} else {{ -1 }}
"""
        elif case == "failure":
            # Input and partially built output remain owned when item 3 fails.
            source = source.replace(
                "    value % 2 == 0",
                "    if value == 3 { 9223372036854775807 + value > 0 } else { value % 2 == 0 }",
            )
            body = f"    {reduce}({convert}(range(0, 5), even), 0, count_true)\n"
            expected = failure = "addition overflow"
        elif case == "wrong-return":
            body = f"    {reduce}({convert}(range(0, 4), increment), 0, count_true)\n"
            refusal = "SPX-T205"
        elif case == "wrong-argument":
            body = f"    {reduce}({convert}(range(0, 4), even), 0, wrong_argument)\n"
            refusal = "SPX-T205"
        elif case in ("partial", "surplus"):
            args = "<i64>" if case == "partial" else "<i64, bool, u8>"
            body = (
                f"    {reduce}(convert_items{args}(range(0, 4), even), 0, count_true)\n"
            )
            alias = "convert_items"
            if case == "surplus":
                alias = "classify_items"
                source = source.replace("as convert_items;", f"as {alias};")
                source += '@id("consumer.local") fn map_to(x:i64)->i64 { x }\n'
                body = body.replace("convert_items", alias)
            refusal = "SPX-T225"
        else:
            raise ValueError("unknown case")
        source += marker + "\nfn main() -> i64\n{\n" + body + "}\n"
        app.write_text(source, encoding="utf-8")
        check.run(root, compiler, "fmt", app)
        if refusal:
            error = check.run(root, compiler, "run", ".", error=refusal)
            if refusal == "SPX-T225" and (
                f"generic function `{alias}`".encode() not in error
                or f"`{alias}<T, U>".encode() not in error
                or b"at src/app.spx:" not in error
            ):
                raise AssertionError(error[:800])
            print(case, refusal)
            return
        for extra in ([], ["--native"]):
            output = check.run(root, compiler, "run", ".", *extra, error=failure)
            if not failure and output != (expected + "\n").encode():
                raise AssertionError((case, extra, output))
        check.run(root, compiler, "build", ".", "--target", "web", "-o", "site")
        (root / "probe.mjs").write_text(check.WASM, encoding="utf-8")
        output = check.run(root, "node", "probe.mjs")
        if output != ((expected + "\n") * 2).encode():
            raise AssertionError((case, output))
        print(case, expected, "on interpreter, native and WebAssembly")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--case", choices=CASES)
    options = parser.parse_args()
    compiler = options.compiler.resolve(strict=True)
    if not options.compiler.is_absolute():
        parser.error("--compiler must be absolute")
    for case in (options.case,) if options.case else CASES:
        run_case(compiler, case)


if __name__ == "__main__":
    main()
