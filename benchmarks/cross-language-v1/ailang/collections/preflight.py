"""Measure validation in isolation, then total work for the all-distinct case."""

from pathlib import Path
import runpy
import subprocess
from tempfile import TemporaryDirectory

STUDY = runpy.run_path(str(Path(__file__).with_name("measure.py")))
BASE = "dd362adf7547ca6a8101d4de51fc3a0d4f8d7e34"
MODULE = "examples/ordered-aggregation/src/aggregation.spx"


def validation(distinct, capacity):
    api = 'use function @id("ordered.aggregation.validate") from ordered.aggregation as validate;\n'
    expected = 0 if distinct <= capacity else 2
    return api + STUDY["entry"](f"""    let mut keys = vec_with_capacity<i64>(64usize);
    let mut i = 0usize;
    while i < 64usize {{
        keys = vec_push<i64>(keys, i64_from_usize(i % {distinct}usize));
        i = i + 1usize;
        0
    }}
    let status = validate(keys, 64usize, {capacity}usize);
    if status == {expected} {{ 0 }} else {{ 1 }}
""")


def main(work):
    old = work / "original.spx"
    old.write_bytes(subprocess.check_output(
        ["git", "show", f"{BASE}:{MODULE}"], cwd=STUDY["ROOT"], timeout=20,
    ))
    measure = STUDY["measure"]
    for name, distinct, capacity in [("unique", 64, 64), ("repeat", 8, 8), ("reject", 64, 8)]:
        source = validation(distinct, capacity)
        for label, library in [("before", old), ("after", MODULE)]:
            case = f"map-{name}-{label}"
            measure(work / case, case, library, source)
    for label, library in [("before", old), ("after", MODULE), ("loop", MODULE)]:
        case = f"map-build-{label}"
        measure(work / case, case, library, STUDY["aggregate"](64, 0, label == "loop"))


if __name__ == "__main__":
    with TemporaryDirectory() as folder:
        main(Path(folder))
