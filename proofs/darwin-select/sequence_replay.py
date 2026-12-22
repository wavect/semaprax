"""Bind fresh linked selection receipts to an independent Lean word decoder."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import validator as v  # noqa: E402

CONDITIONS = {
    0: "eq",
    1: "ne",
    2: "hs",
    3: "lo",
    10: "ge",
    11: "lt",
    12: "gt",
    13: "le",
}


def descriptor(w):
    rd, rn, rm = w & 31, (w >> 5) & 31, (w >> 16) & 31
    if w & 0xFFE0FC1F == 0xEB00001F:
        v.require(rn != 31, "SP compare")
        return f"Sequence.Insn.cmp {rn} {rm}"
    if w & 0xFFC0001F == 0xF100001F:
        v.require(rn != 31, "SP compare")
        return f"Sequence.Insn.cmpImm {rn} (BitVec.ofNat 64 {(w >> 10) & 4095})"
    write = rd == 0 or 8 <= rd <= 17
    if w & 0xFFE00000 == 0x52800000:
        v.require(write, "forbidden write")
        return f"Sequence.Insn.movz {rd} (BitVec.ofNat 16 {(w >> 5) & 65535})"
    if w & 0xFFE00800 == 0x9A800000:
        cond = (w >> 12) & 15
        v.require(write and cond in CONDITIONS, "forbidden select")
        inc = "true" if (w >> 10) & 1 else "false"
        return f"Sequence.Insn.select {rd} {rn} {rm} Sequence.Cond.{CONDITIONS[cond]} {inc}"
    raise ValueError(f"unsupported word {w:08x}")


# Independently authored specifications keyed by the exact fixture bytes.
# Never interpolate caller-supplied source into generated Lean.
BUCKET = "if x.slt 10 then 1 else if x.slt 20 then 2 else 3"
SPECS = {
    "36d50fe0cc82cc340e5295e428c358d394f72b11719835ab4559bd6b1f63d5f9": "if x.slt y then x else y",
    "801179ed2bba587f6b5ba27f2ddc8f7beb336e87c4eae7ff4ab30762440ffacd": "if y.slt x then x else y",
    "a1fe61d4d5abbb899968c75ec66efe409a58f6d0de8397bde34caca230f93d3b": BUCKET,
    "40a530a76efdde2fa4e7aa2f1383c54d349e6cf77d80cb12ec45e8aece4a3f37": "if y.slt x then 9 else 6",
}


def binding(words, spec):
    v.require(1 < len(words) <= 64 and words[-1] == 0xD65F03C0, "RET or length")
    statements = ", ".join(descriptor(w) for w in words[:-1])
    original = ", ".join(f"0x{w:08x}" for w in words)
    missing = ", ".join(f"0x{w:08x}" for w in words[:-1])
    assertions = f"""
example : Sequence.decodeWords [{original}] = some [{statements}] := by decide
example (x y : BitVec 64) : (Sequence.execute Sequence.simpleCond (Sequence.initial x y) [{statements}]).isSome = true := by
  simp [Sequence.execute, Sequence.step, Sequence.initial, Sequence.read, Sequence.write, Sequence.writable]
example : Sequence.decodeWords [{missing}] = none := by decide
example : Sequence.decodeWords [0xd503201f, {original}] = none := by decide
example : Sequence.decodeWords [{original}, 0xd65f03c0] = none := by decide
"""
    if spec:
        assertions += f"""
example (x y : BitVec 64) : Sequence.returned Sequence.archCond (Sequence.initial x y) [{original}] =
    some ({spec}) := by
  have decoded : Sequence.decodeWords [{original}] = some [{statements}] := by decide
  rw [Sequence.decoded_sequence_equivalence]
  simp [Sequence.returned, decoded, Sequence.execute, Sequence.step, Sequence.initial,
        Sequence.read, Sequence.write, Sequence.writable, Sequence.simpleCond]
