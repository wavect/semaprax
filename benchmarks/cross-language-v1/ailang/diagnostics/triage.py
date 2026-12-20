"""Measure grouped and individual diagnostic response costs at equal input counts."""

import argparse
import json
import os
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as m  # noqa: E402


def grouped(raw, source, rows):
    p = m.envelope(raw, "triage", source, "rejected")
    expected = {
        "status": "rejected",
        "total": len(rows),
        "errors": len(rows),
        "warnings": 0,
        "group_count": 1,
        "omitted_groups": 0,
        "groups": [{"count": len(rows), "offset": 0, "first": rows[0]}],
    }
    m.require(
        len(raw) <= m.BUDGET
        and m.identical(p, expected)
        and all((r["severity"], r["code"]) == ("error", rows[0]["code"]) for r in rows),
        "incorrect grouping",
    )
    return p["groups"][0]["offset"]


def run(compiler, ailang, scratch):
    m.require(
        all(t.is_absolute() and t.is_file() for t in (compiler, ailang))
        and scratch.is_absolute()
        and scratch.is_dir(),
        "tools or scratch",
    )

    def tools():
        return {
            key: m.file_sha(path)
            for key, path in (
                ("compiler", compiler),
                ("ailang", ailang),
                ("script", Path(__file__)),
                ("validator", Path(m.__file__)),
            )
        }

    identity = tools()
    counter = m.TokenCounter()
    pins = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    m.require(all(p["package_version"] == "0.12.0" for p in pins), "tokenizer version")
    records = []
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        env = {
            "PATH": os.environ.get("PATH", os.defpath),
            "LC_ALL": "C",
            "HOME": root,
            "TMPDIR": root,
            "GOMAXPROCS": "1",
        }
        status, version, err = m.invoke([ailang, "--version"], work, env)
        m.require(
            status == 0 and not err and version.startswith(b"AILANG v1.1.0\n"),
            "version",
        )
        for size in m.SIZES:
            ail = (
                "module bad\n"
                + "".join(
                    f"export pure func f{i}() -> int {{ false }}\n" for i in range(size)
                )
            ).encode()
            (work / "bad.ail").write_bytes(ail)
            status, out, err = m.invoke(
                [ailang, "ai-check", "--no-verify", "bad.ail"], work, env
            )
            data = m.validate_ailang(status, out, err, False)
            m.require(
                (work / "bad.ail").read_bytes() == ail
                and all(
                    "bool" in row["message"] and "int" in row["message"]
                    for row in data["check"]["errors"]
                ),
                "wrong AILANG diagnostic",
            )
            spx = m.spx_source(size)

            def request(*args):
                code, raw, stderr = m.invoke(
                    [compiler, "editor-buffer", *args], work, env, spx
                )
                m.require(code == 0 and not stderr, "editor-buffer delivery")
                return raw

            checked = request("check")
            rows = m.validate_check(checked, spx, "rejected", size)
            summary = request("triage", str(m.BUDGET))
            offset = grouped(summary, spx, rows)
            detail = request("explain", str(offset), str(m.BUDGET))
            m.validate_page(detail, spx, "rejected", rows, offset)
            wires = {
                name: m.cost(counter, raw)
                for name, raw in (
                    ("check", checked),
                    ("triage", summary),
                    ("explain", detail),
                )
            }
            records.append(
                {
                    "injected_errors": size,
                    "ailang": {
                        "source": m.sha(ail),
                        "reported": data["check"]["error_count"],
                        "exit": status,
                        "ai_check": m.cost(counter, out),
                    },
                    "semaprax": {
                        "source": m.sha(spx),
                        "reported": len(rows),
                        "exit": 0,
                        **wires,
                        "triage_then_explain": {
                            name: wires["triage"][name] + wires["explain"][name]
                            for name in ("bytes", *m.PINNED_TOKENIZERS)
                        },
                    },
                }
            )
    m.require(tools() == identity, "tool drift")
    return {
        "schema": "semaprax.ailang-triage.v1",
        "tools": identity,
        "tokenizers": pins,
        "version": m.sha(version),
        "empty_stderr": True,
        "budget": m.BUDGET,
        "cases": records,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            run(args.compiler, args.ailang, args.scratch), sort_keys=True, indent=2
        )
    )
