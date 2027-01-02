"""Interpreter steps for a checked consumer including linear fixture setup."""

import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

LIB = Path(__file__).resolve().parent / "src/updates.spx"
ENTRY = """
@id("indexed.measure.add")
fn add(a: i64, b: i64) -> i64 { a + b }

@id("indexed.measure.main")
fn main() -> i64
{
    let mut base = vec_with_capacity<i64>(BASEusize);
    let mut indices = vec_with_capacity<usize>(COUNTusize);
    let mut values = vec_with_capacity<i64>(COUNTusize);
    let mut i = 0usize;
    while i < BASEusize {
        base = vec_push<i64>(base, 0);
        i = i + 1usize;
        0
    }
    let mut j = 0usize;
    while j < COUNTusize {
        indices = vec_push<usize>(indices, 0usize);
        values = vec_push<i64>(values, 1);
        j = j + 1usize;
        0
    }
    let updated = combine(base, indices, values, add);
    if updated.status == 0 && vec_get<i64>(updated.values, 0usize) == COUNT && vec_get<i64>(base, 0usize) == 0 { 0 } else { 1 }
}
"""


def steps(path, base, count):
    path.write_text(LIB.read_text() + ENTRY.replace("BASE", str(base)).replace("COUNT", str(count)))
    p = subprocess.run(
        [os.environ["SPX"], "run", path, "--step-profile", "1"],
        timeout=60, capture_output=True, text=True,
    )
    if p.returncode or p.stdout.strip() != "0":
        raise RuntimeError(p.stderr or p.stdout)
    return int(re.search(r"step profile: (\d+) steps", p.stderr).group(1))


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        for n in (32, 512):
            for k in (32, 512):
                print(n, k, steps(Path(directory) / "measure.spx", n, k))
