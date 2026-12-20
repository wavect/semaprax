"""Reconstruct all 80 drivers and independently check stored paired observations."""

import argparse
from collections import Counter
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import matched as scalar  # noqa: E402
from audit_pairs import decode, identical, valid_hash  # noqa: E402
from collection_pairs import classify, encode, inputs, kodo_driver, oracle, vectors  # noqa: E402
from matched_drivers import single_source  # noqa: E402
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from verify import PIN, file_sha, require, sha  # noqa: E402

sys.path.insert(0, str(HERE.parent / "collection_alternatives"))
import rematch  # noqa: E402


def check_program(program, source, values):
    require(
        valid_hash(program["binary_sha256"])
        and identical(
            program,
            dict(
                binary_sha256=program["binary_sha256"],
                build_status=0,
                run_status=0,
                source_sha256=sha(source),
                stdout_sha256=sha(encode(values)),
            ),
        ),
        "invalid execution binding",
    )


def check_pair(row, case, ko, spx, counter, collection=False):
    require(all(identical(row[k], v) for k, v in case.items()), "input or oracle drift")
    for arm, source in zip(scalar.ARMS, (ko, spx), strict=True):
        n = row[arm + "_value"]
        require(type(n) is int and -(2**63) <= n < 2**63, "invalid integer result")
        check_program(row[arm + "_native"], source, [n])
        require(identical(row[arm], cost(counter, source)), "source cost drift")
    want = case["expected"]
    observed = row["kodo_value"]
    require(row["semaprax_value"] == want, "wrong SEMAPRAX result")
    if collection:
        outcome = classify(case["task"], case["input"], [want], [observed], [want])
    else:
        require(
            row["interpreter_stdout_sha256"] == sha(encode([want])),
            "wrong interpreter observation",
        )
        outcome = "equal"
        if case["task"] == "v010":
            n = int(case["call"][6:-1])
            # Independently reproduce the upstream iteration count including
            # its special cases, so an arbitrary mismatch cannot pass.
            guess = n // 2
            if guess:
                for _ in range(10):
                    guess = (guess + n // guess) // 2
            else:
                guess = n
            require(observed == guess, "unexpected Kodo square root")
            if guess != want:
                outcome = "kodo_floor_mismatch"
        else:
            require(observed == want, "unexpected Kodo value")
    require(row["outcome"] == outcome, "outcome drift")


def check_collections(repo, report, proof, counter):
    variants = {t["case"]: t for t in proof["tasks"]}
    require(
        len(proof["tasks"]) == 2 and variants.keys() == rematch.alt.EXTRA.keys(),
        "wrong alternatives",
    )
    rows = iter(report["rows"])
    sequences = iter(report["sequences"])
    for task, (slug, cases) in vectors.TASKS.items():
        _, ko, _, identity = inputs(repo, slug)
        path = (rematch.alt.HERE if task in variants else vectors.HERE) / (
            task + ".spx"
        )
        source = path.read_bytes()
        if task in variants:
            variant = variants[task]
            require(
                identical(variant["candidate"], cost(counter, source))
                and all(variant[k] == v for k, v in identity.items()),
                "alternative drift",
            )
            combined = [*cases, *rematch.alt.EXTRA[task]]
            values = rematch.check_sequence(task, combined, variant, source)
            seq = next(sequences, None)
            require(
                seq is not None
                and seq["task"] == task
                and identical(seq["inputs"], len(combined))
                and identical(seq["observations"], len(values)),
                "wrong sequence",
            )
            check_program(seq["program"], kodo_driver(ko, task, combined), values)
        for index, args in enumerate(cases):
            row = next(rows, None)
            require(row is not None, "missing row")
            case = dict(
                task=task,
                index=index,
                input=list(args),
                expected=oracle(task, args)[0],
                observation="length" if task in variants else "value",
            )
            check_pair(
                row,
                case,
                single_source(ko, task, args),
                vectors.source_for(source, vectors.main_source(task, args)),
                counter,
                True,
            )
        require(path.read_bytes() == source, "source drift")
    require(
        next(rows, None) is None and next(sequences, None) is None, "extra evidence"
    )


def summarize(rows):
    costs = scalar.totals(rows)
    return dict(
        pairs=len(rows),
        outcomes=dict(Counter(r["outcome"] for r in rows)),
        source=costs,
    )


def generate(args):
    files = dict(
        scalar=args.scalar, collection=args.collection, comparison=args.comparison
    )
    wire = {k: rematch.read_receipt(path) for k, path in files.items()}
    digests = {k: sha(value) for k, value in wire.items()}
    a, b, c = (decode(value) for value in wire.values())
    tools = scalar.tools(args)
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(all(p["package_version"] == "0.12.0" for p in pins), "tokenizer version")
    require(
        a["schema"] == "semaprax.kodo-scalar-rematch.v1"
        and b["schema"] == "semaprax.kodo-collection-rematch.v1"
        and c["schema"] == "semaprax.kodo-collection-alternatives.v1"
        and all(
            r["upstream"] == PIN and identical(r["tokenizers"], pins) for r in (a, b, c)
        ),
        "incompatible evidence",
    )
    require(
        a["bindings"] == tools
        and c["compiler_sha256"] == tools["compiler"]
        and c["matched_sha256"] == file_sha(HERE.parent / "local-matched.json")
        and c["pairs_sha256"] == file_sha(HERE.parent / "local-collection-pairs.json")
        and b["bindings"]
        == dict(tools, comparison=digests["comparison"], matched=c["matched_sha256"]),
        "inconsistent tool or receipt identities",
    )
    for doc in (a, b):
        require(
            len(doc["rows"]) == 40
            and identical(doc["totals"], scalar.totals(doc["rows"])),
            "count or total drift",
        )
    for row, (case, ko, spx) in zip(a["rows"], scalar.fixtures(args.kodo), strict=True):
        check_pair(row, case, ko, spx, counter)
    check_collections(args.kodo, b, c, counter)
    rows = a["rows"] + b["rows"]
    tasks = {f"v{i:03}": summarize(rows[4 * i - 4 : 4 * i]) for i in range(1, 21)}
    require(
        tools == scalar.tools(args)
        and all(sha(rematch.read_receipt(p)) == digests[k] for k, p in files.items()),
        "input drift",
    )
    return dict(
        schema="semaprax.kodo-paired-tasks.v1",
        upstream=PIN,
        tools=tools,
        tokenizers=pins,
        receipts=digests,
        tasks=tasks,
        scalar=summarize(a["rows"]),
        collection=summarize(b["rows"]),
        all=summarize(rows),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in (
        "compiler",
        "kodo",
        "kodoc",
        "runtime",
        "z3-library",
        "scalar",
        "collection",
        "comparison",
    ):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(generate(parser.parse_args()), sort_keys=True, indent=2))
