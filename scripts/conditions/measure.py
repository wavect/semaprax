"""Measure checked grouped text against the refused left-associated source."""

import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import tiktoken

spec = importlib.util.spec_from_file_location(
    "compose", Path(__file__).with_name("compose.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


def digest(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def cost(text):
    return {
        "bytes": len(text.encode()),
        "sha256": "sha256:" + hashlib.sha256(text.encode()).hexdigest(),
        "o200k_base": len(tiktoken.get_encoding("o200k_base").encode_ordinary(text)),
        "cl100k_base": len(tiktoken.get_encoding("cl100k_base").encode_ordinary(text)),
    }


def measure(compiler):
    paths = dict(compiler=compiler, compose=Path(m.__file__), script=Path(__file__))
    pins = {k: digest(v) for k, v in paths.items()}
    rows = []
    for op, value in [("&&", "true"), ("||", "false")]:
        leaves = [value] * 160
        flat = f" {op} ".join(leaves)
        grouped = m.checked(compiler, op, [], json.dumps(leaves).encode())
        m.require(grouped.replace("(", "").replace(")", "") == flat, "order drift")
        flat_source = m.module(flat, [])
        p = subprocess.run(
            [compiler, "check", "--batch-json"],
            input=json.dumps([flat_source]).encode(),
            capture_output=True,
            timeout=15,
        )
        item = json.loads(p.stdout)["items"][0]
        m.require(
            p.returncode == 1
            and not p.stderr
            and item["exit"] == 1
            and item["rows"][0]["code"] == "SPX-P207"
            and item["source"] == cost(flat_source)["sha256"],
            "unexpected flat result",
        )
        rows.append(
            dict(
                operator=op,
                terms=160,
                flat_refused=cost(flat),
                grouped_verified=cost(grouped),
            )
        )
    m.require(pins == {k: digest(v) for k, v in paths.items()}, "tool drift")
    return dict(
        schema="semaprax.condition-cost.v1",
        tiktoken=tiktoken.__version__,
        tools=pins,
        rows=rows,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    print(json.dumps(measure(parser.parse_args().compiler), sort_keys=True, indent=2))
