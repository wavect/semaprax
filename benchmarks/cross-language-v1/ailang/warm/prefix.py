"""Compare three native ways to map a short prefix of a generated list."""

import argparse
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build import HERE, digest  # noqa: E402
from measure import capture, report  # noqa: E402

PROJECT = HERE.parent / "pipeline/bundled"
LIST = HERE.parents[3] / "std/list/src/list.spx"
LANES = ("eager", "loop", "take_map")


def app(lane):
    imports = ["range", "fold"]
    if lane == "eager":
        imports += ["map", "take"]
        body = """    let all = map<i64>(range(0, n), increment);
    let prefix = take<i64>(all, 32usize);
    fold<i64>(prefix, 0, add)"""
    elif lane == "take_map":
        imports += ["take_map"]
        body = """    let values = range(0, n);
    let prefix = take_map<i64>(values, 32usize, increment);
    fold<i64>(prefix, 0, add)"""
    else:
        body = """    let values = range(0, n);
    let mut prefix = vec_with_capacity<i64>(32usize);
    let mut index = 0usize;
    while index < 32usize {
        prefix = vec_push<i64>(prefix, increment(vec_get<i64>(values, index)));
        index = index + 1usize;
        index < 32usize
    }
    fold<i64>(prefix, 0, add)"""
    uses = "".join(
        f'use function @id("std.list.{name}") from std.list as {name};\n'
        for name in imports
    )
    calls = "\n".join(f"    println(pipeline({65536 + seed}));" for seed in range(7))
    return f"""module consumer.app;
{uses}
@id("consumer.increment") fn increment(value: i64) -> i64 {{ value + 1 }}
@id("consumer.add") fn add(left: i64, right: i64) -> i64 {{ left + right }}
@id("consumer.pipeline") fn pipeline(n: i64) -> i64 {{
{body}
}}
@id("consumer.main") fn main() -> i64 {{
    println("ready");
{calls}
    0
}}
"""


def prepare(compiler, root, lane):
    project = root / lane
    binary = root / (lane + "-native")
    shutil.copytree(PROJECT, project)
    source = project / "src/app.spx"
    source.write_text(app(lane), encoding="utf-8")
    for args in (
        ("fmt", project),
        ("build", project, "--target", "native", "-o", binary),
    ):
        subprocess.run(
            [compiler, *args],
            check=True,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            timeout=120,
        )
    return {
        "inputs": {
            str(p.relative_to(project)): digest(p)
            for p in sorted(project.rglob("*"))
            if p.is_file()
        },
        "binary": digest(binary),
        "size": binary.stat().st_size,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True, help="new private directory")
    args = parser.parse_args()
    compiler = args.compiler.resolve(strict=True)
    root = args.out.absolute()
    root.mkdir(mode=0o700)
    tool = digest(compiler)
    library = digest(LIST)
    builds = {lane: prepare(compiler, root, lane) for lane in LANES}
    answer = sum(i + 1 for i in range(32))
    want = ("ready\n" + f"{answer}\n" * 7).encode()
    # One unmeasured process per lane, then three rotating blocks.
    for lane in LANES:
        capture([root / (lane + "-native")], want)
    samples = {lane: [] for lane in LANES}
    for block in range(3):
        for lane in LANES[block:] + LANES[:block]:
            binary = root / (lane + "-native")
            if digest(binary) != builds[lane]["binary"]:
                raise ValueError("binary drift")
            samples[lane].append(capture([binary], want))
            if digest(binary) != builds[lane]["binary"]:
                raise ValueError("binary drift")
    if digest(compiler) != tool or digest(LIST) != library:
        raise ValueError("compiler or library drift")
    print(
        json.dumps(
            {
                "compiler": tool,
                "stdlib_list": library,
                "machine": platform.machine(),
                "expected": answer,
                "builds": builds,
                "lanes": {lane: report(rows) for lane, rows in samples.items()},
            },
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    main()
