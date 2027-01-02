"""Small matched collection probes. Use a private scratch directory and trusted tools."""

import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
SPX = Path(os.environ["SPX"]).resolve()
CAPTURE = Path(os.environ["CAPTURE"]).resolve()


def command(work, *args):
    p = subprocess.run(args, cwd=work, capture_output=True, timeout=100, text=True)
    if p.returncode:
        raise RuntimeError((args, p.returncode, p.stdout[-800:], p.stderr[:1500]))
    return p.stdout.strip()


def flat(direct):
    source = (ROOT / "std/list/src/tests.spx").read_text()
    callbacks = source[source.index('@id("std.list.tests.group_width")'):source.index('@id("std.list.tests.group_cases")')]
    api = """use type @id("std.list.expansion") from std.list as Expansion;
use function @id("std.list.take_flat_map") from std.list as take_flat_map;
"""
    # Both programs check every output and both visit counts. The last width
    # would trap. No iteration of the control calls the library helper.
    setup = """    let items = vec_of<i64>(0, 2, 9223372036854775807, -99);
    let count = 64usize;
"""
    if direct:
        body = """    let mut output = vec_with_capacity<i64>(count);
    let mut visited = 0usize;
    let mut used = 0usize;
    while visited < vec_len<i64>(items) && used < count {
        let v = vec_get<i64>(items, visited);
        let width = group_width(v, count - used);
        visited = visited + 1usize;
        let mut j = 0usize;
        while used < count && i64_from_usize(j) < width {
            let item = group_item(v, j);
            output = vec_push<i64>(output, item);
            used = used + 1usize;
            j = j + 1usize;
            0
        }
        0
    }
    check_values(output, visited, used)
"""
    else:
        body = """    let batch = take_flat_map(items, count, group_width, group_item);
    if batch.status == 1 { check_values(batch.values, batch.visited, batch.emitted) } else { 3 }
"""
    check = """
@id("app.check")
fn check_values(values: borrow Vec<i64>, visits: usize, calls: usize) -> i64
{
    let mut i = 0usize;
    let mut ok = visits == 3usize && calls == 64usize && vec_len<i64>(values) == 64usize;
    while i < 64usize {
        let expected = if i < 2usize { 20 + i64_from_usize(i) } else { i64_from_usize(i) - 2 };
        ok = ok && vec_get<i64>(values, i) == expected;
        i = i + 1usize;
        0
    }
    if ok { 0 } else { 1 }
}
"""
    return api + callbacks + check + entry(setup + body)


def entry(body):
    return '\n@id("app.main")\nfn main() -> i64\n{\n' + body + '}\n'


def aggregate(n, extra, direct):
    api = """use type @id("ordered.aggregation.outcome") from ordered.aggregation as Outcome;
use function @id("ordered.aggregation.build") from ordered.aggregation as build;
@id("app.plus")
fn plus(previous: i64, current: i64) -> i64 { previous + current }

@id("app.check")
fn check_values(m: borrow Map<i64, i64>, n: usize, extra: usize) -> i64 {
    let mut ok = map_len(m) == n;
    let mut i = 0usize;
    while i < n {
        let expected = 1 + i64_from_usize(extra / n) + if i < extra % n { 1 } else { 0 };
        ok = ok && map_key_at(m, i) == i64_from_usize(i) && map_value_at(m, i) == expected;
        i = i + 1usize;
        0
    }
    if ok { 0 } else { 1 }
}
"""
    setup = f"    let n = {n}usize;\n    let extra = {extra}usize;\n" + """
    let mut keys = vec_with_capacity<i64>(n + extra);
    let mut values = vec_with_capacity<i64>(n + extra);
    let mut i = 0usize;
    while i < n + extra {
        keys = vec_push<i64>(keys, i64_from_usize(i % n));
        values = vec_push<i64>(values, 1);
        i = i + 1usize;
        0
    }
"""
    if direct:
        body = """    let mut m: Map<i64, i64> = map_new(n);
    let mut j = 0usize;
    while j < vec_len<i64>(keys) {
        let key = vec_get<i64>(keys, j);
        let value = vec_get<i64>(values, j);
        let next = if map_has(m, key) { plus(map_get_or(m, key, 0), value) } else { value };
        m = map_set(m, key, next);
        j = j + 1usize;
        0
    }
    check_values(m, n, extra)
"""
    else:
        body = """    let built = build(keys, values, n, plus);
    if built.status == 0 { check_values(built.values, n, extra) } else { 2 }
"""
    return api + entry(setup + body)


def measure(work, name, library, source):
    src = work / "app/src"
    src.mkdir(parents=True)
    shutil.copyfile(ROOT / library, src / "lib.spx")
    shutil.copyfile(ROOT / "benchmarks/cross-language-v1/ailang/pipeline/bundled/src/tests.spx", src / "tests.spx")
    offset = source.index("@id(", source.rfind(" from "))
    source = source[:offset] + "permit { process.stdout.write }\n" + source[offset:]
    (src / "main.spx").write_text("module app;\n" + source)
    (work / "app/semaprax.toml").write_text('''schema = "semaprax.project.v1"
name = "app"
entry = "app"
sources = ["src/lib.spx", "src/main.spx", "src/tests.spx"]
web_exports = ["app.main"]
tests = ["consumer.tests"]
''')
    command(work, SPX, "fmt", "app")
    if (src / "lib.spx").read_bytes() != (ROOT / library).read_bytes():
        raise ValueError("library changed on round trip")
    profile = command(work, CAPTURE)
    native = work / "native.c"
    raw = native.read_text()
    marker = "static int spx_collection_integer_order_v2(const void *entry, const void *key) {"
    if name.startswith("map") and raw.count(marker) != 1:
        raise ValueError("integer comparison helper changed")
    native.write_text(raw.replace(marker, marker + " ++comparisons;"))
    (work / "driver.c").write_text('''static unsigned long long comparisons;
#define main measured
#include "heap.c"
#undef main
int main(void) {
    int code = measured();
    printf("%llu\\n", comparisons);
    return code;
}
''')
    command(work, "cc", "-std=c11", "-O1", "-I", work, "-I", ROOT / "examples/json-column",
            "-I", ROOT / "tests/native_owned_utf8_settlement_v1", "driver.c", "-o", "driver")
    counted = command(work, work / "driver").split()
    command(work, SPX, "build", "app", "--target", "web", "-o", work / "web")
    web = command(work, "node", HERE / "probe.mjs", work / "web")
    print(name, profile, *counted, web, flush=True)


if __name__ == "__main__":
    with TemporaryDirectory() as folder:
        def case(name, library, source):
            if name.startswith(os.environ.get("CASE", "")):
                measure(Path(folder) / name, name, library, source)

        for direct in (False, True):
            kind = "loop" if direct else "helper"
            case("flat-" + kind, "std/list/src/list.spx", flat(direct))
            for n in (8, 64):
                for extra in (8, 64):
                    case(f"map-{kind}-{n}-{extra}", "examples/ordered-aggregation/src/aggregation.spx",
                         aggregate(n, extra, direct))
