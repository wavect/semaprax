"""Offline and live checks of a pinned Draft 2020-12 validation sample."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[3] / "scripts/json_schema"))
import generate as g  # noqa: E402

REVISION = "b529d5fbf5e200f4723c3a7f895ca1e8aeb07572"
PINS = "1e1f5c96fb8d4648c35965c9f92e23bd1f9a76c26242d8ea9087a8cb76265802"
REPORT = HERE / "local.json"
# Every group currently selected must execute. A change to this set requires
# explicit review of each newly refused group's stable diagnostic and path.
REFUSALS: dict[str, tuple[str, str]] = {}


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def groups(root=HERE / "upstream"):
    pins = (HERE / "SHA256SUMS").read_bytes()
    require(hashlib.sha256(pins).hexdigest() == PINS, "selection changed")
    for line in pins.decode().splitlines():
        digest, name = line.split("  ")
        raw = (root / name).read_bytes()
        require(hashlib.sha256(raw).hexdigest() == digest, name)
        if name == "LICENSE":
            continue
        for index, group in enumerate(json.loads(raw)["tests"]):
            key = f"{Path(name).stem}/{index}"
            dialect = group.get("compatibility")
            if dialect == "=3":
                continue
            require(dialect in (None, "3", "4", "6", "2019"), key)
            require(1 <= len(group["tests"]) <= 9, key)
            yield key, group


def inputs(group):
    # Keep the decimal spelling of integral floats in schemas. Never coerce 1.0 to 1.
    raw = g.encode(group["schema"])
    values = [g.encode(test["data"]).rstrip(b"\n") for test in group["tests"]]
    require(all(0 < len(value) <= 512 for value in values), group["description"])
    return raw, values


def entry(values):
    # The interpreter returns one i64. Each call owns two decimal digits.
    functions = [g.PREAMBLE]
    terms = [str(100 ** len(values))]
    for i, value in enumerate(values):
        data = ", ".join(f"{n}u8" for n in value)
        functions.append(f"""@id("schema.app.case{i}")
fn case{i}() -> i64
{{
    let data = [{data}];
    let input = array_as_slice(data);
    let code = validate(input);
    if code < 0 || code >= 100 {{ 99 }} else {{ code }}
}}
""")
        terms.append(f"case{i}() * {100**i}")
    functions.append(
        '@id("schema.app.main")\nfn main() -> i64\n{\n' + " + ".join(terms) + "\n}\n"
    )
    return "\n".join(functions)


def unpack(total, count, rows):
    require(3 <= rows <= 99, "code table outside packing range")
    codes = []
    for _ in range(count):
        total, code = divmod(total, 100)
        require(code == 0 or 3 <= code < rows, f"non-validation result {code}")
        codes.append(code)
    require(total == 1, "bad group result")
    return codes


def execute(compiler, scratch, raw, values, *, annotations=False, diagnostics=False):
    with tempfile.TemporaryDirectory(dir=scratch) as name:
        work = Path(name)
        source, report = g.compile_module(
            raw,
            compiler,
            work,
            extended=True,
            annotations=annotations,
            diagnostics=diagnostics,
        )
        app = work / "app"
        (app / "src/app.spx").write_text(entry(values), encoding="utf-8")
        for args in (["fmt", app], ["fmt", app, "--check"], ["run", app]):
            run = subprocess.run(
                [compiler, *args],
                cwd=work,
                capture_output=True,
                timeout=60,
                env={"HOME": name, "TMPDIR": name, "LC_ALL": "C"},
            )
            require(
                run.returncode == 0, (args[0], run.stdout[-512:], run.stderr[-512:])
            )
        require((app / "src/validator.spx").read_bytes() == source, "validator drift")
        require(
            (app / "src/exact.spx").read_bytes() == g.EXACT.read_bytes(), "reader drift"
        )
        return unpack(int(run.stdout), len(values), len(report["errors"]))


def measure(run):
    records = {}
    counts = dict(selected=0, executed=0, refused=0, matched=0, mismatched=0)
    for key, group in groups():
        raw, values = inputs(group)
        expected = [test["valid"] for test in group["tests"]]
        counts["selected"] += len(expected)
        row = records[key] = dict(expected=expected)
        try:
            schema = g.Schema(raw, extended=True)
        except g.Refusal as refusal:
            require((refusal.code, refusal.path) == REFUSALS.get(key), (key, refusal))
            row["refusal"] = dict(code=refusal.code, path=refusal.path)
            counts["refused"] += len(expected)
            continue
        require(key not in REFUSALS, f"unexpected admission {key}")
        generator = g.Generator(schema)
        generator.source()
        try:
            codes = run(key, raw, values)
        except Exception as error:
            error.add_note(f"while processing {key}")
            raise
        require(type(codes) is list and len(codes) == len(expected), key)
        row["codes"] = codes
        for code, valid in zip(codes, expected, strict=True):
            require(
                type(code) is int and (code == 0 or 3 <= code < len(generator.rows)),
                (key, code),
            )
            counts["executed"] += 1
            counts["matched" if (code == 0) is valid else "mismatched"] += 1
    return dict(
        revision=REVISION,
        files=PINS,
        profile="semaprax.schema.v2",
        groups=records,
        counts=counts,
    )


def encode(report):
    return (json.dumps(report, indent=2, sort_keys=True) + "\n").encode()


def check(saved):
    records = json.loads(saved)["groups"]
    report = measure(lambda key, raw, values: records.get(key, {}).get("codes"))
    require(encode(report) == saved, "saved results or accounting changed")
    require(report["counts"]["mismatched"] == 0, "wrong validation result")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument(
        "--verify", action="store_true", help="replay and compare local.json"
    )
    modes.add_argument(
        "--capture", action="store_true", help="emit live report to stdout"
    )
    args = parser.parse_args()
    if not args.capture:
        saved = REPORT.read_bytes()
        report = check(saved)
    if args.capture or args.verify:
        compiler, scratch = Path(os.environ["SPX"]), Path(os.environ["TMPDIR"])
        require(compiler.is_absolute() and compiler.is_file(), "absolute SPX required")
        require(scratch.is_absolute() and scratch.is_dir(), "absolute TMPDIR required")
        report = measure(
            lambda key, raw, values: execute(compiler, scratch, raw, values)
        )
        if args.capture:
            sys.stdout.buffer.write(encode(report))
        require(report["counts"]["mismatched"] == 0, report["counts"])
        if args.verify:
            require(encode(report) == saved, "interpreter results changed")
    if not args.capture:
        print("live" if args.verify else "offline", report["counts"])


if __name__ == "__main__":
    main()
