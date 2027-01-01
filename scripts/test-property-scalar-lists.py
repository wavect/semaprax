#!/usr/bin/env python3
"""Focused opt-in generated scalar-vector samples and interpreter replay."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument("--compiler", type=Path, required=True)
p.add_argument("--scratch", type=Path, required=True)
a = p.parse_args()
if (
    not a.compiler.is_absolute()
    or not a.scratch.is_absolute()
    or not a.scratch.is_dir()
):
    p.error("select an absolute compiler and existing scratch directory")

with tempfile.TemporaryDirectory(prefix="property-lists-", dir=a.scratch) as work:
    root = Path(work)
    source = root / "input.spx"
    for ty in ("i32", "u8", "usize", "char", "f32", "f64"):
        for mode in ("own", "borrow"):
            # Float control distinguishes negative zero from positive zero.
            if ty in ("f32", "f64"):
                zero = "0.0f32" if ty == "f32" else "0.0"
                one = "1.0f32" if ty == "f32" else "1.0"
                condition = f"vec_get<{ty}>(v, 0usize) == {zero} && {one} / vec_get<{ty}>(v, 0usize) < {zero}"
            else:
                edge = {
                    "i32": "2147483647i32",
                    "u8": "255u8",
                    "usize": "18446744073709551615usize",
                    "char": "'\\u{e000}'",
                }[ty]
                condition = f"vec_get<{ty}>(v, 0usize) == {edge}"
            header = (
                f'module test.lists;\n@id("test.probe") fn probe(v: {mode} Vec<{ty}>) -> i64\n'
                f"    requires vec_len<{ty}>(v) > 0usize\n"
                f"    requires {condition}\n    ensures result == 0\n{{ 1 }}\n"
            )
            source.write_text(header + '@id("app.main") fn main() -> i64 { 0 }\n')
            command = [
                str(a.compiler),
                "properties",
                str(source),
                "--max-cases",
                "32",
                "--seed",
                "7",
            ]
            first = subprocess.run(command, cwd=root, capture_output=True, timeout=120)
            assert first.returncode == 0, (ty, mode, first.stderr)
            second = subprocess.run(command, cwd=root, capture_output=True, timeout=120)
            assert first.stdout == second.stdout, (ty, mode, "nondeterministic report")
            report = json.loads(first.stdout)
            row = next(row for row in report["functions"] if row["name"] == "probe")
            assert row["outcome"] == "analyzed" and row["counterexample"], (
                ty,
                mode,
                row,
            )
            literal = row["counterexample"]["arguments"][0]["value"]
            if ty in ("f32", "f64"):
                assert "-0.0" in literal, (ty, mode, literal)
            print(ty, mode, literal, flush=True)
            replay = (
                header
                + f'@id("app.main") fn main() -> i64 {{ let values: Vec<{ty}> = {literal}; probe(values) }}\n'
            )
            source.write_text(replay)
            outcome = subprocess.run(
                [str(a.compiler), "interpret", str(source), "--function", "app.main"],
                cwd=root,
                capture_output=True,
                timeout=120,
            )
            assert outcome.stdout and outcome.returncode in (0, 1), (
                ty,
                mode,
                outcome.stderr,
            )
            envelope = json.loads(outcome.stdout)
            assert (
                envelope["payload"]["outcome"]["status"]["domain_id"]
                == "semaprax.contract.v1"
            ), (ty, mode, literal, envelope)
