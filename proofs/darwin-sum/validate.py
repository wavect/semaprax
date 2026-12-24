"""Build, prove and replay the pinned recursive-sum corpus on Darwin arm64."""

import argparse
from pathlib import Path
import platform
import struct
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "darwin-countdown"))
sys.path.insert(
    0, str(Path(__file__).resolve().parents[2] / "scripts/verification_audit")
)
import check
import macho
import prove_body
import regression
import review
from macho import require

HERE = Path(__file__).resolve().parent
SHARED = HERE.parent / "darwin-countdown"
SOURCE = "sha256:ad9bfbfd7b7e041780f9262c908c95191440251df6f4fabcc70b7fefe86295b8"
LEAN = "sha256:7447d6f56f77b4366cb8ad257b5a42b5e81a0edff6e97c2c2405f66348918a41"
CASES = (0, 1, 3, 64, 254, 255, 300)


def source(n):
    raw = review.read(HERE / "sum.spx", 4096)
    require(review.digest(raw) == SOURCE, "unexpected source")
    require(type(n) is int and n in CASES, "unsupported case")
    return raw.replace(b"sum(64)", f"sum({n})".encode())


def oracle(n):
    if n < 255:
        value = str(n * (n + 1) // 2)
        return dict(kind="returned", type="i64", value=value), (
            0,
            value.encode() + b"\n",
            b"",
        )
    return dict(kind="call_depth_exceeded"), (
        73,
        b"",
        b"SEMAPRAX runtime failure: call depth exceeded (256 frames)\n"
        b"  help: a direct self call in tail position has no frame limit in a scalar function without effects or `ensures`; otherwise use a `while` loop\n",
    )


def tools(args):
    ids = prove_body.tool_ids()
    require(ids["solver"]["package"] == "5.5.0.0", "Z3 wheel 5.5.0.0 required")
    ids["host"] = [platform.system(), platform.machine()]
    require(ids["host"] == ["Darwin", "arm64"], "Darwin arm64 required")
    for name in ("compiler", "clang", "lean"):
        ids[name] = regression.file_digest(getattr(args, name))
    ids["validation"] = {
        file.name: regression.file_digest(file)
        for file in (
            HERE / "sum.spx",
            HERE / "Sum.lean",
            HERE / "validate.py",
            HERE / "summation.py",
            Path(check.__file__),
            *(SHARED / f"{m}.py" for m in ("macho", "state", "decode", "machine")),
        )
    }
    require(
        ids["validation"]["Sum.lean"] == LEAN
        and ids["validation"]["sum.spx"] == SOURCE,
        "proof or template drift",
    )
    return ids


def theorem(lean, work):
    env = {"LC_ALL": "C", "TMPDIR": str(work), "PATH": "/usr/bin:/bin"}
    code, version, err = check.run_command([lean, "--version"], work, env=env)
    require(
        code == 0 and not err and version.startswith(b"Lean (version 4.34.0,"),
        "Lean 4.34.0 required",
    )
    code, out, err = check.run_command([lean, "-j1", HERE / "Sum.lean"], work, env=env)
    records = []
    for name in ("closed", "bounded", "exact_result", "entry"):
        axioms = (
            "propext, Classical.choice, Quot.sound"
            if name == "entry"
            else "propext, Quot.sound"
        )
        records.append(f"'SumProof.{name}' depends on axioms: [{axioms}]")
    require(
        code == 0 and not err and out.decode().splitlines() == records,
        "Lean proof or axiom inventory drift",
    )
    return dict(version=version.decode().strip(), inventory=records)


def build(args, work, data):
    (work / "bin").mkdir()
    (work / "bin/clang").symlink_to(args.clang)
    env = {"LC_ALL": "C", "TMPDIR": str(work), "PATH": f"{work}/bin:/usr/bin:/bin"}
    code, _, err = check.run_command(
        [args.compiler, "build", "probe.spx", "--target", "native", "-o", "app"],
        work,
        env=env,
    )
    app = work / "app"
    require(
        code == 0
        and not err
        and not app.is_symlink()
        and app.resolve().parent == work
        and (work / "probe.spx").read_bytes() == data,
        "native build refused",
    )
    return app, review.read(app, macho.MAX_FILE)


def case(args, work, n, compiler):
    import summation

    data = source(n)
    path = work / "probe.spx"
    path.write_bytes(data)
    # Check source identity, format stability and the compiler's checked graph.
    status, _, err = check.run_command([args.compiler, "fmt", "probe.spx"], work)
    require(
        not status and not err and path.read_bytes() == data, "fixture format drift"
    )
    info, nodes = prove_body.snapshot(args.compiler, data)
    require(
        info["compiler"] == compiler
        and set(nodes) == {"lib.down", "app.main"}
        and nodes["lib.down"]["name"] == "sum",
        "unexpected graph",
    )
    observed = regression.evaluate(
        args.compiler, work, data, info, nodes["app.main"], []
    )
    expected, wire = oracle(n)
    require(observed["outcome"] == expected, "interpreter disagreement")
    app, raw = build(args, work, data)
    linked = None
    if n:
        image = macho.parse(raw)
        linked = summation.verify(image, n)
        require(linked["exit"] == wire[0], "symbolic exit disagreement")
        start = linked["helper"]
        linked["helper_sha256"] = review.digest(
            b"".join(struct.pack("<I", image.word(start + k)) for k in range(0, 512, 4))
        )
    require(review.read(app, macho.MAX_FILE) == raw, "linked image changed")
    result = check.run_command([app], work)
    require(result == wire, "native disagreement")
    require(
        review.read(app, macho.MAX_FILE) == raw and path.read_bytes() == data,
        "subject drift",
    )
    return dict(
        n=n,
        interpreter=observed,
        image=review.digest(raw),
        linked=linked,
        exit=result[0],
        stdout=result[1].decode(),
        stderr=result[2].decode(),
    )


def generate(args):
    ids = tools(args)
    rows = []
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        lean = theorem(args.lean, Path(root))
        for n in CASES:
            with tempfile.TemporaryDirectory(dir=root) as work:
                rows.append(case(args, Path(work), n, ids["compiler"]))
    require(tools(args) == ids, "tools changed")
    return dict(
        schema="semaprax.darwin-sum.v1",
        authority="none",
        whole_backend_proved=False,
        assumptions=[
            "trusted-tools-and-inputs",
            "modeled-A64-and-ABI",
            "aligned-disjoint-live-storage",
            "adequate-stack-and-stable-canary",
            "nonnegative-helper-argument",
            "successful-status-push-and-imported-calls",
            "ordinary-loader-and-IO",
            "zero-execution-only",
        ],
        tools=ids,
        lean=lean,
        cases=rows,
    )


def replay(report, prior):
    data = review.encode(report)
    require(prior is None or prior == data, "receipt drift")
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "clang", "lean", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute()
            and args.scratch.is_dir()
            and not args.scratch.is_symlink(),
            "absolute private scratch required",
        )
        args.scratch = args.scratch.resolve()
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        sys.stdout.buffer.write(replay(generate(args), prior))
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Sum validation refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
