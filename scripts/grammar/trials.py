"""Append-only evidence for one paired decoding experiment.

The log detects drift and interrupted writes. It is not a signature.
"""

import hashlib
import json
import os
from pathlib import Path
import re


LOG = "attempts.jsonl"
KINDS = ("free", "grammar")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def filename(kind, index):
    return f"{kind}-{index}.spx"


def reserve(keep, indices):
    """Refuse collisions before any writes, even for the last constrained arm."""
    keep.mkdir(parents=True, exist_ok=True)
    names = [LOG, "decode.gbnf"]
    names.extend(filename(kind, i) for kind in KINDS for i in indices)
    if any(os.path.lexists(keep / name) for name in names):
        raise SystemExit("use a fresh KEEP_DIR to preserve earlier trials")
    return (keep / LOG).open("x", encoding="utf-8", newline="\n")


def append(log, row):
    print(json.dumps(row, ensure_ascii=False, sort_keys=True), file=log, flush=True)


def model_digest(model):
    with Path(model).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def header(keep, prompts, tokens, seconds, model_sha):
    return dict(schema="semaprax.decoding.v1", model_sha256=model_sha,
                grammar_sha256=digest((keep / "decode.gbnf").read_bytes()),
                tasks=[dict(index=i, seed=3009 + i, prompt=p) for i, p in prompts.items()],
                token_limit=tokens, timeout_seconds=seconds, temperature=0.7)


def attempt(kind, index, data, timed_out, elapsed_ns):
    return dict(kind=kind, index=index, output_sha256=digest(data),
                timed_out=timed_out, elapsed_ns=elapsed_ns)


def unique(items):
    result = {}
    for key, value in items:
        if key in result:
            raise ValueError(f"duplicate key {key}")
        result[key] = value
    return result


def same(row, expected):
    # JSON equality keeps true and 1 distinct.
    return json.dumps(row, sort_keys=True, allow_nan=False) == json.dumps(expected, sort_keys=True)


def replay(keep, prompts, tokens, seconds, legacy):
    """Verify both arms of the original request before scoring either one."""
    log = keep / LOG
    if legacy:
        if os.path.lexists(log):
            raise SystemExit("legacy replay cannot bypass an existing attempt log")
        print("legacy replay: no attempt log, provenance and timeouts unknown")
        return {}
    if not log.is_file():
        raise SystemExit("missing attempt log (use --legacy-replay only for pre-log captures)")
    try:
        lines = log.read_bytes().decode("utf-8").split("\n")
        if lines.pop() or len(lines) != 1 + 2 * len(prompts):
            raise ValueError("incomplete or unexpected attempt list")
        rows = [json.loads(line, object_pairs_hook=unique) for line in lines]
        model = rows[0]["model_sha256"]
        if not re.fullmatch("[a-f0-9]{64}", model) or not same(
            rows[0], header(keep, prompts, tokens, seconds, model)
        ):
            raise ValueError("request or grammar differs")
        records = {}
        for kind in KINDS:
            for index in prompts:
                row = rows[len(records) + 1]
                data = (keep / filename(kind, index)).read_bytes()
                timeout, elapsed = row["timed_out"], row["elapsed_ns"]
                if (type(timeout) is not bool or type(elapsed) is not int or elapsed < 0
                        or (timeout and data)
                        or not same(row, attempt(kind, index, data, timeout, elapsed))):
                    raise ValueError(f"invalid {kind} attempt {index}")
                records[kind, index] = row
        return records
    except (ValueError, KeyError, TypeError, OSError) as exc:
        raise SystemExit(f"cannot replay decoding evidence: {exc}") from exc
