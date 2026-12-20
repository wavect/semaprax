"""Validate and count wires captured from the real VS Code definition provider."""

import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as base  # noqa: E402

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
EXT = ROOT / "editors/vscode"
FILES = (
    "extension.js",
    "navigation.js",
    "semantic-sites.js",
    "editor-buffer.js",
    "positions.js",
    "protocol.js",
    "diagnostics.js",
    "project-snapshot.js",
)
MEASUREMENT_TOOLS = (
    Path(__file__).resolve(),
    HERE / "measure.py",
    HERE.parent / "measure_source.py",
    HERE.parent / "audit_pairs.py",
    HERE.parent / "verify.py",
    ROOT / "benchmarks/cross-language-v1/repair_context/common.py",
    ROOT / "scripts/token_measurement.py",
)


def measure(compiler, host_report):
    base.require(
        compiler.is_absolute()
        and compiler.is_file()
        and host_report.is_absolute()
        and host_report.is_file(),
        "absolute paths required",
    )
    with host_report.open("rb") as stream:
        raw = stream.read(4 * base.LIMIT + 1)
    base.require(
        len(raw) <= 4 * base.LIMIT and raw.endswith(b"\n"), "host report bounds"
    )
    doc = base.decode(raw)
    base.require(
        type(doc) is dict
        and set(doc)
        == {
            "schema",
            "compiler_sha256",
            "extension",
            "host_script_sha256",
            "vscode_version",
            "rows",
        }
        and doc["schema"] == "semaprax.provider-cost-host.v1"
        and type(doc["vscode_version"]) is str
        and type(doc["rows"]) is list
        and len(doc["rows"]) == len(base.SIZES),
        "invalid host report",
    )
    compiler_hash = base.file_sha(compiler)
    measurement_tools = {
        str(path.relative_to(ROOT)): base.file_sha(path) for path in MEASUREMENT_TOOLS
    }
    files = {name: base.file_sha(EXT / name) for name in FILES}
    script = EXT / "test/extension-host/provider-cost.js"
    base.require(
        doc["compiler_sha256"] == compiler_hash
        and doc["extension"] == files
        and doc["host_script_sha256"] == base.file_sha(script),
        "host tool identity drift",
    )
    counter = base.TokenCounter()
    pins = [counter.identity(name) for name in base.PINNED_TOKENIZERS]
    base.require(
        all(pin["package_version"] == "0.12.0" for pin in pins),
        "unexpected tokenizer version",
    )
    rows = []
    for count, row in zip(base.SIZES, doc["rows"], strict=True):
        base.require(
            type(row) is dict
            and set(row)
            == {"count", "source_sha256", "offset", "at", "symbols", "definition_text"}
            and type(row["count"]) is int
            and row["count"] == count
            and row["definition_text"] == "helper",
            "invalid provider observation",
        )
        source, functions, calls, _ = base.fixture(count)
        base.require(
            row["source_sha256"] == base.sha(source)
            and type(row["offset"]) is int
            and row["offset"] == calls[-1]["start"]
            and type(row["at"]) is str
            and type(row["symbols"]) is str,
            "provider source or offset mismatch",
        )
        at, symbols = row["at"].encode(), row["symbols"].encode()
        base.validate(
            at, source, "at", base.expected_projection(functions, calls, "last")
        )
        base.validate(
            symbols,
            source,
            "symbols",
            base.expected_projection(functions, calls, "symbols"),
        )
        rows.append(
            {
                "calls": count,
                "source": base.cost(counter, source),
                "provider_at": base.cost(counter, at),
                "full_symbols": base.cost(counter, symbols),
            }
        )
    base.require(
        base.file_sha(compiler) == compiler_hash
        and {name: base.file_sha(EXT / name) for name in FILES} == files
        and base.file_sha(script) == doc["host_script_sha256"]
        and host_report.read_bytes() == raw
        and {
            str(path.relative_to(ROOT)): base.file_sha(path)
            for path in MEASUREMENT_TOOLS
        }
        == measurement_tools,
        "input drift",
    )
    return {
        "schema": "semaprax.kodo-vscode-provider-cost.v1",
        "authority": "none",
        "compiler_sha256": compiler_hash,
        "extension": files,
        "host_script_sha256": doc["host_script_sha256"],
        "host_report_sha256": base.sha(raw),
        "measurement_tools": measurement_tools,
        "vscode_version": doc["vscode_version"],
        "tokenizers": pins,
        "rows": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--host-report", type=Path, required=True)
    args = parser.parse_args()
    try:
        print(
            json.dumps(
                measure(args.compiler, args.host_report),
                sort_keys=True,
                separators=(",", ":"),
            )
        )
        return 0
    except (ValueError, KeyError, TypeError, OSError, UnicodeError) as error:
        print(f"provider measurement refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
