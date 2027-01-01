"""Measure both SEMAPRAX projections on scratch copies, with offline token tables."""
import argparse
import difflib
from importlib.metadata import version
import json
import math
from pathlib import Path
import shutil
import subprocess
import tempfile

import tiktoken
from tiktoken import load


def offline(*args, **kwargs):
    raise RuntimeError("supply cached token tables in TIKTOKEN_CACHE_DIR")


load.read_file = offline
CASES = (
    ("examples/indexed-updates", "src/app.spx", "== 38.0", "== 39.0"),
    ("std/list", "src/list.spx", "status = 2;", "status = 7;"),
    ("examples/support-desk/support-desk.spx", "", '"In progress"', '"In review"'),
)


def stats(before, after):
    widths = sorted(len(line) for text in before.values() for line in text.splitlines())
    delta = [line for path, text in before.items()
             for line in difflib.unified_diff(text.splitlines(), after[path].splitlines(), n=0)
             if line.startswith(("+", "-")) and not line.startswith(("+++", "---"))]
    return dict(max=max(widths), p95=widths[math.ceil(0.95 * len(widths)) - 1],
                lines=len(widths), changed_lines=len(delta),
                changed_bytes=sum(len(line[1:].encode()) for line in delta),
                source_bytes=sum(len(text.encode()) for text in before.values()),
                tokens={name: sum(len(tiktoken.get_encoding(name).encode_ordinary(text))
                                  for text in before.values())
                        for name in ("cl100k_base", "o200k_base")})


def capture(compiler, target):
    def fmt(*flags):
        subprocess.run([compiler, "fmt", *flags, target], check=True, stdout=subprocess.DEVNULL,
                       timeout=60)

    def read():
        files = sorted(target.rglob("*.spx")) if target.is_dir() else [target]
        return {str(path.relative_to(target.parent)): path.read_text(encoding="utf-8")
                for path in files}

    fmt()
    canonical = read()
    fmt("--readable")
    readable = read()
    fmt("--readable")
    if readable != read():
        raise ValueError(f"{target.name} changed on a second format")
    fmt()
    if canonical != read():
        raise ValueError(f"{target.name} did not round-trip")
    return canonical, readable


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    rows = {}
    for root, name, old, new in CASES:
        with tempfile.TemporaryDirectory(dir=args.scratch) as tmp:
            src = Path(root)
            target = Path(tmp) / src.name
            if name:
                shutil.copytree(src, target, ignore=shutil.ignore_patterns("target", ".git"))
            else:
                shutil.copyfile(src, target)
            canonical, readable = capture(args.semaprax, target)
            edit = target / name if name else target
            text = edit.read_text(encoding="utf-8")
            if text.count(old) != 1:
                raise ValueError(f"ambiguous edit in {root}")
            edit.write_text(text.replace(old, new), encoding="utf-8")
            edited, wrapped = capture(args.semaprax, target)
            rows[root] = dict(canonical=stats(canonical, edited), readable=stats(readable, wrapped))
    print(json.dumps(dict(tiktoken=version("tiktoken"), cases=rows), indent=2))


if __name__ == "__main__":
    main()
