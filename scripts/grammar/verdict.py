"""Read the single-file compiler verdicts used by the decoding experiment."""

import json
import re
import subprocess


def _unique(pairs):
    row = {}
    for key, value in pairs:
        if key in row:
            raise ValueError(f"duplicate JSON key {key!r}")
        row[key] = value
    return row


def _invalid_constant(value):
    raise ValueError(f"invalid JSON number {value}")


def _diagnostic(row):
    code = row.get("code")
    if not isinstance(code, str) or not re.fullmatch(r"SPX-[A-Z]+[0-9]{3}", code):
        raise ValueError("missing or malformed diagnostic code")
    if code.startswith("SPX-I") or code == "SPX-J102":
        raise ValueError(f"compiler could not access the input ({code})")
    if row.get("severity") not in ("warning", "error"):
        raise ValueError("missing or malformed diagnostic severity")
    return code if row["severity"] == "error" else None


def _format(row, status, path):
    if "code" in row or "severity" in row:
        if {"schema", "checked", "changes", "canonical", "status"}.intersection(row):
            raise ValueError("ambiguous formatter diagnostic")
        code = _diagnostic(row)
        if status != 1 or code is None:
            raise ValueError("formatter diagnostic disagrees with status")
        return code

    # Formatting drift exits with 1 too. Never search the replacement for errors.
    changes = row.get("changes")
    if (row.get("schema") != "semaprax.fmt-check.v1" or "status" in row
            or type(row.get("checked")) is not int or row["checked"] != 1
            or row.get("canonical") is not (status == 0)
            or not isinstance(changes, list) or len(changes) != status):
        raise ValueError("expected a single-file fmt-check verdict consistent with status")
    if changes and (not isinstance(changes[0], dict) or changes[0].get("path") != path):
        raise ValueError("formatter change does not identify the requested file")
    return None


def _check(rows, status, path):
    # Warnings can precede the verified row or accompany errors.
    if status == 0:
        last = rows.pop()
        if (last.get("status") != "verified" or last.get("path") != path
                or "code" in last or "severity" in last):
            raise ValueError("missing verified verdict for the requested file")
    first = None
    for row in rows:
        if "status" in row:
            raise ValueError("unexpected additional check verdict")
        code = _diagnostic(row)
        if code and first is None:
            first = code
    if (first is None) != (status == 0):
        raise ValueError("check diagnostics disagree with status")
    return first


def refusal(compiler, command):
    """Return the first refusal code, or None for a confirmed success."""
    args = list(command)
    if len(args) == 2 and args[0] == "check":
        args.append("--json")
    elif len(args) != 4 or args[0] != "fmt" or args[2:] != ["--check", "--json"]:
        raise ValueError("expected a single-file check or fmt --check --json")
    run = subprocess.run([compiler, *args], capture_output=True, text=True, timeout=60)
    try:
        if run.returncode not in (0, 1) or run.stderr:
            raise ValueError(f"unexpected compiler exit or stderr {run.stderr[:300]!r}")
        lines = run.stdout.removesuffix("\n").split("\n")
        rows = [json.loads(line, object_pairs_hook=_unique, parse_constant=_invalid_constant)
                for line in lines]
        if not all(isinstance(row, dict) for row in rows):
            raise ValueError("expected compiler JSON objects")
        if args[0] == "fmt":
            if len(rows) != 1:
                raise ValueError("expected one formatter verdict")
            return _format(rows[0], run.returncode, str(args[1]))
        return _check(rows, run.returncode, str(args[1]))
    except ValueError as exc:
        raise RuntimeError(f"{args[0]} {args[1]} exited {run.returncode}: {exc}") from exc
