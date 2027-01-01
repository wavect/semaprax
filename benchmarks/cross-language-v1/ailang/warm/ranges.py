"""Measure four equivalent integer pipelines using the same installed compiler."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sustained
from build import HERE, digest
from measure import capture
from throughput import expected, summarize

CONSUMER = HERE.parent / "pipeline/bundled"
LANES = ("bundled", "direct", "loop", "local")
STEP = """
@id("consumer.step")
fn step(total: i64, item: i64) -> i64 {
    let value = item + 1;
    if value % 2 == 0 { total + value } else { total }
}
"""
LOOP = """
    let mut total = 0;
    let mut item = 0;
    while item < n {
        total = step(total, item);
        item = item + 1;
        item < n
    }
    total
"""


def app(lane):
    if lane == "local":
        return sustained.spx(
            "lists", (HERE / "lists.spx").read_text(), "pipeline", "usize"
        )
    template = (CONSUMER / "src/app.spx").read_text()
    if lane == "bundled":
        body = template.split('@id("consumer.main")')[0]
    else:
        body = "module consumer.app;\n"
        if lane == "direct":
            body += (
                'use function @id("std.list.fold_range") from std.list as fold_range;\n'
            )
        body += STEP + '\n@id("consumer.pipeline")\nfn pipeline(n: i64) -> i64 {\n'
        body += ("fold_range(0, n, 0, step)" if lane == "direct" else LOOP) + "\n}\n\n"
    generated = sustained.spx(
        "consumer", body + '@id("consumer.main")\nfn main() -> i64 {', "pipeline", "i64"
    )
    return generated.replace("pipeline(seed)", "pipeline(4096 + seed)")


def prepare(compiler, root, lane):
    project = root / lane
    binary = root / (lane + "-native")
    if lane == "local":
        project.mkdir()
        source = project / "lists.spx"
        target = source
    else:
        shutil.copytree(CONSUMER, project)
        source = project / "src/app.spx"
        target = project
    source.write_text(app(lane))

    def invoke(*args):
        subprocess.run(
            [compiler, *args],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            check=True,
            timeout=60,
        )

    invoke("fmt", source)
    inputs = {
        str(p.relative_to(project)): digest(p)
        for p in project.rglob("*")
        if p.is_file()
    }
    start = time.monotonic_ns()
    invoke("build", target, "--target", "native", "-o", binary)
    elapsed = time.monotonic_ns() - start
    return dict(
        inputs=inputs,
        binary=digest(binary),
        size=binary.stat().st_size,
        build_ns=elapsed,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True, help="new private directory")
    args = parser.parse_args()
    compiler = args.compiler.resolve(strict=True)
    identity = digest(compiler)
    root = args.out.absolute()
    root.mkdir()
    answers = expected("lists")
    want = ("ready\n" + "".join(str(v) + "\n" for v in answers)).encode()
    builds = {lane: prepare(compiler, root, lane) for lane in LANES}
    samples = {lane: [] for lane in LANES}
    for i in range(3):
        for lane in LANES[i:] + LANES[:i]:
            binary = root / (lane + "-native")
            if digest(binary) != builds[lane]["binary"]:
                raise ValueError("binary drift")
            samples[lane].append(capture([binary], want))
    if digest(compiler) != identity:
        raise ValueError("compiler drift")
    result = dict(
        compiler=identity,
        expected=answers,
        builds=builds,
        lanes={lane: summarize(rows) for lane, rows in samples.items()},
    )
    print(json.dumps(result, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
