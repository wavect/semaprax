"""Observe sunholo-data/ailang v1.2.0 integer readers on macOS arm64."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import tiktoken

ROOT = Path(__file__).resolve().parent
RELEASE = "4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d"
BINARY = "69e52462743ebd117a0b888f3b543dc7c8519d1d8c7fcaee40f29cb8c4314992"
DESIGN = "design_docs/planned/v1_2_0/m-binary-integer-readers.md"
BUILTINS = "internal/builtins/array_codec.go"
ADAPTER = "internal/bytecode/builtin_adapt.go"
PARITY = "internal/vm/builtins_array_codec_test.go"
PINS = {
    DESIGN: "a9e38d23f36a6e820fbe38e7ba37479ae6fe4da38450bdb31daa5485b0b202b1",
    "std/bytes.ail": "d88ceb1b0811c23dfa6e365f0ec959c7dd67deda3ccf8bc5225d8bbfb9266ae2",
    "std/array.ail": "425d8cc10b14d750b59d67e1c995d43e9edc9319e101d05966bd0730387b54c7",
    BUILTINS: "a7339a634d611f48d9bf680ea11870de3df55fb898b3b0d254f9c2df9638cd1c",
    ADAPTER: "f661b7f12fb95c6ce37aaae4eaded3d38f5ab30cd4924ebe415d39d6acda4a88",
    PARITY: "17709d9baffc30c81c3b677200606576613d1b58a94df679e958176588df153d",
}
SCALAR = "byteAt"
ABSENT = "decodeI32LE"
MAX = 2**63 - 1
WIDTHS = {"I64": 8, "U32": 4}
ENCODINGS = ("o200k_base", "cl100k_base")


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def pin(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def encode(obj):
    return (
        json.dumps(
            obj, sort_keys=True, ensure_ascii=False, separators=(",", ":")
        ).encode()
        + b"\n"
    )


def exported():
    return ["decode" + t + "LE" + suffix for t in WIDTHS for suffix in ("", "Strided")]


def inventory(src):
    plan = sorted(
        set(
            re.findall(
                r"\x60((?:read|decode)(?:I64|U32|I32|U16)(?:LE|BE)(?:Strided)?)\(",
                src[DESIGN],
            )
        )
    )
    require(len(plan) == 24, "unexpected plan")
    codec = src[BUILTINS]
    regs = {}
    for name in plan:
        module = "bytes" if name.startswith("read") else "array"
        rows = re.findall(
            r"^export pure func " + name + r"\(([^)]*)\).*? = (\w+)\(([^)]*)\)$",
            src[f"std/{module}.ail"],
            re.M,
        )
        if name not in exported():
            require(f"export pure func {name}(" not in src[f"std/{module}.ail"], name)
            continue
        require(len(rows) == 1, name)
        args, op, call = rows[0]
        arity = 4 if name.endswith("Strided") else 1
        require(
            [v.split(":")[0] for v in args.split(", ")] == call.split(", ")
            and len(call.split(", ")) == arity,
            name,
        )
        fn = "registerArray" + name[0].upper() + name[1:]
        require(
            "\t" + fn + "()\n" in codec
            and re.search(
                r"func "
                + fn
                + r'\(\) \{\s*registerArrayCodecBuiltin\("'
                + op
                + r'",\s*"[^"]+",\s*'
                + str(arity)
                + ",",
                codec,
            ),
            name,
        )
        require(
            '"_' + op + '"' in src[PARITY] and "builtins.AllSpecs()" in src[ADAPTER],
            name,
        )
        regs[name] = {"builtin": op, "registration": fn, "arity": arity}
    require(sorted(regs) == sorted(exported()), "registry drift")
    return dict(planned=plan, registered=regs)


def fixtures():
    for kind, width in WIDTHS.items():
        name = "decode" + kind + "LE"
        limit = (1 << (8 * width - 1)).to_bytes(width, "little")
        words = (
            limit
            + bytes([255]) * width
            + bytes(width)
            + (2 ** (8 * width - 1) - 1).to_bytes(width, "little")
        )
        interleaved = b"\x10\x20" + words[:width] + b"\x11" + words[width : 2 * width]
        for tag, data in (("bounds", words), ("empty", b""), ("truncated", words[:-1])):
            yield kind + "-" + tag, name, data, ()
        for tag, offset, stride, count in (
            ("column", 2, width + 1, 2),
            ("last", width + 3, MAX, 1),
            ("end", len(interleaved), width, 0),
            ("negative-offset", -1, width, 1),
            ("negative-count", 0, width, -1),
            ("overlap-empty", 0, width - 1, 0),
            ("overlap", 0, width - 1, 2),
            ("past-empty", len(interleaved) + 1, width, 0),
            ("truncated-column", 2, width + 2, 2),
            ("huge-count", 0, width, MAX),
            ("huge-stride", 0, MAX, 2),
        ):
            yield (
                kind + "-" + tag,
                name + "Strided",
                interleaved,
                (offset, stride, count),
            )


def reference(name, data, layout):
    signed = name.startswith("decodeI64")
    width = 8 if signed else 4

    def err(msg):
        return f'Err("{name}: {msg}")\n'

    if layout:
        start, step, count = layout
        if start < 0:
            return err(f"offset {start} must be non-negative")
        if count < 0:
            return err(f"count {count} must be non-negative")
        if step < width:
            return err(f"stride {step} is less than element width {width}")
        if start > len(data):
            return err(f"offset {start} out of bounds for {len(data)} bytes")
        # Python integers have arbitrary precision, even on a hostile count.
        if count and start + (count - 1) * step + width > len(data):
            return err(
                f"range (offset={start}, stride={step}, count={count}, width={width}) exceeds {len(data)} bytes"
            )
    else:
        if len(data) % width:
            noun = "ints" if signed else "uint32s"
            return err(
                f"{len(data)} bytes is not a whole number of {width}-byte {noun}"
            )
        start, step, count = 0, width, len(data) // width
    indexes = (start + i * step for i in range(count))
    vals = [
        int.from_bytes(data[p : p + width], "little", signed=signed) for p in indexes
    ]
    return "Ok(#" + str(vals) + ")\n"


def source(name, data=b"\x00" * 7 + b"\x80", layout=None):
    if layout is None:
        layout = (0, 8, 1) if name.endswith("Strided") else ()
    if name.startswith("read") or name == SCALAR:
        imports = f"import std/bytes (fromInts, {name})\nimport std/option (Option)"
        result = "Option[int]"
        layout = (0,)
    else:
        imports = f"import std/bytes (fromInts)\nimport std/array ({name})"
        result = "Result[Array[int], string]"
    extra = "".join(f", {x}" for x in layout)
    return f"module probe\n{imports}\nexport pure func main() -> {result} = {name}(fromInts({list(data)}){extra})\n"


def costs(raw, enc):
    return dict(
        bytes=len(raw.encode()),
        **{k: len(e.encode_ordinary(raw)) for k, e in enc.items()},
    )


def run(binary, folder, *args):
    cmd = [
        "/usr/bin/sandbox-exec",
        "-D",
        f"BINARY={binary}",
        "-D",
        f"WORK={folder}",
        "-f",
        ROOT / "run.sb",
        binary,
        *args,
    ]
    p = subprocess.run(
        cmd,
        cwd=folder,
        env=dict(
            HOME=str(folder),
            TMPDIR=str(folder),
            AILANG_HOME=str(folder),
            PATH="/usr/bin:/bin",
            LC_ALL="C",
        ),
        capture_output=True,
        stdin=subprocess.DEVNULL,
        timeout=15,
    )
    require(
        p.returncode in (0, 1) and not p.stderr and len(p.stdout) < 16384,
        (args, p.returncode, p.stderr[:300]),
    )
    return dict(exit=p.returncode, stdout=p.stdout.decode(), stderr=p.stderr.decode())


def validate_check(name, row):
    good = name == SCALAR or name in exported()
    result = json.loads(row["stdout"])
    require(
        result["file"] == "probe.ail"
        and row["exit"] == int(not good)
        and result["passed"] is good
        and result["error_count"] == len(result["errors"]) == int(not good),
        (name, row),
    )
    if not good:
        diag = result["errors"][0]
        module = "bytes" if name.startswith("read") else "array"
        require(
            diag["code"] == "IMP010"
            and diag["message"].startswith(
                f"symbol '{name}' not exported by 'std/{module}'"
            ),
            (name, row),
        )


def validate_fix(before, after, fix, recheck):
    require(
        after
        == before.replace(
            "import std/array (decodeI32LE)", "import std/array (decodeF32LE)"
        )
        and before != after,
        after,
    )
    require(fix == recheck and fix["exit"] == 1, fix)
    data = json.loads(fix["stdout"])
    require(
        data["passed"] is False
        and data["error_count"] == 1
        and "undefined variable: decodeI32LE" in data["errors"][0]["message"],
        data,
    )


def collect(args):
    def pins():
        require(pin(args.ailang) == BINARY, "wrong binary")
        require(
            all(pin(args.upstream / p) == h for p, h in PINS.items()), "wrong source"
        )
        return {p: pin(ROOT / p) for p in ("measure.py", "run.sb")}

    drivers = pins()
    inv = inventory({p: (args.upstream / p).read_text() for p in PINS})
    enc = {k: tiktoken.get_encoding(k) for k in ENCODINGS}
    imports = {}
    executions = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        version = run(args.ailang, base, "version")
        require(version["exit"] == 0 and RELEASE in version["stdout"], version)
        for name in [SCALAR, *inv["planned"]]:
            folder = base / name
            folder.mkdir()
            path = folder / "probe.ail"
            text = source(name)
            path.write_text(text)
            outcome = run(args.ailang, folder, "check", "--json", "probe.ail")
            validate_check(name, outcome)
            require(path.read_bytes() == text.encode(), "check wrote source")
            imports[name] = dict(source=text, cost=costs(text, enc), result=outcome)
        copy = base / "fix"
        copy.mkdir()
        original = imports[ABSENT]["source"]
        path = copy / "probe.ail"
        path.write_text(original)
        fix = run(args.ailang, copy, "check", "--json", "--fix", "probe.ail")
        edited = path.read_text()
        fresh = run(args.ailang, copy, "check", "--json", "probe.ail")
        validate_fix(original, edited, fix, fresh)
        require(
            path.read_bytes() == edited.encode()
            and (base / ABSENT / "probe.ail").read_bytes() == original.encode(),
            "fix scope",
        )
        for tag, name, data, layout in fixtures():
            folder = base / tag
            folder.mkdir()
            path = folder / "probe.ail"
            text = source(name, data, layout)
            path.write_text(text)
            expected = reference(name, data, layout)
            runs = {}
            for mode, flags in (
                ("default", []),
                ("bytecode", ["--bytecode"]),
                ("strict", ["--bytecode", "--strict-bytecode"]),
            ):
                runs[mode] = run(
                    args.ailang, folder, "run", *flags, "--entry", "main", "probe.ail"
                )
                require(
                    runs[mode] == dict(exit=0, stdout=expected, stderr="")
                    and path.read_bytes() == text.encode(),
                    (tag, mode, runs[mode], expected),
                )
            executions[tag] = dict(source=text, cost=costs(text, enc), runs=runs)
    require(pins() == drivers, "input drift")
    return dict(
        schema="semaprax.ailang-integers.v1",
        revision=RELEASE,
        binary=BINARY,
        sourcePins=PINS,
        drivers=drivers,
        tokenizer=tiktoken.__version__,
        version=version,
        inventory=inv,
        imports=imports,
        repair=dict(after=edited, fix=fix, recheck=fresh),
        cases=executions,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for k in ("ailang", "upstream", "scratch", "verify"):
        parser.add_argument("--" + k, type=Path, required=k != "verify")
    args = parser.parse_args()
    require(
        all(v is None or v.is_absolute() for v in vars(args).values()),
        "absolute paths required",
    )
    raw = encode(collect(args))
    require(len(raw) <= 131072, "oversized receipt")
    if args.verify:
        require(raw == args.verify.read_bytes(), "receipt differs")
    sys.stdout.buffer.write(raw)
