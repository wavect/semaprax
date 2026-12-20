"""Reconstruct local and scattered changes before comparing response costs."""

import argparse
from pathlib import Path
import tempfile

from common import (
    CheckedFailure,
    PINNED_TOKENIZERS,
    TokenCounter,
    compiler_argv,
    dumps,
    run,
    run_ok,
    sha256,
    strict_json,
)


def require(value):
    if not value:
        raise CheckedFailure("formatter_preview_mismatch", "unexpected result or bytes")


def reconstruct(source, canonical, reply):
    doc = strict_json(reply, "format response")
    require(
        doc["schema"] == "semaprax.fmt-check.v1"
        and type(doc["checked"]) is int
        and doc["checked"] == 1
        and doc["max_replacement_bytes"] == 4096
        and doc["canonical"] is False
    )
    (row,) = doc["changes"]
    require(
        row["path"] == "demo.spx"
        and row["source_sha256"] == sha256(source)
        and row["canonical_sha256"] == sha256(canonical)
    )
    start, end = row["start"], row["end"]
    require(type(start) is int and type(end) is int and 0 <= start <= end <= len(source))
    source[:start].decode()
    source[end:].decode()
    remaining = len(source) - end
    size = len(canonical) - start - remaining
    require(type(row["replacement_bytes"]) is int and row["replacement_bytes"] == size >= 0)
    require(source[:start] == canonical[:start] and source[end:] == canonical[start + size :])
    if "replacement" not in row:
        require(row["omitted"] == "replacement_too_large" and row["replacement_bytes"] > 4096)
        return "omitted"
    require("omitted" not in row)
    insert = row["replacement"].encode()
    require(len(insert) == row["replacement_bytes"] <= 4096)
    require(source[:start] + insert + source[end:] == canonical)
    return "reconstructed"


def cases():
    for n in (1, 16, 128):
        yield (
            n,
            (
                "module demo;\n"
                + "".join(
                    f'// Unit {i} 🦀\n@id("demo.f{i}")\nfn f{i}(x: i64) -> i64 {{ x + {i} }}\n'
                    for i in range(n)
                )
                + '@id("demo.main")\nfn main() -> i64 { f0(2) }\n'
            ).encode(),
        )


def measure(compiler, preview, *, count_tokens=True):
    counts = TokenCounter()
    observations = []
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        path = root / "demo.spx"
        for n, raw in cases():
            path.write_bytes(raw)
            run_ok([*compiler, "fmt", path.name], root, timeout=15)
            canonical = path.read_bytes()
            run_ok([*compiler, "check", path.name], root, timeout=15)
            for scattered in (False, True):
                source = canonical.replace(b"f0(2)", b"f0(  2 )")
                if scattered:
                    source = source.replace(b"module demo;", b"module  demo;")
                require(source != canonical)
                path.write_bytes(source)
                reply = preview(root, path, canonical)
                require(path.read_bytes() == source)
                outcome = reconstruct(source, canonical, reply)
                row = dict(
                    helpers=n,
                    scattered=scattered,
                    source=sha256(source),
                    canonical=sha256(canonical),
                    reply=sha256(reply),
                    status=outcome,
                )
                for key, data in [("whole", canonical), ("preview", reply)]:
                    row[key] = dict(bytes=len(data))
                    if count_tokens:
                        for encoding in PINNED_TOKENIZERS:
                            row[key][encoding] = counts.count(data, encoding)
                observations.append(row)
    return observations


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument(
        "--verify-bytes",
        action="store_true",
        help="compare whole-response digests without a tokenizer",
    )
    args = parser.parse_args()
    compiler = compiler_argv(args.semaprax)

    def preview(root, path, canonical):
        result = run([*compiler, "fmt", path.name, "--check", "--json"], root, timeout=15)
        require(result.status == 1 and not result.stderr)
        return result.stdout

    if args.verify_bytes:
        expected = strict_json(
            Path(__file__).with_name("formatter-cost.json").read_bytes(), "recorded counts"
        )
        for row in expected:
            for field in ("whole", "preview"):
                for encoding in PINNED_TOKENIZERS:
                    del row[field][encoding]
        require(dumps(expected) == dumps(measure(compiler, preview, count_tokens=False)))
        print("Verified six source, canonical and reply digests against the live formatter")
    else:
        print(dumps(measure(compiler, preview)).decode(), end="")
