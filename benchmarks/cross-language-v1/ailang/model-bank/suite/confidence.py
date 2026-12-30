"""Summarize supplied evaluation samples; this never calls a model or runs code.

Intervals are 95% Wilson score intervals over measured outcomes only. Refused,
unavailable and unmeasured repairs remain visible as not_run; they are not
silently treated as failed executions. Counts do not authenticate the input,
and repeated attempts need not be independent or representative.
"""

import hashlib
import json
import math
from pathlib import Path
import sys

INPUT_SCHEMA = "semaprax.model-confidence-input.v1"
REPORT_SCHEMA = "semaprax.model-confidence.v1"
MAX_INPUT = 8 * 1024 * 1024
MAX_REPORT = 16 * 1024 * 1024
MAX_SAMPLES = 65536
Z = 1.959963984540054


def _encode(value):
    return (
        json.dumps(
            value,
            ensure_ascii=False,
            sort_keys=True,
            separators=(",", ":"),
            allow_nan=False,
        )
        + "\n"
    ).encode("utf-8")


def _identifier(value):
    return (
        type(value) is str
        and 0 < len(value) <= 128
        and value.isascii()
        and all(c.isalnum() or c in "._-" for c in value)
    )


def _inventory(tasks, models):
    if (
        type(tasks) is not list
        or type(models) is not list
        or not 1 <= len(tasks) <= 256
        or not 1 <= len(models) <= 64
        or not all(_identifier(x) for x in tasks + models)
        or len(set(tasks)) != len(tasks)
        or len(set(models)) != len(models)
    ):
        raise ValueError("invalid task or model inventory")
    return sorted(tasks), sorted(models)


def inventory_digest(tasks, models):
    tasks, models = _inventory(tasks, models)
    payload = _encode({"models": models, "tasks": tasks})
    return (
        "sha256:"
        + hashlib.sha256(
            b"semaprax.model-confidence.inventory.v1\0" + payload
        ).hexdigest()
    )


def _wilson(passed, failed):
    count = passed + failed
    if count == 0:
        return None
    proportion = passed / count
    z2 = Z * Z
    denominator = 1 + z2 / count
    center = (proportion + z2 / (2 * count)) / denominator
    radius = (
        Z
        * math.sqrt(proportion * (1 - proportion) / count + z2 / (4 * count * count))
        / denominator
    )
    return {
        "lower": round(max(0.0, center - radius), 6),
        "upper": round(min(1.0, center + radius), 6),
    }


def score(data):
    if (
        type(data) is not dict
        or set(data) != {"schema", "tasks", "models", "inventory", "samples"}
        or data["schema"] != INPUT_SCHEMA
    ):
        raise ValueError("invalid input object")
    tasks, models = _inventory(data["tasks"], data["models"])
    digest = inventory_digest(tasks, models)
    if data["inventory"] != digest:
        raise ValueError("stale inventory")
    samples = data["samples"]
    if type(samples) is not list or len(samples) > MAX_SAMPLES:
        raise ValueError("invalid samples")
    rows = {}
    for task in tasks:
        for model in models:
            rows[(task, model)] = dict(
                task=task,
                model=model,
                attempted=0,
                answered=0,
                refused=0,
                unavailable=0,
                raw=dict(passed=0, failed=0),
                repaired=dict(passed=0, failed=0),
            )
    seen = set()
    for item in samples:
        if type(item) is not dict or set(item) != {
            "id",
            "task",
            "model",
            "status",
            "raw",
            "repaired",
        }:
            raise ValueError("invalid sample")
        identifier, task, model, status = (
            item[k] for k in ("id", "task", "model", "status")
        )
        if (
            not _identifier(identifier)
            or identifier in seen
            or not _identifier(task)
            or not _identifier(model)
            or (task, model) not in rows
        ):
            raise ValueError("duplicate or unknown sample")
        if (
            status not in ("answered", "refused", "unavailable")
            or type(status) is not str
        ):
            raise ValueError("invalid sample status")
        if status == "answered":
            if item["raw"] not in ("passed", "failed") or item["repaired"] not in (
                None,
                "passed",
                "failed",
            ):
                raise ValueError("invalid measured outcome")
        elif item["raw"] is not None or item["repaired"] is not None:
            raise ValueError("unavailable outcome must be null")
        seen.add(identifier)
        row = rows[(task, model)]
        row["attempted"] += 1
        row[status] += 1
        for key in ("raw", "repaired"):
            if item[key] is not None:
                row[key][item[key]] += 1
    for row in rows.values():
        for key in ("raw", "repaired"):
            measure = row[key]
            measure["not_run"] = (
                row["attempted"] - measure["passed"] - measure["failed"]
            )
            measure["interval"] = _wilson(measure["passed"], measure["failed"])

    def priority(task):
        group = [rows[(task, model)] for model in models]
        # Allocate the next generation on raw performance only. Repair policy
        # and missing repair measurements must not influence task selection.
        widths = []
        for row in group:
            interval = row["raw"]["interval"]
            if interval is not None:
                widths.append(
                    round((interval["upper"] - interval["lower"]) * 1_000_000)
                )
        return (len(widths), -sum(widths), sum(row["attempted"] for row in group), task)

    bound = {
        "schema": INPUT_SCHEMA,
        "tasks": tasks,
        "models": models,
        "inventory": digest,
        "samples": sorted(samples, key=lambda item: item["id"]),
    }
    input_digest = (
        "sha256:"
        + hashlib.sha256(
            b"semaprax.model-confidence.input.v1\0" + _encode(bound)
        ).hexdigest()
    )
    return dict(
        schema=REPORT_SCHEMA,
        inventory=digest,
        input=input_digest,
        rows=list(rows.values()),
        suggested_tasks=sorted(tasks, key=priority),
    )


