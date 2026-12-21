"""Run seven full Draft 2020-12 selections without host float decoding."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "schema-suite"))
import suite  # noqa: E402
from suite import require, g  # noqa: E402
from structural import Number, render  # noqa: E402

PIN = "649af71f71cfebd3fcb80ace71dae9f4eca801ccfd0aa511936a4fc2cd4b86eb"
REPORT = HERE / "local.json"


def groups(root=HERE / "upstream"):
    pins = (HERE / "SHA256SUMS").read_bytes()
    require(sha256(pins).hexdigest() == PIN, "pin drift")
    for line in pins.decode().splitlines():
        digest, name = line.split("  ")
        data = (root / name).read_bytes()
        require(sha256(data).hexdigest() == digest, name)
        if name == "LICENSE":
            continue
        tests = json.loads(data, parse_float=Number, parse_int=Number)["tests"]
        for index, group in enumerate(tests):
            tag = group.get("compatibility")
            if tag in {"=3", "<=3", "<=2019", "3,<=4"}:
                continue
            require(tag in {None, "3", "4", "6", "2019", "2020"}, tag)
            key = f"{Path(name).stem}/{index}"
            # Each selected group is self-contained. No reference can change
            # its target after placing the schema under a private property.
            schema = g.Schema(render(group["schema"]).encode(), structural=True)
            require(not schema.refs, key)
            yield key, group


def batches():
    rows = list(groups())
    for start in range(0, len(rows), 8):
        batch = rows[start : start + 8]
        fields = {}
        values = []
        expected = []
        for i, (key, group) in enumerate(batch):
            field = f"g{i}"
            fields[field] = group["schema"]
            for test in group["tests"]:
                raw = render({field: test["data"]}).encode()
                require(0 < len(raw) <= 512, key)
                values.append(raw)
                expected.append((key, field, test["valid"]))
        raw = render({"type": "object", "properties": fields}).encode()
        yield start // 8, raw, values, expected


def execute(raw, values):
    import subprocess

    compiler = Path(os.environ["SPX"])
    scratch = Path(os.environ["TMPDIR"])
    require(compiler.is_absolute() and scratch.is_absolute(), "absolute paths")
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        source, report = g.compile_module(raw, compiler, work, structural=True)
        app = work / "app"
        codes = []
        for start in range(0, len(values), 8):
            chunk = values[start : start + 8]
            (app / "src/app.spx").write_text(suite.entry(chunk), encoding="utf-8")
            for args in (["fmt", app], ["fmt", app, "--check"], ["run", app]):
                p = subprocess.run(
                    [compiler, *args],
                    cwd=work,
                    capture_output=True,
                    timeout=90,
                    env={"HOME": root, "TMPDIR": root, "LC_ALL": "C"},
                )
                require(
                    p.returncode == 0,
                    (args[0], start, p.stdout[-512:], p.stderr[-512:]),
                )
            require(
                (app / "src/validator.spx").read_bytes() == source, "validator drift"
            )
            codes.extend(suite.unpack(int(p.stdout), len(chunk), len(report["errors"])))
        return codes


def measure(run, selection=None):
    records = {}
    counts = dict(groups=0, instances=0, valid=0, invalid=0)
    for index, raw, values, expected in batches():
        if selection is not None and selection != index:
            continue
        generator = g.Generator(g.Schema(raw, structural=True))
        generated = generator.source()
        codes = run(index, raw, values)
        require(type(codes) is list and len(codes) == len(expected), index)
        for (key, field, valid), code in zip(expected, codes, strict=True):
            require(
                type(code) is int and (code == 0 or 3 <= code < len(generator.rows)),
                (key, code),
            )
            require((code == 0) is valid, (key, code, valid))
            if code:
                require(
                    generator.rows[code][1].startswith("/properties/" + field + "/"),
                    (key, code),
                )
            record = records.setdefault(key, dict(batch=index, expected=[], codes=[]))
            record["expected"].append(valid)
            record["codes"].append(code)
            counts["instances"] += 1
            counts["valid" if valid else "invalid"] += 1
        require(bool(generated), index)
    counts["groups"] = len(records)
    return dict(
        revision=suite.REVISION,
        files=PIN,
        profile="semaprax.schema.v3",
        groups=records,
        counts=counts,
    )


def encode(report):
    return (json.dumps(report, indent=2, sort_keys=True) + "\n").encode()


def check(saved):
    records = json.loads(saved)["groups"]

    def read(index, raw, values):
        return [
            code
            for k, _ in groups()
            if records[k]["batch"] == index
            for code in records[k]["codes"]
        ]

    report = measure(read)
    require(encode(report) == saved, "capture drift")
    return report


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--capture", action="store_true")
    mode.add_argument("--verify", action="store_true")
    parser.add_argument("--batch", type=int, choices=range(9))
    args = parser.parse_args()
    saved = None if args.capture else check(REPORT.read_bytes())
    if args.capture or args.verify:
        result = measure(lambda index, raw, values: execute(raw, values), args.batch)
        if args.capture:
            sys.stdout.buffer.write(encode(result))
            return
        target = {
            k: v for k, v in saved["groups"].items() if args.batch in (None, v["batch"])
        }
        require(result["groups"] == target, "live drift")
    print(
        "live" if args.verify else "offline",
        (result if args.verify else saved)["counts"],
    )


if __name__ == "__main__":
    main()
