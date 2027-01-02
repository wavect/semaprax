"""Measure checked direct and tree-based decoding with the same input and output."""

import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ALLOCATOR = HERE.parents[1] / "tests/native_owned_utf8_settlement_v1"


def source(n, direct):
    payload = ",".join(str(i % 10) for i in range(n))
    if direct:
        module = (HERE / "src/column.spx").read_text()
        body = f"""let column = decode("[{payload}]", 4096usize, {n}usize);
    if column.status != 0 {{ return 1; }}
    let values = column.data;"""
    else:
        module = "module column.tree;"
        body = f"""let doc = json_parse("[{payload}]").unwrap();
    let mut values = vec_with_capacity<f64>({n}usize);
    for item in doc {{
        let x = item.as_f64().unwrap();
        values = vec_push<f64>(values, x);
    }}"""
    return module + f"""
@id("app.main")
fn main() -> i64
{{
    {body}
    let mut i = 0usize;
    while i < vec_len<f64>(values) {{
        if vec_get<f64>(values, i) != f64_from_i64(i64_from_usize(i) % 10) {{ return 2; }}
        i = i + 1usize;
        0
    }}
    if i == {n}usize {{ 0 }} else {{ 3 }}
}}
"""


def measure(work, n, direct):
    program = work / "column.spx"
    program.write_text(source(n, direct))
    profile = subprocess.run(
        [os.environ["SPX"], "run", program, "--step-profile", "1"],
        check=True, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=90,
    )
    if profile.stdout.strip() != "0":
        raise ValueError(profile)
    steps = int(re.search(r"step profile: (\d+) steps", profile.stderr).group(1))
    with program.open("rb") as src, (work / "native.c").open("wb") as out:
        subprocess.run([os.environ["CAPTURE"]], stdin=src, stdout=out, check=True, timeout=90)
    binary = work / "heap"
    subprocess.run(
        ["cc", "-std=c11", "-O1", "-I", work, "-I", ALLOCATOR, HERE / "heap.c", "-o", binary],
        check=True, timeout=90,
    )
    peak = int(subprocess.check_output([binary], timeout=30))
    print("column" if direct else "tree", n, steps, peak, flush=True)


if __name__ == "__main__":
    with TemporaryDirectory() as folder:
        for count in (32, 256):
            for mode in (True, False):
                try:
                    measure(Path(folder), count, mode)
                except subprocess.CalledProcessError as error:
                    if error.stderr:
                        print(error.stderr)
                    raise