def _decode(data):
    if len(data) > MAX_INPUT:
        raise ValueError("input exceeds limit")

    def pairs(items):
        result = {}
        for key, value in items:
            if key in result:
                raise ValueError("duplicate JSON key")
            result[key] = value
        return result

    try:
        return json.loads(
            data.decode("utf-8"),
            object_pairs_hook=pairs,
            parse_constant=lambda _: (_ for _ in ()).throw(
                ValueError("invalid number")
            ),
        )
    except (UnicodeError, json.JSONDecodeError, RecursionError) as error:
        raise ValueError("invalid JSON") from error


def archived_suite(wire):
    """Project the eight published attempts, keeping the raw failures."""
    if (
        hashlib.sha256(wire).hexdigest()
        != "ebd10bcd711cc778b56c870e700f0249a14df150cd91e70688a80a00afb5f0ea"
    ):
        raise ValueError("unrecognized historical suite")
    suite = _decode(wire)
    tasks, models = sorted(suite["by_task"]), sorted(suite["by_model"])

    def outcome(stage):
        return "passed" if stage["public"] == stage["hidden"] == "passed" else "failed"

    samples = [
        dict(
            id=row["raw"]["source_sha256"],
            task=row["task"],
            model=row["model"],
            status=row["status"],
            raw=outcome(row["raw"]),
            repaired=outcome(row["formatter"]),
        )
        for row in suite["rows"]
    ]
    return dict(
        schema=INPUT_SCHEMA,
        tasks=tasks,
        models=models,
        inventory=inventory_digest(tasks, models),
        samples=samples,
    )


def main(argv):
    verify = None
    limit = MAX_REPORT
    seen = set()
    index = 0
    while index < len(argv):
        option = argv[index]
        if option == "--archived-suite" and option not in seen:
            seen.add(option)
            index += 1
            continue
        if (
            option not in ("--verify", "--max-bytes")
            or option in seen
            or index + 1 >= len(argv)
        ):
            raise ValueError(
                "usage: confidence.py [--archived-suite] [--verify FILE] [--max-bytes N]"
            )
        seen.add(option)
        value = argv[index + 1]
        if option == "--verify":
            if not value or value.startswith("-"):
                raise ValueError("invalid receipt path")
            verify = Path(value)
        else:
            if not value.isascii() or not value.isdecimal() or value.startswith("0"):
                raise ValueError("invalid byte limit")
            limit = int(value)
            if not 1 <= limit <= MAX_REPORT:
                raise ValueError("invalid byte limit")
        index += 2
    wire = sys.stdin.buffer.read(MAX_INPUT + 1)
    data = archived_suite(wire) if "--archived-suite" in seen else _decode(wire)
    report = _encode(score(data))
    if len(report) > limit:
        raise ValueError("report exceeds byte limit")
    if verify is not None:
        with verify.open("rb") as handle:
            prior = handle.read(MAX_REPORT + 1)
        if prior != report:
            raise ValueError("stale receipt")
    sys.stdout.buffer.write(report)


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (ValueError, OSError) as error:
        print(f"confidence: {error}", file=sys.stderr)
        sys.exit(2)
