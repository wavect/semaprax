"""Validate fresh linked production selection wrappers against checked graphs."""

import argparse
import hashlib
import itertools
import json
from pathlib import Path
import platform
import struct
import subprocess
import sys
import tempfile

import z3

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import macho  # noqa: E402
import validator as v  # noqa: E402

BOUNDARIES = (-(1 << 63), -1, 0, 9, 10, 19, 20, (1 << 63) - 1)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def pin(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def read(path, limit):
    v.require(path.is_file() and not path.is_symlink(), "regular file required")
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    v.require(0 < len(data) <= limit, "file size")
    return data


def command(work, *argv):
    env = {
        "PATH": "/usr/bin:/bin",
        "LC_ALL": "C",
        "HOME": str(work),
        "TMPDIR": str(work),
    }
    proc = subprocess.run(argv, cwd=work, env=env, capture_output=True, timeout=120)
    v.require(
        proc.returncode == 0 and not proc.stderr and len(proc.stdout) <= 8 << 20,
        (str(argv[0]), proc.returncode, proc.stderr[:300]),
    )
    return proc.stdout


def controls(graph, words):
    x, y = z3.BitVecs("control_x control_y", 64)
    expected = v.graph_value(graph, x, y)
    selections = [
        i for i, word in enumerate(words[:-1]) if word & 0xFFE00800 == 0x9A800000
    ]
    v.require(selections, "no select instruction for mutation")
    changed = words.copy()
    changed[selections[-1]] ^= 1 << 12
    condition = v.machine(changed, x, y) != expected
    v.solve(condition, z3.sat)
    compare_control = "not_applicable"
    compares = [
        i for i, word in enumerate(words[:-1]) if word & 0xFFE0FC1F == 0xEB00001F
    ]
    if compares:
        changed = words.copy()
        changed[compares[0]] ^= 1 << 16
        v.solve(v.machine(changed, x, y) != expected, z3.sat)
        compare_control = "sat"
    for malformed in (words[:-1], [0xD503201F] + words, words + [0xD65F03C0]):
        try:
            v.machine(malformed, x, y)
        except (ValueError, KeyError):
            continue
        raise ValueError("unsupported instruction sequence was admitted")
    return {
        "select_condition_flip": "sat",
        "compare_operand_flip": compare_control,
        "missing_return": "refused",
        "unknown_instruction": "refused",
        "extra_return": "refused",
    }


def one(args, directory, source):
    directory.mkdir()
    raw = read(source, 262144)
    (directory / "source.spx").write_bytes(raw)
    driver = read(HERE / "driver.c", 65536)
    (directory / "driver.c").write_bytes(driver)
    v.require(not command(directory, args.helper), "emitter output")
    graph_raw = read(directory / "graph.json", 8 << 20)
    graph = json.loads(graph_raw)
    x, y = z3.BitVecs("input_x input_y", 64)
    expected = v.graph_value(graph, x, y)
    generated = read(directory / "generated.c", 8 << 20)
    v.require(
        not command(
            directory, args.clang, "-std=c11", "-O2", "driver.c", "-o", "probe"
        ),
        "clang output",
    )
    image = read(directory / "probe", 64 << 20)
    words = macho.extract(directory)
    result = v.validate(graph, words)
    negative = controls(graph, words)
    for a, b in itertools.product(BOUNDARIES, repeat=2):
        reduced = z3.simplify(
            z3.substitute(expected, (x, z3.BitVecVal(a, 64)), (y, z3.BitVecVal(b, 64)))
        )
        v.require(z3.is_bv_value(reduced), "concrete graph value")
        unsigned = reduced.as_long()
        signed = unsigned if unsigned < 1 << 63 else unsigned - (1 << 64)
        v.require(
            command(directory, directory / "probe", str(a), str(b))
            == f"{signed}\n".encode(),
            "native boundary mismatch",
        )
    v.require(
        read(source, 262144) == raw
        and (directory / "source.spx").read_bytes() == raw
        and (directory / "driver.c").read_bytes() == driver
        and read(directory / "probe", 64 << 20) == image
        and read(directory / "graph.json", 8 << 20) == graph_raw
        and read(directory / "generated.c", 8 << 20) == generated,
        "artifact drift",
    )
    return {
        "source_sha256": digest(raw),
        "graph_sha256": digest(graph_raw),
        "generated_c_sha256": digest(generated),
        "image_sha256": digest(image),
        "words": [f"{word:08x}" for word in words],
        "mismatch": result,
        "controls": negative,
        "boundary_pairs": len(BOUNDARIES) ** 2,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--helper", required=True, type=Path)
    parser.add_argument("--clang", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument(
        "--source",
        action="append",
        type=Path,
        help="canonical source (repeatable), defaults to four fixtures",
    )
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    sources = args.source or [
        HERE / "fixtures" / (name + ".spx")
        for name in ("min", "max", "bucket", "choose")
    ]
    v.require(
        all(
            path.is_absolute()
            for path in [args.helper, args.clang, args.scratch, *sources]
        )
        and (args.verify is None or args.verify.is_absolute()),
        "absolute paths required",
    )
    v.require(
        platform.system() == "Darwin" and platform.machine() == "arm64",
        "requires Darwin arm64",
    )
    v.require(0 < len(sources) <= 16, "source count")
    prior = read(args.verify, 1 << 20) if args.verify else None
    initial = [digest(read(path, 262144)) for path in sources]
    inputs = {
        "helper": pin(args.helper),
        "clang": pin(args.clang),
        "nm": pin(Path("/usr/bin/nm")),
        "z3": z3.get_full_version(),
        "drivers": {
            name: pin(HERE / name)
            for name in ("replay.py", "validator.py", "macho.py", "driver.c", "emit.rs")
        },
    }
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix="darwin-select-") as temp:
        root = Path(temp)
        rows = [one(args, root / str(i), path) for i, path in enumerate(sources)]
    v.require(
        inputs["helper"] == pin(args.helper)
        and inputs["clang"] == pin(args.clang)
        and inputs["nm"] == pin(Path("/usr/bin/nm"))
        and all(
            inputs["drivers"][name] == pin(HERE / name) for name in inputs["drivers"]
        ),
        "tool drift",
    )
    wire = (
        json.dumps(
            {"schema": "semaprax.darwin-select.v1", "tools": inputs, "cases": rows},
            sort_keys=True,
            separators=(",", ":"),
        )
        + "\n"
    ).encode()
    v.require(
        initial
        == [row["source_sha256"] for row in rows]
        == [digest(read(path, 262144)) for path in sources],
        "source drift",
    )
    if args.verify:
        v.require(prior == read(args.verify, 1 << 20) == wire, "receipt mismatch")
    sys.stdout.buffer.write(wire)


if __name__ == "__main__":
    try:
        main()
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        RecursionError,
        struct.error,
        subprocess.SubprocessError,
        z3.Z3Exception,
    ) as error:
        print(f"darwin-select refused: {error}", file=sys.stderr)
        sys.exit(2)
