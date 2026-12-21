"""Run pinned proposed AILANG schema code against the shared corpus."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import runpy

CORPUS = runpy.run_path(str(Path(__file__).resolve().parent / "corpus.py"))
CASES, EXPECTED = CORPUS["CASES"], CORPUS["EXPECTED"]

ROOT = Path(__file__).resolve().parent
BINARY = "69e52462743ebd117a0b888f3b543dc7c8519d1d8c7fcaee40f29cb8c4314992"
MODULE = "069cf24e870db37661eb672fda118632160341aae3f0c320d91a1d2c5feb8719"
REVISION = "22c45efcdbdff4cb3ee51bead642a512d666624b"
SANDBOX = ROOT.parent / "integers" / "run.sb"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def literal(data):
    return json.dumps(data.decode("utf-8"), ensure_ascii=True)


def source(upstream, repeat, cases=CASES):
    marker = "module std/jsonschema\n"
    if upstream.count(marker) != 1:
        raise ValueError("module declaration drift")
    # Only the declaration changes in the copied upstream code; extra import and
    # driver are inserted around it in the scratch source.
    upstream = upstream.replace(marker, "module probe\nimport std/json (decode)\n", 1)
    calls = ",\n".join(
        "    observe(s, " + literal(document) + ")" for _, _, document, _ in cases
    )
    return (
        upstream
        + """

pure func observe(s: Schema, raw: string) -> string =
  match decode(raw) {
    Err(_) => "decode-error",
    Ok(value) => match validateCompiled(s, value) {
      Ok(_) => "valid",
      Err(errors) => "invalid:${join(",", map(\\e. "${e.path}=${e.keyword}", errors))}"
    }
  }

export pure func main() -> string =
  match decode("""
        + literal(cases[0][1])
        + """) {
    Err(_) => "schema-decode-error",
    Ok(root) => match compile(root) {
      Err(_) => "schema-compile-error",
      Ok(s) => let observations = join("|", map(\\i. join("|", [
"""
        + calls
        + """
      ]), range(0, """
        + str(repeat)
        + """))) in
      let refusal = match decode("{\\"unknownKeyword\\":true}") {
        Err(_) => "refusal-decode-error",
        Ok(bad) => match compile(bad) {
          Ok(_) => "refusal-accepted",
          Err(_) => "refused"
        }
      } in "${observations}|${refusal}"
    }
  }
"""
    )


def main(cases=CASES, expected_rows=EXPECTED, make_source=source, *, multiple=False):
    p = argparse.ArgumentParser()
    p.add_argument("--ailang", type=Path, required=True)
    p.add_argument("--module", type=Path, required=True)
    p.add_argument("--scratch", type=Path, required=True)
    p.add_argument("--bytecode", action="store_true")
    p.add_argument("--strict-bytecode", action="store_true")
    p.add_argument("--repeat", type=int, choices=range(1, 129), default=1)
    a = p.parse_args()
    if not all(x.is_absolute() for x in (a.ailang, a.module, a.scratch)):
        raise ValueError("absolute paths required")
    if digest(a.ailang) != BINARY or digest(a.module) != MODULE:
        raise ValueError("pin mismatch")
    if len(expected_rows) != len(cases):
        raise ValueError("expected observation count mismatch")
    if multiple and a.repeat != 1:
        raise ValueError("variants probe supports one pass")
    if not multiple and len({s for _, s, _, _ in cases}) != 1:
        raise ValueError("this driver compiles exactly one schema")
    with tempfile.TemporaryDirectory(dir=a.scratch) as tmp:
        folder = Path(tmp)
        text = make_source(a.module.read_text(), a.repeat)
        (folder / "probe.ail").write_text(text)
        cmd = [
            "/usr/bin/sandbox-exec",
            "-D",
            f"BINARY={a.ailang}",
            "-D",
            f"WORK={folder}",
            "-f",
            str(SANDBOX),
            str(a.ailang),
            "run",
        ]
        if a.bytecode or a.strict_bytecode:
            cmd += ["--bytecode"]
        if a.strict_bytecode:
            cmd += ["--strict-bytecode"]
        cmd += ["--entry", "main", "probe.ail"]
        start = time.monotonic()
        proc = subprocess.run(
            cmd,
            cwd=folder,
            env={
                "HOME": tmp,
                "TMPDIR": tmp,
                "AILANG_HOME": tmp,
                "PATH": "/usr/bin:/bin",
                "LC_ALL": "C",
            },
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=120,
        )
        elapsed = time.monotonic() - start
        output = proc.stdout.decode("utf-8")
        try:
            value = json.loads(output)
        except ValueError:
            value = output.strip().strip('"')
        rows = value.split("|") if isinstance(value, str) else []
        classifications = []
        for index, observed in enumerate(rows[:-1]):
            if index >= len(cases) * a.repeat:
                break
            name, _, _, expected_valid = cases[index % len(cases)]
            expected = expected_rows[index % len(cases)]
            actual = (
                True
                if observed == "valid"
                else False
                if observed.startswith("invalid:")
                else None
            )
            classifications.append(
                {
                    "name": name,
                    "expected": expected,
                    "expected_valid": expected_valid,
                    "observed": observed,
                    "classification": "match"
                    if observed == expected
                    else "divergence"
                    if actual is not None
                    else "probe-error",
                }
            )
        count_ok = len(rows) == len(cases) * a.repeat + 1
        ok = (
            proc.returncode == 0
            and not proc.stderr
            and count_ok
            and rows[-1] == "refused"
            and all(r["classification"] == "match" for r in classifications)
        )
        failures = [
            {"index": i, **row}
            for i, row in enumerate(classifications)
            if row["classification"] != "match"
        ]
        report = {
            "upstream_revision": REVISION,
            "module_sha256": MODULE,
            "binary_sha256": BINARY,
            "mode": "strict-bytecode"
            if a.strict_bytecode
            else "bytecode"
            if a.bytecode
            else "default",
            "repeat": a.repeat,
            "elapsed_seconds": elapsed,
            "exit": proc.returncode,
            "stdout_sha256": hashlib.sha256(proc.stdout).hexdigest(),
            "stderr": proc.stderr.decode("utf-8"),
            "cases": classifications
            if a.repeat == 1
            else classifications[: len(cases)],
            "observation_count": max(0, len(rows) - 1),
            "mismatch_count": len(failures),
            "first_mismatch": failures[0] if failures else None,
            "refusal": rows[-1] if count_ok else None,
            "success": ok,
        }
        if a.repeat == 1:
            report["stdout"] = output
        print(json.dumps(report, sort_keys=True))
        return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
