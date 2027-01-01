"""Prove a selected affine countdown over seeds in [0, modulus)."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fold_math
import fold_shape
import review


def tool_ids():
    paths = (
        Path(module.__file__).resolve()
        for module in (fold_math, fold_shape, review, sys.modules[__name__])
    )
    return {path.name: review._file_digest(path) for path in paths}


def generate(compiler, source, root):
    tools = tool_ids()
    data = review.read(source, review.MAX_SOURCE)
    raw, binary = review.compile_snapshot(compiler, data)
    graph = review.decode(raw)
    proof = fold_math.prove(*fold_shape.extract(graph, root))
    if (
        review.read(source, review.MAX_SOURCE) != data
        or review._file_digest(compiler) != binary
        or tool_ids() != tools
    ):
        raise ValueError("input or tool drift")
    return dict(
        schema="semaprax.affine-fold.v1",
        authority="none",
        status="proved",
        scope="selected-function-residue-seeds",
        runtime_limits_proved=False,
        root=root,
        formula="(scale * seed + offset) mod modulus",
        proof=proof,
        tools=tools,
        input=dict(
            source=review.digest(data),
            graph=review.digest(raw),
            revision=graph["revision"],
            compiler=binary,
        ),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("source", "compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--root", required=True, help="persistent function ID")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        if not args.scratch.is_absolute() or not args.scratch.is_dir():
            raise ValueError("absolute private scratch directory required")
        if not 0 < args.max_bytes <= review.MAX_REPORT:
            raise ValueError("invalid byte budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        raw = review.encode(generate(args.compiler, args.source, args.root))
        if args.verify and (
            prior != raw or review.read(args.verify, review.MAX_REPORT) != raw
        ):
            raise ValueError("stale receipt")
        if len(raw) > args.max_bytes:
            raise ValueError("response limit")
        sys.stdout.buffer.write(raw)
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Fold proof refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
