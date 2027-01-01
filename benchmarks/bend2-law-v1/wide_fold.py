"""Compare a widened countdown fold and probe the shortcut offline."""

import argparse
import json
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from parallel_fold import flags, identity, require

MARKER = b"    /* checked affine countdown */\n"
MODULUS = 281474976710597


def oracle():
    a, b = 1, 17
    for n in reversed(range(12_000_000)):
        a, b = (31 * a + n) % MODULUS, (31 * b + n) % MODULUS
    return f"{(3 * a + b) % MODULUS}\n".encode()


def capture(args):
    root, old, new = (
        path.resolve(strict=True) for path in (args.scratch, args.before, args.after)
    )
    require(root.is_dir() and not any(root.iterdir()), "fresh work directory required")
    clang = Path(shutil.which("clang") or "").absolute()
    require(clang.is_file(), "missing clang")
    fixture = HERE / "fixtures/parallel-fold-v1/plain.spx"
    original = fixture.read_bytes()
    require(original.count(b"4294967296") == 2, "fixture drift")
    source = original.replace(b"4294967296", str(MODULUS).encode())
    src = root / "wide.spx"
    src.write_bytes(source)
    tools = {"before": identity(old), "after": identity(new), "clang": identity(clang)}

    def run(*argv, timeout=60):
        proc = subprocess.run(
            argv,
            cwd=root,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=timeout,
        )
        require(
            proc.returncode == 0 and not proc.stderr,
            f"{argv[0]} failed: {proc.stderr[:700]!r}",
        )
        return proc.stdout

    checker = HERE.parents[1] / "scripts/graph_review/prove_fold.py"
    proof_args = [
        sys.executable,
        "-IB",
        checker,
        "--compiler",
        args.compiler,
        "--source",
        src,
        "--root",
        "folds.fold",
        "--scratch",
        root,
    ]
    receipt = root / "proof.json"
    proof_bytes = run(*proof_args)
    receipt.write_bytes(proof_bytes)
    require(
        run(*proof_args, "--verify", receipt) == proof_bytes, "proof replay mismatch"
    )
    proof = json.loads(proof_bytes)
    require(
        proof["status"] == "proved"
        and proof["input"]["source"] == "sha256:" + identity(src)["sha256"],
        "wrong input",
    )
    terms = proof["proof"]
    require(
        terms["count"] == "12000000"
        and terms["multiplier"] == "31"
        and terms["modulus"] == str(MODULUS),
        "wrong loop",
    )
    before, after = run(old, src.name), run(new, src.name)
    require(after.count(MARKER) == 1, "expected one shortcut")
    prefix, added = after.split(MARKER, 1)
    end = added.find(b"\n    }\n")
    require(end >= 0, "missing shortcut end")
    shortcut = added[:end]
    for key, local in [("scale", "bits"), ("offset", "sum")]:
        pattern = f"spx_affine_{local} = UINT64_C({terms[key]})".encode()
        require(shortcut.count(pattern) == 1, "coefficient mismatch")
    suffix = added[end + len(b"\n    }\n") :]
    require(prefix + suffix == before, "change outside shortcut")
    records, binaries = {}, []
    for name, unit in (("before", before), ("after", after)):
        path = root / (name + ".c")
        path.write_bytes(unit)
        binary = root / name
        run(clang, *flags(0)[:-3], path.name, "-o", binary.name)
        records[name] = dict(translation_unit=identity(path), binary=identity(binary))
        binaries.append(binary)
    guard, body = added.split(b") {\n", 1)
    require(guard.startswith(b"    if (spx_ctx->trace == NULL"), "missing guard")
    (root / "instrumented.c").write_bytes(
        prefix + MARKER + guard + b") {\n        ++hits;\n" + body
    )
    harness = HERE / "wide_fold.c"
    (root / "check.c").write_bytes(harness.read_bytes())
    run(clang, *flags(0)[:-3], "check.c", "-o", "check")
    require(run(root / "check") == b"", "unexpected probe output")
    expected = oracle()
    samples = []

    def sample(index, block):
        start = time.perf_counter_ns()
        output = run(binaries[index], timeout=15)
        elapsed = time.perf_counter_ns() - start
        require(output == expected, "wrong answer")
        samples.append(
            dict(
                arm=("before", "after")[index],
                block=block,
                ns=elapsed,
                stdout=output.decode(),
            )
        )

    for i in range(2):
        sample(i, "warmup")
    for block in range(6):
        for i in (0, 1) if block % 2 == 0 else (1, 0):
            sample(i, block)
    for i, name in enumerate(("before", "after")):
        require(
            records[name]["binary"] == identity(binaries[i])
            and records[name]["translation_unit"] == identity(root / (name + ".c")),
            "artifact drift",
        )
        records[name]["median_ns"] = statistics.median(
            x["ns"] for x in samples if x["arm"] == name and x["block"] != "warmup"
        )
    require(
        src.read_bytes() == source
        and fixture.read_bytes() == original
        and (root / "check.c").read_bytes() == harness.read_bytes()
        and tools
        == {"before": identity(old), "after": identity(new), "clang": identity(clang)},
        "input drift",
    )
    require(receipt.read_bytes() == proof_bytes, "receipt drift")
    return dict(
        platform=dict(
            arch=platform.machine(),
            system=platform.system(),
            clang=run(clang, "--version").decode().splitlines()[0],
        ),
        receipt=identity(receipt),
        proof=proof,
        runner=identity(Path(__file__)),
        schema="semaprax.wide-fold.native.v1",
        authority=False,
        tools=tools,
        source=identity(src),
        harness=identity(harness),
        expected=expected.decode(),
        clang_argv=flags(0)[:-3] + ["<unit.c>", "-o", "<output>"],
        arms=records,
        samples=samples,
        probe=dict(
            source=identity(root / "instrumented.c"), binary=identity(root / "check")
        ),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("before", "after", "scratch", "compiler"):
        parser.add_argument("--" + name, type=Path, required=True)
    try:
        print(
            json.dumps(
                capture(parser.parse_args()), sort_keys=True, separators=(",", ":")
            )
        )
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
