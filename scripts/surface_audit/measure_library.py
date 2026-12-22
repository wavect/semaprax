"""Reproduce intent-search replies and compare with compiler help in bytes."""

import argparse
import os
import re
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import find_library as find
from audit import CATALOG, ROOT, digest, expected_help, file_digest, parse, require, run

# Query, filters, literal find word and complete expected identities.
CASES = (
    ("strings has", {}, "contains", ["std.text.contains"]),
    ("vector push", {}, "push", ["std.collections.vec.push"]),
    (
        "get",
        {},
        "get",
        ["std.collections.vec.get", "std.mem.box.get", "std.bytes.get_or"],
    ),
    ("index_of", {"effect": "none"}, "index_of", ["std.bytes.index_of"]),
    ("file read", {"effect": "fs.read"}, "std.fs.read", ["std.fs.read"]),
    (
        "json decoded_token_eq",
        {},
        "decoded_token_eq",
        ["std.data.json.dec.decoded_token_eq", "std.data.json.query.decoded_token_eq"],
    ),
    ("std.int.decimal.add", {"target": "core-wasm"}, "std.int.decimal.add", []),
    ("Map.has", {}, "Map.has", []),
    ("stdin", {}, "stdin", []),
)


def measure(compiler, scratch):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute compiler and scratch required",
    )
    broad = ROOT / "docs/STANDARD-LIBRARY-CATALOG.md"
    paths = (
        CATALOG,
        broad,
        Path(__file__),
        Path(find.__file__),
        Path(find.audit.__file__),
    )

    def pins():
        return {
            "compiler": file_digest(compiler),
            **{p.name: file_digest(p) for p in paths},
        }

    inputs = pins()
    catalog = find.inventory(CATALOG.read_bytes())
    require(catalog[0] == inputs[CATALOG.name], "catalog drift")
    rows = []
    with tempfile.TemporaryDirectory(prefix="library-search-", dir=scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "PATH": os.defpath, "LC_ALL": "C"}

        def help_bytes(route, value):
            code, out, err = run([compiler, "help", route, value], work, env)
            require(code == 0 and not err and out, "compiler help failed")
            return out

        all_help = help_bytes("library", "all")
        require(digest(all_help) == inputs[broad.name], "compiler catalog mismatch")
        for query, options, literal, expected in CASES:
            raw = find.page(catalog, query, **options)
            page = parse(raw)
            require(
                page["next"] is None and [r["id"] for r in page["rows"]] == expected,
                "lookup drift for " + query,
            )
            exact = []
            for row in page["rows"]:
                out = help_bytes("library", row["id"])
                require(out == expected_help(row, row), "exact help mismatch")
                exact.append(out)
            selector = f"find:{literal}:0"
            code, out, err = run([compiler, "help", "language", selector], work, env)
            first_page = len(out) + len(err)
            pages = 1
            if code:
                require(
                    not expected and not out and b"no match for" in err,
                    "unexpected library refusal",
                )
            else:
                require(
                    not err and out.startswith(b"Library matches: "), "bad find reply"
                )
                offset = 0
                while not out.endswith(b"Coverage: complete matching inventory.\n"):
                    footer = re.search(
                        rb"Coverage: partial; next: help language find:([^:]+):([0-9]+)\n\Z",
                        out,
                    )
                    require(
                        footer
                        and footer[1] == literal.encode()
                        and offset < int(footer[2]) <= len(catalog[1]),
                        "bad find continuation",
                    )
                    offset = int(footer[2])
                    out += help_bytes("language", f"find:{literal}:{offset}")
                    pages += 1
                require(
                    all(wire in out for wire in exact), "expected ID missing in help"
                )
            rows.append(
                {
                    "query": query,
                    "filters": options,
                    "ids": expected,
                    "page_bytes": len(raw),
                    "page_digest": digest(raw),
                    "exact_help_bytes": sum(map(len, exact)) if exact else None,
                    "find": selector,
                    "find_exit": code,
                    "find_pages": pages,
                    "find_first_bytes": first_page,
                    "find_bytes": len(out) + len(err),
                    "find_digest": digest(out or err),
                }
            )
        require(not list(work.iterdir()), "unexpected files")
    require(inputs == pins(), "input drift")
    return {
        "schema": "semaprax.library-search-study.v1",
        "inputs": inputs,
        "all_help_bytes": len(all_help),
        "cases": rows,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    sys.stdout.buffer.write(find.encode(measure(**vars(args))))
