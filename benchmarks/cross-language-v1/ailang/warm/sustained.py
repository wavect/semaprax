#!/usr/bin/env python3
"""Generate matched, repeated batch workloads in a fresh directory."""

import argparse
from pathlib import Path

HERE = Path(__file__).resolve().parent
WORKLOADS = {
    "lists": ("pipeline", "pipeline", "usize"),
    "records": ("validate_rows", "validateRows", "i64"),
    "scan": ("scanRows", "scanRows", "i64"),
}


def spx(name, source, function, kind):
    marker = f'@id("{name}.main")\nfn main() -> i64 {{'
    if source.count(marker) != 1:
        raise ValueError(f"unexpected {name}.spx entry")
    prefix, _ = source.split(marker)
    if f'@id("{name}.batch")' in prefix or "fn batch(" in prefix:
        raise ValueError(f"existing {name}.spx batch")
    suffix = "usize" if kind == "usize" else ""
    calls = "\n".join(
        f"    println(batch({start}{suffix}));" for start in range(0, 385, 64)
    )
    return (
        prefix
        + f'''@id("{name}.batch")
fn batch(start: {kind}) -> i64 {{
    let end = start + 64{suffix};
    let mut seed = start;
    let mut total = 0;
    while seed < end {{
        total = total + {function}(seed);
        seed = seed + 1{suffix};
        seed < end
    }}
    total
}}

@id("{name}.main")
fn main() -> i64 {{
    println("ready");
{calls}
    0
}}
'''
    )


def ailang(name, source, function):
    marker = "export func main() -> () ! {IO} {"
    if source.count(marker) != 1:
        raise ValueError(f"unexpected {name}.ail entry")
    prefix, _ = source.split(marker)
    if "func batch(" in prefix or "func batchStep(" in prefix:
        raise ValueError(f"existing {name}.ail batch")
    if name == "scan":
        anchor = "import std/io (println)\n"
        if prefix.count(anchor) != 1:
            raise ValueError("unexpected scan imports")
        prefix = prefix.replace(anchor, anchor + "import std/list (range, foldl)\n", 1)
    calls = "\n".join(
        f"  println(show(batch({start})))" + (";" if start < 384 else "")
        for start in range(0, 385, 64)
    )
    return (
        prefix
        + f"""pure func batchStep(total: int, seed: int) -> int =
  total + {function}(seed)

pure func batch(start: int) -> int =
  foldl(batchStep, 0, range(start, start + 64))

export func main() -> () ! {{IO}} {{
  println("ready");
{calls}
}}
"""
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out", type=Path, required=True, help="fresh output directory"
    )
    args = parser.parse_args()
    generated = {}
    for name, (spx_name, ail_name, kind) in WORKLOADS.items():
        generated[name + ".spx"] = spx(
            name, (HERE / (name + ".spx")).read_text(encoding="utf-8"), spx_name, kind
        )
        generated[name + ".ail"] = ailang(
            name, (HERE / (name + ".ail")).read_text(encoding="utf-8"), ail_name
        )
    args.out.mkdir(parents=False, exist_ok=False)
    for name, source in generated.items():
        (args.out / name).write_text(source, encoding="utf-8")


if __name__ == "__main__":
    main()