"""
        if spec == BUCKET:
            assertions += "  exact Sequence.bucket x\n"
    return assertions


def filehash(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def invoke(work, argv):
    env = {
        "PATH": "/usr/bin:/bin",
        "LC_ALL": "C",
        "HOME": str(work),
        "TMPDIR": str(work),
    }
    proc = subprocess.run(argv, cwd=work, env=env, capture_output=True, timeout=600)
    v.require(
        proc.returncode == 0 and not proc.stderr and len(proc.stdout) <= 2 << 20,
        (str(argv[0]), proc.returncode, proc.stderr[:1000], proc.stdout[:1000]),
    )
    return proc.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("helper", "clang", "lean", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--source", type=Path, action="append")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    v.require(
        all(p.is_absolute() for p in (args.helper, args.clang, args.lean, args.scratch))
        and all(p.is_absolute() for p in (args.source or []))
        and (args.verify is None or args.verify.is_absolute()),
        "absolute paths required",
    )
    paths = [
        args.helper,
        args.clang,
        args.lean,
        HERE / "Sequence.lean",
        HERE / "sequence_replay.py",
        HERE / "Sequence.axioms",
        Path(sys.executable),
    ]
    before = [filehash(p) for p in paths]
    with tempfile.TemporaryDirectory(
        dir=args.scratch, prefix="select-sequence-"
    ) as temp:
        work = Path(temp)
        opts = [
            sys.executable,
            "-I",
            "-B",
            str(HERE / "replay.py"),
            "--helper",
            str(args.helper),
            "--clang",
            str(args.clang),
            "--scratch",
            str(work),
        ]
        for source in args.source or []:
            opts.extend(["--source", str(source)])
        receipt = invoke(work, opts)
        fresh = json.loads(receipt)
        v.require(
            fresh["schema"] == "semaprax.darwin-select.v1"
            and 0 < len(fresh["cases"]) <= 16,
            "fresh receipt",
        )
        specs = [SPECS.get(row["source_sha256"]) for row in fresh["cases"]]
        if not args.source:
            v.require(
                len(specs) == len(SPECS) and set(specs) == set(SPECS.values()),
                "default specification drift",
            )
        examples = "".join(
            binding([int(w, 16) for w in row["words"]], spec)
            for row, spec in zip(fresh["cases"], specs, strict=True)
        )
        lean_src = (HERE / "Sequence.lean").read_text() + examples
        path = work / "Replay.lean"
        path.write_text(lean_src)
        version = invoke(work, [str(args.lean), "--version"]).decode().strip()
        v.require(
            version.startswith("Lean (version 4.34.0,"), "unexpected Lean version"
        )
        inventory = invoke(work, [str(args.lean), "-j1", str(path)]).decode()
        # The exact trusted axiom inventory is deliberately pinned by a file
        # authored from the independently inspected theorem replay.
        expected = (HERE / "Sequence.axioms").read_text()
        v.require(inventory == expected, "axiom inventory drift")
    v.require(before == [filehash(p) for p in paths], "tool drift")
    report = {
        "schema": "semaprax.darwin-select-sequence.v1",
        "fresh": fresh,
        "lean": {
            "return_specifications": specs,
            "version": version,
            "axioms": inventory,
            "generated_sha256": hashlib.sha256(lean_src.encode()).hexdigest(),
        },
        "model_sha256": before[3],
        "bridge_sha256": before[4],
        "lean_sha256": before[2],
        "axiom_inventory_sha256": before[5],
        "python_sha256": before[6],
    }
    result = (json.dumps(report, sort_keys=True, separators=(",", ":")) + "\n").encode()
    if args.verify:
        v.require(args.verify.read_bytes() == result, "replay mismatch")
    sys.stdout.buffer.write(result)


if __name__ == "__main__":
    try:
        main()
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        subprocess.SubprocessError,
    ) as error:
        print(f"select sequence refused: {error}", file=sys.stderr)
        sys.exit(2)
