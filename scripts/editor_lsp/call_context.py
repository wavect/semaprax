"""Read one group and answer a bounded batch of direct-call argument queries."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import module_context
import module_signatures
import modules
from positions import Index
from wire import compact, decode, require
from worker import Worker

MAX_QUERIES = 128
SCHEMA = "semaprax.call-context.v1"


def parse(raw):
    require(
        type(raw) is bytes and len(raw) <= module_context.INPUT_LIMIT, "input limit"
    )
    request = decode(raw)
    require(type(request) is dict and set(request) == {"modules", "queries"})
    sources, _ = module_context.parse(compact({"modules": request["modules"]}))
    queries = request["queries"]
    require(type(queries) is list and 1 <= len(queries) <= MAX_QUERIES)
    indexes = {}
    for pair in queries:
        require(type(pair) is list and len(pair) == 2)
        doc, offset = pair
        require(type(doc) is int and 0 <= doc < len(sources) and type(offset) is int)
        if doc not in indexes:
            indexes[doc] = Index(sources[doc], "utf-8")
        indexes[doc].position(offset)
    return sources, queries


def answer(raw, max_bytes, worker):
    require(type(max_bytes) is int and 0 < max_bytes <= module_context.LIMIT)
    sources, queries = parse(raw)
    report, diagnostics = worker.review(sources)
    require(
        isinstance(report, modules.Projection)
        and type(diagnostics) is list
        and not diagnostics,
        "group refused",
    )
    signatures, by_doc = module_signatures.inspect_calls(
        sources, report, dict.fromkeys(q[0] for q in queries)
    )
    providers = {row["id"]: row for row in report["functions"]}
    targets, calls, answers = [], [], []
    target_index, call_index = {}, {}
    for doc, offset in queries:
        found = module_signatures.locate(by_doc[doc], offset)
        require(found is not None, "no supported argument list")
        (row, opening, closing, arguments, _), active = found
        target = row["target"]
        if target not in target_index:
            provider = providers[target]
            params, result = signatures[target]
            target_index[target] = len(targets)
            targets.append(
                [
                    target,
                    provider["doc"],
                    provider["name_start"],
                    provider["name_end"],
                    params,
                    result,
                ]
            )
        key = (doc, row["start"])
        if key not in call_index:
            call_index[key] = len(calls)
            calls.append(
                [
                    doc,
                    row["start"],
                    row["end"],
                    row["name"],
                    opening,
                    closing,
                    arguments,
                    target_index[target],
                ]
            )
        answers.append([call_index[key], active])
    binding = module_context.digest(raw)
    response = compact([SCHEMA, binding, targets, calls, answers]) + b"\n"
    require(len(response) <= max_bytes, "response limit")
    return response


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--max-bytes", type=int, required=True)
    args = parser.parse_args()
    worker = None
    try:
        worker = Worker(args.compiler, args.scratch)
        worker.direct_only = True
        result = answer(
            sys.stdin.buffer.read(module_context.INPUT_LIMIT + 1),
            args.max_bytes,
            worker,
        )
        worker.close()
        worker = None
        sys.stdout.buffer.write(result)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        OSError,
        RecursionError,
        OverflowError,
        subprocess.SubprocessError,
    ) as exc:
        if worker is not None:
            worker.abort()
        print(f"Call context unavailable: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
