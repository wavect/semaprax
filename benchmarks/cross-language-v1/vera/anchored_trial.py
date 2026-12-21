"""Replay sparse edits on the Vera comparison's eight-function SPX module."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import incremental_trial as fixture  # noqa: E402
import multi_edit  # noqa: E402
import preview_session  # noqa: E402

review = fixture.review
require = fixture.require
counter_tools = fixture.m.k


def alternatives(base):
    left = base.replace(b"    x\n", b"    x + 0\n", 1)
    head, sep, tail = left.rpartition(b"    x\n")
    require(sep, "missing last score")
    aligned = head + b"    x + 0\n" + tail
    lead = "// Δ — recheck score0\n".encode()
    return {
        "one": left,
        "aligned": aligned,
        "insert": lead + aligned,
        "refuted": lead + head + b"    0\n" + tail,
        "delete": aligned.replace(b"    requires true\n", b"", 1),
    }


def run(compiler, root):
    k = counter_tools
    counter = k.TokenCounter()
    tools = [
        compiler,
        Path(__file__).resolve(),
        Path(fixture.__file__),
        Path(k.__file__),
        Path(multi_edit.__file__),
        Path(fixture.edit_packet.__file__),
        Path(preview_session.__file__),
    ]

    def pins():
        return {f.name: fixture.m.file_hash(f) for f in tools}

    identities = pins()
    base = fixture.sources("semaprax")["unchanged"]
    path = root / "original.spx"
    path.write_bytes(base)
    warm = preview_session.Session(compiler, path, "body", root)
    batch = preview_session.Session(compiler, path, "body", root, incremental=True)
    records = {}
    requests = []
    expected = []
    for version, (name, source) in enumerate(alternatives(base).items(), 1):
        after = root / f"{name}.spx"
        after.write_bytes(source)
        legacy = multi_edit.pack(base, source)
        packet = multi_edit.pack(base, source, anchored=True)
        for wire in (legacy, packet):
            require(multi_edit.restore(base, wire) == source, "candidate drift")
        schema = json.loads(packet)[0]
        require(
            schema
            == {"one": fixture.edit_packet.SCHEMA, "aligned": multi_edit.SCHEMA}.get(
                name, multi_edit.ANCHORED
            ),
            f"unexpected encoding {name} {schema}",
        )
        cold = fixture.preview_edit.generate(compiler, path, after, "body")
        status = cold["status"]
        require(
            status == {"refuted": "refuted", "delete": "review"}.get(name, "clear"),
            f"unexpected decision {name} {status}",
        )
        result = fixture.preview_edit.EXIT[status], review.encode(cold)
        require(warm.preview(packet, version) == result, f"{name} warm drift")
        requests.append((packet, version))
        expected.append(result)
        records[name] = dict(
            schema=schema,
            status=status,
            proof=cold["after"]["status"],
            relation=cold["contracts"]["status"],
            delta=cold["delta"]["counts"],
            receipt=review.digest(result[1]),
            source=k.cost(counter, source),
            legacy=k.cost(counter, legacy),
            anchored=k.cost(counter, packet),
        )
        require(after.read_bytes() == source, "candidate changed")
    require(
        batch.preview_batch(requests, graph_batch=True) == expected, "graph batch drift"
    )
    require(base == path.read_bytes() and pins() == identities, "input drift")
    totals = {
        key: {
            metric: sum(row[key][metric] for row in records.values())
            for metric in ("bytes", *k.PINNED_TOKENIZERS)
        }
        for key in ("legacy", "anchored")
    }
    return review.encode(
        dict(
            schema="semaprax.sparse-edit-trial.v1",
            inputs=identities,
            baseline=k.cost(counter, base),
            tokenizers=[counter.identity(t) for t in k.PINNED_TOKENIZERS],
            cases=records,
            totals=totals,
        )
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        require(
            args.compiler.is_absolute()
            and args.compiler.is_file()
            and args.scratch.is_absolute()
            and args.scratch.is_dir(),
            "absolute compiler and scratch required",
        )
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        with tempfile.TemporaryDirectory(dir=args.scratch) as root:
            data = run(args.compiler, Path(root))
        require(
            prior is None
            or prior == data == review.read(args.verify, review.MAX_REPORT),
            "stale receipt",
        )
        sys.stdout.buffer.write(data)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"trial refused: {error}", file=sys.stderr)
        raise SystemExit(2)
