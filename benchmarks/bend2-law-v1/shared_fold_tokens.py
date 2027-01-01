"""Validate a native measurement and count complete source inputs."""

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
    sources = {name: name.removeprefix("old-") for name in names}
    schedule = [tuple(names[index] for index in order) for order in orders]
    validate_samples(report, fixtures, sources, pins, (names, *schedule), oracle)


def validate_packed(report, fixtures):
    import packed_reads as packed

    require(type(report) is dict, "invalid packed-read report")
    reduction = report.get("schema") == "semaprax.packed-reduction.native.v1"
    require(
        (
            (reduction and report.get("comparison") == "same-loads-guarded-sum")
            or (
                report.get("schema") == "semaprax.packed-reads.native.v1"
                and "comparison" not in report
            )
        )
        and report.get("authority") is False
        and report.get("bend_revision") == BEND
        and report.get("flags") == FLAGS
        and type(report.get("bend_threads")) is int
        and report["bend_threads"] == 1,
        "unexpected packed-read profile",
    )
    tools = report.get("tools")
    # The earlier runner predates --reduction. Its identity is valid only
    # for the exact canonical #3699 receipt, never for a new measurement.
    runner = identity(Path(packed.__file__))
    if not reduction:
        wire = (
            json.dumps(report, sort_keys=True, separators=(",", ":"), allow_nan=False)
            + "\n"
        ).encode()
        if (
            hashlib.sha256(wire).hexdigest()
            == "c44bb9d9041468398661ddc7573127fbd5b9d9e58d391b5bf2517295f6f49940"
        ):
            runner = {
                "sha256": "e415c75132d2e233e64a47e7218e2f38a6d17c7bc10439dc51f5a42ff141716e",
                "size": 6234,
            }
    require(
        type(tools) is dict
        and set(tools) == {"before", "emitter", "bun", "runner", "clang"}
        and all(valid_identity(value) for value in tools.values())
        and tools["before"] != tools["emitter"]
        and tools["runner"] == runner,
        "invalid packed-read tools",
    )
    validate_samples(
        report, fixtures, packed.ORIGINS, packed.PINS, packed.ORDERS, packed.expected
    )


def validate_delimiter(report, fixtures):
    import delimiter

    interval = (
        type(report) is dict
        and report.get("schema") == "semaprax.delimiter-interval.native.v1"
    )
    if interval:
        import delimiter_interval

    runner = delimiter_interval if interval else delimiter
    expected_tools = {"before", "emitter", "bun", "runner", "clang"}
    if interval:
        expected_tools.add("core")

    require(
        type(report) is dict
        and report.get("schema")
        in ("semaprax.delimiter.native.v1", "semaprax.delimiter-interval.native.v1")
        and report.get("authority") is False
        and report.get("bend_revision") == delimiter.BEND
        and report.get("bend_tree") == delimiter.TREE
        and report.get("flags") == FLAGS
        and type(report.get("bend_threads")) is int
        and report["bend_threads"] == 1,
        "unexpected delimiter profile",
    )
    tools = report.get("tools")
    require(
        type(tools) is dict
        and set(tools) == expected_tools
        and all(valid_identity(value) for value in tools.values())
        and tools["before"] != tools["emitter"]
        and tools["runner"] == identity(Path(runner.__file__)),
        "invalid delimiter tools",
    )
    validate_samples(
        report,
        fixtures,
        delimiter.ORIGINS,
        delimiter.PINS,
        delimiter.ORDERS,
        delimiter.expected,
    )
    if interval:
        arms = report["arms"]
        require(
            tools["core"] == identity(Path(delimiter.__file__))
            and all(
                arms[name]["translation_unit"] == unit
                for name, unit in delimiter_interval.UNITS.items()
            ),
            "invalid interval comparison",
        )


def validate_counts(report, fixtures):
    import scalar_count as counts

    require(
        type(report) is dict
        and report.get("schema") == "semaprax.scalar-count.native.v1"
        and report.get("authority") is False
        and report.get("bend_revision") == counts.BEND
        and report.get("bend_tree") == counts.TREE
        and report.get("flags") == FLAGS
        and type(report.get("bend_threads")) is int
        and report["bend_threads"] == 1,
        "unexpected count profile",
    )
    tools = report.get("tools")
    require(
        type(tools) is dict
        and set(tools) == {"before", "emitter", "runner", "helper", "bun", "clang"}
        and all(valid_identity(value) for value in tools.values())
        and tools["before"] != tools["emitter"]
        and tools["runner"] == identity(Path(counts.__file__))
        and tools["helper"] == identity(counts.HELPER),
        "invalid counting tools",
    )
    validate_samples(
        report, fixtures, counts.ORIGINS, counts.PINS, counts.ORDERS, counts.expected
    )
    # Bind this measurement to the actual emitted units for both
    # SEMAPRAX revisions and the pinned Bend source tree.
    units = {
        "after": {
            "sha256": "302657ff3b1197e0cfde151ba6bd8f83762769b59fdd73c03a6d13f598a08486",
            "size": 57854,
        },
        "before": {
            "sha256": "8c9d79772f31d2b2ad74a441de2c29d68cb71baedc9e3e1813586cf90ba9a4bd",
            "size": 57164,
        },
        "bend": {
            "sha256": "23bf8a76faa7c00664bc5033f8b6c484388eb9397a1a19519242b7931525254d",
            "size": 84487,
        },
    }
    require(
        all(
            report["arms"][name]["translation_unit"] == unit
            for name, unit in units.items()
        ),
        "count translation unit drift",
    )


