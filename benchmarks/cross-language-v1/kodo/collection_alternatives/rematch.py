"""Fresh paired native runs for all matched single-observation programs."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare as alt  # noqa: E402
from collection_pairs import classify, encode, kodo_driver, observe, oracle, vectors  # noqa: E402
from matched_drivers import single_source  # noqa: E402
from verify import PIN, file_sha, require, sha  # noqa: E402


def read_receipt(path):
    limit = 4 * 1024 * 1024
    require(path.is_file() and not path.is_symlink(), "regular receipt required")
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    require(len(data) <= limit, "oversized receipt")
    return data


def check_sequence(task, cases, report, source):
    expected = []
    for args, row in zip(cases, report["observations"], strict=True):
        want = oracle(task, args)
        require(
            alt.identical(row["input"], list(args))
            and alt.identical(row["expected"], want),
            "alternative input or oracle drift",
        )
        for idx, (number, entry) in enumerate(zip(want, row["programs"], strict=True)):
            main = vectors.main_source(task, args, None if idx == 0 else idx - 1)
            digest = sha(vectors.source_for(source, main))
            native = entry["native"]
            require(
                entry["source_sha256"] == native["source_sha256"] == digest
                and entry["interpreter_stdout_sha256"]
                == native["stdout_sha256"]
                == sha(encode([number]))
                and alt.identical(native["build_status"], 0)
                and alt.identical(native["run_status"], 0)
                and alt.valid_hash(native["binary_sha256"]),
                "missing native/interpreter observation",
            )
        expected.extend(want)
    return expected


def run(args):
    tools = {
        k: getattr(args, k) for k in ("compiler", "kodoc", "runtime", "z3_library")
    }
    require(
        all(p.is_file() and p.is_absolute() for p in tools.values()),
        "absolute artifacts",
    )
    require(
        args.scratch.is_absolute()
        and args.scratch.is_dir()
        and args.kodo.is_absolute(),
        "absolute working paths",
    )
    tempfile.tempdir = str(args.scratch)
    files = {
        "comparison": args.comparison,
        "matched": alt.PARENT / "local-matched.json",
    }

    def bindings(snapshots):
        return {name: file_sha(p) for name, p in tools.items()} | {
            name: sha(data) for name, data in snapshots.items()
        }

    snapshots = {k: read_receipt(v) for k, v in files.items()}
    digests = bindings(snapshots)
    previous = alt.decode(snapshots["matched"])
    proof = alt.decode(snapshots["comparison"])
    counter = alt.TokenCounter()
    pins = [counter.identity(t) for t in alt.PINNED_TOKENIZERS]
    require(
        proof["schema"] == "semaprax.kodo-collection-alternatives.v1"
        and proof["upstream"] == PIN
        and proof["pairs_sha256"] == previous["pairs_sha256"]
        and all(pin["package_version"] == "0.12.0" for pin in pins)
        and proof["compiler_sha256"] == digests["compiler"]
        and proof["matched_sha256"] == digests["matched"]
        and proof["tokenizers"] == previous["tokenizers"] == pins
        and previous["schema"] == "semaprax.kodo-matched-driver-cost.v1",
        "wrong comparison",
    )
    variants = {t["case"]: t for t in proof["tasks"]}
    require(
        len(proof["tasks"]) == 2 and set(variants) == set(alt.EXTRA),
        "unexpected alternatives",
    )
    original = iter(previous["rows"])
    rows = []
    sequences = []
    for task, (slug, cases) in vectors.TASKS.items():
        _, ko, _, identity = alt.inputs(args.kodo, slug)
        path = (alt.HERE if task in variants else vectors.HERE) / (task + ".spx")
        source = path.read_bytes()
        if task in variants:
            report = variants[task]
            require(
                all(report[k] == v for k, v in identity.items())
                and report["candidate"] == alt.cost(counter, source),
                "alternative drift",
            )
            combined = [*cases, *alt.EXTRA[task]]
            expected = check_sequence(task, combined, report, source)
            output, program = observe(
                args, "kodo", kodo_driver(ko, task, combined), expected
            )
            require(output == expected, "incorrect Kodo sequence")
            sequences.append(
                dict(
                    task=task,
                    inputs=len(combined),
                    observations=len(output),
                    program=program,
                )
            )
        for index, arguments in enumerate(cases):
            observation = "length" if task in variants else "value"
            old = next(original, None)
            require(
                old is not None
                and old["task"] == task
                and old["observation"] == observation
                and alt.identical(old["index"], index),
                "case drift",
            )
            spx = vectors.source_for(source, vectors.main_source(task, arguments))
            other = single_source(ko, task, arguments)
            costs = dict(semaprax=alt.cost(counter, spx), kodo=alt.cost(counter, other))
            reference = (
                variants[task]["drivers"][index]["candidate"]
                if task in variants
                else old["semaprax"]
            )
            require(
                alt.identical(costs["semaprax"], reference)
                and alt.identical(costs["kodo"], old["kodo"]),
                "driver drift",
            )
            want = oracle(task, arguments)[:1]
            observed_ko, k = observe(args, "kodo", other, want)
            observed_spx, s = observe(args, "semaprax", spx, want)
            outcome = classify(task, arguments, want, observed_ko, observed_spx)
            require(
                k["source_sha256"] == costs["kodo"]["sha256"]
                and s["source_sha256"] == costs["semaprax"]["sha256"],
                "executed source drift",
            )
            rows.append(
                dict(
                    task=task,
                    index=index,
                    input=arguments,
                    expected=want[0],
                    observation=observation,
                    outcome=outcome,
                    kodo_value=observed_ko[0],
                    semaprax_value=observed_spx[0],
                    kodo_native=k,
                    semaprax_native=s,
                    **costs,
                )
            )
        require(path.read_bytes() == source, "source changed")
    require(
        len(rows) == 40
        and next(original, None) is None
        and digests == bindings({k: read_receipt(v) for k, v in files.items()}),
        "inventory or tool drift",
    )
    totals = {
        arm: {
            key: sum(row[arm][key] for row in rows)
            for key in ("bytes", *alt.PINNED_TOKENIZERS)
        }
        for arm in ("kodo", "semaprax")
    }
    return dict(
        schema="semaprax.kodo-collection-rematch.v1",
        upstream=PIN,
        bindings=digests,
        tokenizers=pins,
        sequences=sequences,
        rows=rows,
        totals=totals,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "kodo", "kodoc", "runtime", "z3-library", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument(
        "--comparison",
        type=Path,
        default=alt.HERE / "local.json",
        help="full alternative receipt from the current compiler",
    )
    print(json.dumps(run(parser.parse_args()), sort_keys=True, indent=2))
