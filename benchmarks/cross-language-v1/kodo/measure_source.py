"""Measure exact source packet frames and validate compiler projections."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "repair_context"))
from common import (  # noqa: E402
    PINNED_TOKENIZERS,
    TokenCounter,
    compiler_argv,
    compiler_identity,
    sha256,
)
from source_packet import pack, unpack  # noqa: E402

# This description applies to any admitted input, with no fixture-specific IDs
# or contents. It is transmitted once per retained context in the comparison.
KEY = b"""semaprax.source-packet.v1 is compact JSON with schema, digest and files. A file row [name,"r",text] is exact UTF-8. A row [name,"t",module,id,body,expr] reconstructs module + module name, an @id declaration and body, then the canonical app.main wrapper with expr. The wrapper bytes are: module {module}; LF LF @id("{id}") LF {body} LF LF @id("app.main") LF fn main() -> i64 LF { LF four spaces {expr} LF } LF. Digest is SHA-256 over schema UTF-8 and NUL, u64be file count, then for each file u64be name byte length, name UTF-8, u64be source byte length, source UTF-8. Preserve file order and all bytes.\n"""
RAW_KEY = b"""semaprax.source-packet.v1 is compact JSON with schema, digest and files. Each row [name,"r",text] is exact UTF-8. Digest is SHA-256 over schema UTF-8 and NUL, u64be file count, then for each file u64be name byte length, name UTF-8, u64be source byte length, source UTF-8. Preserve file order and all bytes.\n"""


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def run(cmd, root):
    result = subprocess.run(
        cmd,
        cwd=root,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=60,
        env={"LC_ALL": "C"},
    )
    require(
        result.returncode == 0
        and len(result.stdout) <= 16 * 1024 * 1024
        and len(result.stderr) <= 65536,
        "compiler refusal",
    )
    return result.stdout


def cost(counter, data):
    return {
        "bytes": len(data),
        "sha256": sha256(data),
        **{name: counter.count(data, name) for name in PINNED_TOKENIZERS},
    }


def measure(compiler, root):
    argv = compiler_argv(compiler)
    files = [
        (f"v{i:03}.spx", (HERE / f"v{i:03}.spx").read_bytes()) for i in range(1, 11)
    ]
    counter = TokenCounter()
    identities = [counter.identity(name) for name in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in identities),
        "unexpected tokenizer version",
    )
    packet = pack(files)
    raw = pack(files, raw_only=True)
    require(unpack(packet) == unpack(raw) == files, "batch roundtrip")
    cases = []
    for name, source in files:
        encoded, baseline = (
            pack([(name, source)]),
            pack([(name, source)], raw_only=True),
        )
        decoded = unpack(encoded)
        require(decoded == unpack(baseline) == [(name, source)], "single roundtrip")
        path = root / "source.spx"
        path.write_bytes(source)
        run([*argv, "fmt", path.name, "--check"], root)
        original_graph = run([*argv, "graph", path.name], root)
        path.write_bytes(decoded[0][1])
        run([*argv, "fmt", path.name, "--check"], root)
        decoded_graph = run([*argv, "graph", path.name], root)
        require(
            path.read_bytes() == source
            and original_graph == decoded_graph
            and (HERE / name).read_bytes() == source,
            "graph or source drift",
        )
        cases.append(
            {
                "name": name,
                "source": cost(counter, source),
                "raw": cost(counter, baseline),
                "packet": cost(counter, encoded),
                "raw_fresh": cost(counter, RAW_KEY + baseline),
                "packet_fresh": cost(counter, KEY + encoded),
                "graph_sha256": sha256(original_graph),
                "template": json.loads(encoded)["files"][0][1] == "t",
            }
        )
    totals = {}
    for field in ("source", "raw", "packet", "raw_fresh", "packet_fresh"):
        totals[field] = {
            key: sum(case[field][key] for case in cases)
            for key in ("bytes", *PINNED_TOKENIZERS)
        }
    return {
        "schema": "semaprax.source-packet-measurement.v1",
        "compiler": compiler_identity(argv, root, 30),
        "tokenizers": identities,
        "key": cost(counter, KEY),
        "raw_key": cost(counter, RAW_KEY),
        "cases": cases,
        "individual_totals": totals,
        "batch": {
            "raw": cost(counter, raw),
            "packet": cost(counter, packet),
            "raw_with_key": cost(counter, RAW_KEY + raw),
            "packet_with_key": cost(counter, KEY + packet),
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    args = parser.parse_args()
    require(args.compiler.is_absolute(), "absolute compiler required")
    with tempfile.TemporaryDirectory() as work:
        print(
            json.dumps(
                measure(args.compiler, Path(work).resolve()), sort_keys=True, indent=2
            )
        )


if __name__ == "__main__":
    main()
