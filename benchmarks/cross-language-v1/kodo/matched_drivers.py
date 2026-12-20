"""Count whole native inputs for the same single observation on each side."""

import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from audit_pairs import decode, identical, valid_hash  # noqa: E402
from collection_pairs import (
    MARKER,
    encode,
    inputs,
    kodo_driver,
    observe,
    oracle,
    vectors,
)  # noqa: E402
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from verify import HERE, PIN, file_sha, require, sha  # noqa: E402


def single_source(ko, key, args):
    # Transform only the generated main. Match the names used in SEMAPRAX.
    body = kodo_driver(ko, key, [args]).split(MARKER)[1]
    body = body.replace(b"items_0_0", b"values").replace(b"items_0_1", b"other")
    if key in ("v019", "v020"):
        stop = b"        print_int(list_length(out_0))\n"
        require(body.count(stop) == 1, "missing output length")
        body = body.split(stop)[0] + stop + b"        return 0\n    }\n}\n"
        body = body.replace(b"out_0", b"sorted_values")
    return ko.split(MARKER)[0] + MARKER + body


def validate_vector(key, args, record, source):
    expected = oracle(key, args)
    require(
        identical(record["input"], list(args))
        and identical(record["expected"], expected)
        and identical(record["semaprax"], expected),
        "input or result drift",
    )
    require(len(record["programs"]) == len(expected), "missing observations")
    entry = record["programs"][0]
    require(
        entry["source_sha256"] == sha(source)
        and entry["stdout_sha256"] == sha(encode(expected[:1]))
        and type(entry["build_status"]) is int
        and entry["build_status"] == 0
        and type(entry["run_status"]) is int
        and entry["run_status"] == 0
        and valid_hash(entry["binary_sha256"]),
        "missing native observation",
    )
    return expected[:1]


def measure(args):
    raw = (HERE / "local-collection-pairs.json").read_bytes()
    receipt = decode(raw)
    tools = {
        k: getattr(args, k) for k in ("compiler", "kodoc", "runtime", "z3_library")
    }
    require(
        all(p.is_file() and p.is_absolute() for p in tools.values()),
        "absolute tools required",
    )

    def check():
        require(
            receipt["tools"] == {key: file_sha(path) for key, path in tools.items()},
            "tool drift",
        )
        require(
            raw == (HERE / "local-collection-pairs.json").read_bytes(), "receipt drift"
        )

    check()
    require(
        receipt["schema"] == "semaprax.kodo-native-collections.v1"
        and receipt["commit"] == PIN,
        "receipt identity",
    )
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins), "tokenizer version"
    )
    rows = []
    for (key, (task, cases)), record in zip(
        vectors.TASKS.items(), receipt["tasks"], strict=True
    ):
        _, ko, _, identity = inputs(args.kodo, task)
        path = vectors.HERE / (key + ".spx")
        fixture = path.read_bytes()
        require(
            all(record[k] == v for k, v in identity.items())
            and record["fixture_sha256"] == sha(fixture),
            "fixture drift",
        )
        for idx, (arguments, prior) in enumerate(
            zip(cases, record["vectors"], strict=True)
        ):
            spx = vectors.source_for(fixture, vectors.main_source(key, arguments))
            expected = validate_vector(key, arguments, prior, spx)
            other = single_source(ko, key, arguments)
            values, program = observe(args, "kodo", other, expected)
            require(
                identical(values, prior["kodo"][:1]),
                "Kodo changed under single-call driver",
            )
            require(
                values == expected
                or (
                    key == "v018"
                    and 0 <= values[0] < len(arguments[0])
                    and arguments[0][values[0]] == arguments[1]
                ),
                "wrong observed result",
            )
            rows.append(
                dict(
                    task=key,
                    index=idx,
                    observation="length" if key in ("v019", "v020") else "value",
                    kodo=cost(counter, other),
                    semaprax=cost(counter, spx),
                    kodo_binary=program["binary_sha256"],
                    kodo_stdout=program["stdout_sha256"],
                )
            )
        require(path.read_bytes() == fixture, "source drift")
    check()
    totals = {
        arm: {
            metric: sum(row[arm][metric] for row in rows)
            for metric in ("bytes", *PINNED_TOKENIZERS)
        }
        for arm in ("kodo", "semaprax")
    }
    return dict(
        schema="semaprax.kodo-matched-driver-cost.v1",
        pairs_sha256=sha(raw),
        tokenizers=pins,
        rows=rows,
        totals=totals,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "kodo", "kodoc", "runtime", "z3-library"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(measure(parser.parse_args()), sort_keys=True, indent=2))
