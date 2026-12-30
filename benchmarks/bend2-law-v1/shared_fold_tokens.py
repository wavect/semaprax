"""Validate a shared-fold measurement and count complete source inputs."""

import argparse
import hashlib
import importlib.metadata
import json
from pathlib import Path
import re
import statistics
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from parallel_fold import ARMS, ORDER, identity, require, BEND
from shared_fold import FLAGS, PINS, expected

HERE = Path(__file__).resolve().parent
FIXTURES = HERE / "fixtures/shared-fold-v1"


def valid_identity(value):
    return (
        type(value) is dict
        and set(value) == {"sha256", "size"}
        and type(value["sha256"]) is str
        and re.fullmatch(r"[0-9a-f]{64}", value["sha256"]) is not None
        and type(value["size"]) is int
        and value["size"] > 0
    )


def validate(report, fixtures):
    require(isinstance(fixtures, Path) and fixtures.is_dir(), "missing fixtures")
    require(type(report) is dict, "invalid receipt")
    names, orders, pins, oracle = ARMS, (*ORDER, *ORDER), PINS, expected
    tool_keys = {"clang", "bun", "emitter", "compiler", "runner"}
    fixed = report.get("schema") == "semaprax.fixed-fold.native.v1"
    if fixed:
        import fixed_fold

        names = (*ARMS, "old-plain.spx", "old-pair.spx")
        orders = [tuple((i + j) % 6 for j in (0, 1, 5, 2, 4, 3)) for i in range(6)]
        pins, oracle = fixed_fold.PINS, fixed_fold.expected
        tool_keys.update(("before", "fixed"))
        probe = report.get("probe")
        require(
            type(probe) is dict
            and set(probe) == {"harness", "source", "binary"}
            and all(valid_identity(i) for i in probe.values()),
            "invalid probe",
        )
    else:
        require(
            report.get("schema") == "semaprax.shared-fold.native.v1", "invalid receipt"
        )
    require(
        report.get("authority") is False and report.get("bend_revision") == BEND,
        "invalid authority or revision",
    )
    require(
        report.get("flags") == FLAGS
        and type(report.get("bend_threads")) is int
        and report["bend_threads"] == 2,
        "unexpected profile",
    )
    tools = report.get("tools")
    require(
        type(tools) is dict
        and set(tools) == tool_keys
        and all(valid_identity(value) for value in tools.values()),
        "invalid tools",
    )
    proofs = report.get("proofs")
    require(
        type(proofs) is dict and set(proofs) == {"plain.spx", "pair.spx"},
        "missing proof",
    )
    for name, proof in proofs.items():
        require(
            type(proof) is dict
            and proof.get("schema") == "semaprax.affine-fold.v1"
            and proof.get("status") == "proved"
            and proof.get("root") == "folds.fold"
            and proof.get("authority") == "none",
            "wrong proof scope",
        )
        terms = proof.get("proof")
        require(type(terms) is dict, "missing proof terms")
        if fixed:
            require(
                terms.get("increment") == "17"
                and terms.get("count") == "12000000"
                and terms.get("modulus") == "8796093022151"
                and terms.get("multiplier") == "31"
                and terms.get("scale") == "3195552188529"
                and terms.get("offset") == "2983625309786",
                "unexpected fixed coefficients",
            )
        else:
            require("increment" not in terms, "unexpected increment")
        inputs = proof.get("input")
        require(
            type(inputs) is dict
            and inputs.get("source") == "sha256:" + pins[name]
            and inputs.get("compiler") == "sha256:" + tools["compiler"]["sha256"],
            "wrong proof binding",
        )
    require(
        type(proofs["plain.spx"].get("proof")) is dict
        and proofs["plain.spx"]["proof"] == proofs["pair.spx"].get("proof"),
        "worker proof mismatch",
    )
    answer = report.get("answer")
    require(
        type(answer) is str
        and re.fullmatch(r"[0-9]+\n", answer) is not None
        and answer == oracle(),
        "invalid answer",
    )
    arms = report.get("arms")
    require(type(arms) is dict and set(arms) == set(names), "invalid arms")
    for name in names:
        row = arms[name]
        require(type(row) is dict, "invalid arm")
        for key in ("source", "translation_unit", "binary"):
            require(valid_identity(row.get(key)), "invalid identity")
        try:
            actual = identity(fixtures / name.removeprefix("old-"))
        except OSError as error:
            raise ValueError("missing fixture") from error
        require(
            row["source"] == actual
            and actual["sha256"] == pins[name.removeprefix("old-")],
            "fixture drift",
        )
    samples = report.get("samples")
    sequence = [
        (block, names[index])
        for block, order in enumerate([range(len(names)), *orders], -1)
        for index in order
    ]
    require(type(samples) is list and len(samples) == len(sequence), "invalid samples")
    for row, (block, name) in zip(samples, sequence):
        require(
            type(row) is dict and set(row) == {"arm", "block", "elapsed_ns", "stdout"},
            "invalid sample",
        )
        require(
            type(row["block"]) is int and row["block"] == block and row["arm"] == name,
            "sample order",
        )
        require(
            type(row["elapsed_ns"]) is int
            and row["elapsed_ns"] > 0
            and row["stdout"] == answer,
            "invalid observation",
        )
    for name in names:
        times = [
            row["elapsed_ns"]
            for row in samples
            if row["arm"] == name and row["block"] >= 0
        ]
        median = arms[name].get("median_ns")
        require(
            type(median) in (int, float) and median == statistics.median(times),
            "median mismatch",
        )


def fingerprint(raw):
    return {"size": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def render(receipt):
    import tiktoken

    require(
        importlib.metadata.version("tiktoken") == "0.12.0", "tiktoken version mismatch"
    )
    wire = receipt.read_bytes()
    report = json.loads(wire)
    canonical = json.dumps(
        report, sort_keys=True, separators=(",", ":"), allow_nan=False
    )
    require(wire == (canonical + "\n").encode(), "noncanonical native receipt")
    fixed = (
        type(report) is dict and report.get("schema") == "semaprax.fixed-fold.native.v1"
    )
    fixtures = HERE / "fixtures/fixed-fold-v1" if fixed else FIXTURES
    validate(report, fixtures)
    encodings = {
        name: tiktoken.get_encoding(name) for name in ("cl100k_base", "o200k_base")
    }
    rows, snapshots = {}, {}
    for name in ARMS:
        raw = snapshots[name] = (fixtures / name).read_bytes()
        require(
            fingerprint(raw) == report["arms"][name]["source"], "counted source drift"
        )
        text = raw.decode("utf-8")
        rows[name] = dict(
            source=fingerprint(raw),
            tokens={
                key: len(enc.encode(text, disallowed_special=()))
                for key, enc in encodings.items()
            },
        )
    output = dict(
        schema="semaprax.fixed-fold.source-tokens.v1"
        if fixed
        else "semaprax.shared-fold.source-tokens.v1",
        authority=False,
        receipt=fingerprint(wire),
        tiktoken="0.12.0",
        arms=rows,
    )
    require(
        receipt.read_bytes() == wire
        and all(
            (fixtures / name).read_bytes() == data for name, data in snapshots.items()
        ),
        "input drift",
    )
    return (
        json.dumps(output, sort_keys=True, separators=(",", ":"), allow_nan=False)
        + "\n"
    ).encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--receipt", type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        wire = render(args.receipt)
        if args.verify:
            require(args.verify.read_bytes() == wire, "receipt mismatch")
        sys.stdout.buffer.write(wire)
        return 0
    except (OSError, ValueError, ImportError, OverflowError, RecursionError) as error:
        print(f"Shared-fold token recount refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
