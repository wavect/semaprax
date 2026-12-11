#!/usr/bin/env python3
"""Benchmark compact graph projections against full canonical graph output.

This is measurement tooling only. It invokes an explicitly selected Semaprax
CLI, replays each emitted wire document, and records byte/token measurements;
it does not authorize, publish, or make billing decisions. Token counts come
only from locally cached ``tiktoken`` encodings and are reported as evidence.
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import subprocess
import sys
import tempfile
from token_measurement import sha256, tokenize_all

MAX_OUTPUT = 64 * 1024 * 1024
CASES = (
    "examples/banking_ledger.spx",
    "examples/http_app_routing.spx",
    "examples/calculator-project/semaprax.toml",
    "examples/frame-payload-project/semaprax.toml",
)
TASK_CONTEXT_CASES = {
    "examples/banking_ledger.spx": "ledger.apply",
    "examples/http_app_routing.spx": "app.main",
}

def run_bounded(command: list[str], cwd: pathlib.Path, timeout: float) -> bytes:
    with tempfile.TemporaryFile() as output:
        try:
            process = subprocess.Popen(command, cwd=cwd, stdout=output, stderr=subprocess.PIPE)
        except OSError as error:
            raise RuntimeError(f"failed to start CLI: {error}") from error
        try:
            _, stderr = process.communicate(timeout=timeout)
        except subprocess.TimeoutExpired as error:
            process.kill()
            process.communicate()
            raise RuntimeError(f"CLI timed out after {timeout:g}s: {' '.join(command)}") from error
        if process.returncode != 0:
            detail = stderr.decode("utf-8", "replace")[:4096]
            raise RuntimeError(f"CLI failed ({process.returncode}): {detail}")
        output.seek(0, os.SEEK_END)
        size = output.tell()
        if size > MAX_OUTPUT:
            raise RuntimeError(f"CLI output exceeded {MAX_OUTPUT} bytes")
        output.seek(0)
        return output.read()


def byte_summary(data: bytes) -> dict:
    return {"sha256": sha256(data), "bytes": len(data)}


def measure_projection(
    cli: pathlib.Path,
    root: pathlib.Path,
    relative: str,
    timeout: float,
    *,
    stable_id: str | None = None,
) -> dict:
    case = str(root / relative)
    if stable_id is None:
        producer = [str(cli), "compact", "graph", case]
        mismatch = f"wire replays disagree for {relative}"
    else:
        producer = [str(cli), "compact", "task-context", case, stable_id]
        mismatch = f"task-context wire replays disagree for {relative} ({stable_id})"

    projections = []
    payloads = {}
    full = None
    with tempfile.TemporaryDirectory(prefix="semaprax-compact-") as directory:
        wire_path = pathlib.Path(directory) / "projection.wire"
        for encoding in ("text", "binary", "model-text"):
            command = [*producer, "--encoding", encoding]
            encoded = run_bounded(command, root, timeout)
            wire_path.write_bytes(encoded)
            replay = run_bounded([*command, "--replay", str(wire_path)], root, timeout)
            if full is not None and full != replay:
                raise RuntimeError(mismatch)
            full = replay
            projections.append({
                "encoding": encoding,
                "compact": byte_summary(encoded),
                "replay": byte_summary(replay),
            })
            if encoding != "binary":
                payloads["compact_" + encoding.replace("-", "_")] = encoded

    if stable_id is None:
        ordinary = run_bounded([str(cli), "graph", case], root, timeout)
        # The ordinary graph CLI may add one display LF.
        if ordinary != full and ordinary != full + b"\n":
            raise RuntimeError(f"compact replay differs from ordinary graph for {relative}")

    payloads["full"] = full
    tokenizers = tokenize_all(payloads)
    for tokenizer in tokenizers.values():
        counts = tokenizer["tokens"]
        tokenizer["token_ratios"] = {
            label: count / counts["full"] if counts["full"] else None
            for label, count in counts.items()
            if label != "full"
        }
    return {"full": byte_summary(full), "projections": projections, "tokenizers": tokenizers}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", required=True, type=pathlib.Path, help="explicit Semaprax CLI executable")
    parser.add_argument("--root", required=True, type=pathlib.Path, help="repository root containing benchmark cases")
    parser.add_argument("--output", required=True, type=pathlib.Path, help="result JSON path")
    parser.add_argument("--timeout", type=float, default=30.0, help="per CLI subprocess timeout in seconds")
    args = parser.parse_args()
    cli = args.semaprax.resolve()
    root = args.root.resolve()
    if not cli.is_file() or not os.access(cli, os.X_OK):
        parser.error(f"--semaprax is not an executable file: {cli}")
    if not root.is_dir():
        parser.error(f"--root is not a directory: {root}")
    rows = []
    for relative in CASES:
        case = root / relative
        if not case.is_file():
            raise RuntimeError(f"benchmark case is missing: {case}")
        row = {"case": relative, **measure_projection(cli, root, relative, args.timeout)}
        if relative in TASK_CONTEXT_CASES:
            stable_id = TASK_CONTEXT_CASES[relative]
            row["task_context"] = {
                "stable_id": stable_id,
                **measure_projection(cli, root, relative, args.timeout, stable_id=stable_id),
            }
        rows.append(row)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps({"schema": "semaprax.compact-projection-benchmark.v1", "cases": rows}, sort_keys=True, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except RuntimeError as error:
        print(f"benchmark error: {error}", file=sys.stderr)
        raise SystemExit(2)