def validate_runtime(report, fixtures):
    import runtime_fold as runtime

    require(
        type(report) is dict
        and report.get("schema") == "semaprax.runtime-fold.native.v1"
        and report.get("authority") is False
        and report.get("bend_revision") == BEND
        and report.get("flags") == FLAGS
        and type(report.get("bend_threads")) is int
        and report["bend_threads"] == 1,
        "unexpected runtime-fold profile",
    )
    tools = report.get("tools")
    require(
        type(tools) is dict
        and set(tools) == {"before", "emitter", "bun", "runner", "clang", "harness"}
        and all(valid_identity(value) for value in tools.values())
        and tools["before"] != tools["emitter"]
        and tools["runner"] == identity(Path(runtime.__file__))
        and tools["harness"] == identity(HERE / "runtime_fold.c"),
        "invalid runtime-fold tools",
    )
    probes = report.get("probes")
    require(
        type(probes) is dict
        and set(probes) == {"descending", "fixed"}
        and all(
            type(probe) is dict
            and set(probe) == {"binary", "unit"}
            and all(valid_identity(value) for value in probe.values())
            for probe in probes.values()
        )
        and probes["descending"]["unit"] != probes["fixed"]["unit"],
        "invalid runtime-fold probes",
    )
    validate_samples(
        report,
        fixtures,
        runtime.ORIGINS,
        runtime.PINS,
        runtime.ORDERS,
        runtime.expected,
    )


def validate_samples(report, fixtures, sources, pins, orders, oracle):
    names = tuple(sources)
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
            actual = identity(fixtures / sources[name])
        except OSError as error:
            raise ValueError("missing fixture") from error
        require(
            row["source"] == actual and actual["sha256"] == pins[sources[name]],
            "fixture drift",
        )
    samples = report.get("samples")
    sequence = [
        (block, name) for block, order in enumerate(orders, -1) for name in order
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
    if (
        type(report) is dict
        and report.get("schema") == "semaprax.scalar-count.native.v1"
    ):
        import scalar_count

        fixtures = scalar_count.FIXTURES
        validate_counts(report, fixtures)
        origins = scalar_count.ORIGINS
        schema = "semaprax.scalar-count.source-tokens.v1"
    elif type(report) is dict and report.get("schema") in (
        "semaprax.delimiter.native.v1",
        "semaprax.delimiter-interval.native.v1",
    ):
        import delimiter

        fixtures = delimiter.FIXTURES
        validate_delimiter(report, fixtures)
        origins = delimiter.ORIGINS
        schema = report["schema"].replace(".native.", ".source-tokens.")
    elif (
        type(report) is dict
        and report.get("schema") == "semaprax.runtime-fold.native.v1"
    ):
        import runtime_fold

        fixtures = runtime_fold.FIXTURES
        validate_runtime(report, fixtures)
        origins = runtime_fold.ORIGINS
        schema = "semaprax.runtime-fold.source-tokens.v1"
    elif type(report) is dict and report.get("schema") in (
        "semaprax.packed-reads.native.v1",
        "semaprax.packed-reduction.native.v1",
    ):
        import packed_reads

        fixtures = packed_reads.FIXTURES
        validate_packed(report, fixtures)
        origins = packed_reads.ORIGINS
        schema = report["schema"].replace(".native.", ".source-tokens.")
    else:
        fixtures = HERE / "fixtures/fixed-fold-v1" if fixed else FIXTURES
        validate(report, fixtures)
        origins = {name: name for name in ARMS}
        schema = (
            "semaprax.fixed-fold.source-tokens.v1"
            if fixed
            else "semaprax.shared-fold.source-tokens.v1"
        )
    encodings = {
        name: tiktoken.get_encoding(name) for name in ("cl100k_base", "o200k_base")
    }
    rows, snapshots = {}, {}
    for arm, name in origins.items():
        raw = (fixtures / name).read_bytes()
        require(
            fingerprint(raw) == report["arms"][arm]["source"], "counted source drift"
        )
        snapshots[name] = raw
        text = raw.decode("utf-8")
        rows[name] = dict(
            source=fingerprint(raw),
            tokens={
                key: len(enc.encode(text, disallowed_special=()))
                for key, enc in encodings.items()
            },
        )
    output = dict(
        schema=schema,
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
