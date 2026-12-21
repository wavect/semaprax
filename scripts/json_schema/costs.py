"""Account for one shared error table across independently sent JSONL batches."""

import re

UNITS = ("bytes", "o200k_base", "cl100k_base")
STREAMS = ("schema", "source", "setup", "compact", "expanded")


def validate(metrics):
    if not isinstance(metrics, dict):
        raise ValueError("expected measurements")
    for field in ("binding", "outputs"):
        digest = metrics.get(field)
        if not isinstance(digest, str) or not re.fullmatch(
            r"sha256:[0-9a-f]{64}", digest
        ):
            raise ValueError(field)
    cases = metrics.get("cases")
    codes = metrics.get("codes")
    if (
        type(cases) is not int
        or cases <= 0
        or not isinstance(codes, list)
        or len(codes) != cases
        or any(type(code) is not int or code < 0 for code in codes)
    ):
        raise ValueError("cases and codes")
    for stream in STREAMS:
        row = metrics.get(stream)
        if not isinstance(row, dict) or set(row) != set(UNITS):
            raise ValueError(stream)
        if (
            any(type(n) is not int or n <= 0 for n in row.values())
            or max(row.values()) > row["bytes"]
        ):
            raise ValueError(stream)
    # Each compact response is one decimal code and an LF.
    if metrics["compact"]["bytes"] != sum(len(str(i)) + 1 for i in codes):
        raise ValueError("compact bytes")


def compare(metrics):
    """Charge setup once for compact reports. Keep generation out of both totals."""
    validate(metrics)
    result = {}
    for unit in UNITS:
        schema, source, setup, compact, expanded = (metrics[k][unit] for k in STREAMS)
        saved = expanded - compact
        result[unit] = {
            "generation": {
                "schema": schema,
                "source": source,
                "total": schema + source,
            },
            "firstCheaperBatch": setup // saved + 1 if saved > 0 else None,
            "batches": {
                str(n): {
                    "compactWithSetup": setup + n * compact,
                    "expanded": n * expanded,
                }
                for n in (1, 2, 10)
            },
        }
    return result
