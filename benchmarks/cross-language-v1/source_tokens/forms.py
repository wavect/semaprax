"""Count one program per task in its short and its explicit spelling.

Every program is run on the interpreter, as a native executable and as a Web
package before it is counted. Competitor counts come from the receipts of the
earlier studies. No network access.
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
SUITE = HERE.parent
sys.path[:0] = [str(SUITE / "kodo"), str(SUITE / "repair_context")]
from collection_pairs import oracle, vectors  # noqa: E402
from audit_pairs import scalar_value  # noqa: E402
from common import (  # noqa: E402
    PINNED_TOKENIZERS,
    TokenCounter,
    compiler_argv,
    compiler_identity,
    sha256,
)
from measure import algorithm  # noqa: E402
from measure_source import cost, require  # noqa: E402
from scalar_alternatives.matched import INPUTS  # noqa: E402
from verify import FUNCTIONS, PIN, TASKS, file_sha, upstream  # noqa: E402

METRICS = ("bytes", *PINNED_TOKENIZERS)
FORMS = ("explicit", "explicit_compact", "short", "short_tight", "short_auto_ids")
ID_LINE = re.compile(r'@id\("[^"\n]+"\)\n')
MAIN = re.compile(r"fn main\(\) -> i64 \{\n(.*)\n\}\n\Z", re.S)
REVISIONS = {
    "kodo": "rfunix/kodo " + PIN,
    "thera": "thera-lang/thera f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592",
    "ailangcore": "AiLangCore/AiLang 4d7b14311bff60a00511b48781fe965795a8fd64",
    "ailang": "sunholo-data/ailang 154bc3aa5df701f331cfe7da7e44038e5060b26a",
}


def receipt(name):
    return json.loads((SUITE / name).read_bytes())


def plain(record):
    return {key: record[key] for key in METRICS}


def vector(name, items):
    kind = "" if items else ": Vec<i64>"
    return f"let {name}{kind} = [{', '.join(map(str, items))}];"


def collection_main(task, args, index=None):
    """The shortest accepted entry point for one Kōdo collection input."""
    name = vectors.NAMES[task]
    if task == "v016":
        return [f"{name}({args[0]}, {args[1]})"]
    last = "out.len() as i64" if index is None else f"out[{index}]"
    if task == "v019":
        if args[0]:
            return [f"let out = {name}({args[0]}, {len(args[0])}usize);", last]
        return [vector("values", []), f"let out = {name}(values, 0usize);", last]
    if task == "v020":
        lines = [vector("left", args[0]), vector("right", args[1])]
        return [*lines, f"let out = {name}(left, right);", last]
    rest = {"v014": "{}", "v017": "{}usize", "v018": "{}"}.get(task)
    extra = "" if rest is None else ", " + rest.format(args[1])
    return [vector("values", args[0]), f"{name}(values{extra})"]


def with_main(source, lines):
    body = "\n".join("    " + line for line in lines)
    changed, count = MAIN.subn(
        lambda _: "fn main() -> i64 {\n" + body + "\n}\n", source
    )
    require(count == 1, "one short main expected")
    return changed


def kodo_rows():
    """Yield (task, counted program, expected, recorded pair) per matched input."""
    scalar = iter(receipt("kodo/scalar_alternatives/local-matched.json")["rows"])
    lists = iter(receipt("kodo/scalar_alternatives/local-collections.json")["rows"])
    for slug, name in zip(TASKS, FUNCTIONS, strict=True):
        for args in INPUTS[name]:
            call = f"{name}({', '.join(map(str, args))})"
            old = next(scalar)
            require(old["call"] == call, "scalar receipt drift")
            yield slug[:4], [call], scalar_value(call, name), old, []
    for task, (_, cases) in vectors.TASKS.items():
        for args in cases:
            old = next(lists)
            require(old["task"] == task and old["input"] == list(args), "list drift")
            want = oracle(task, args)
            more = [
                (collection_main(task, args, i), value)
                for i, value in enumerate(want[1:])
            ]
            yield task, collection_main(task, args), want[0], old, more
    require(next(scalar, None) is next(lists, None) is None, "unused receipt rows")


def programs():
    """Every program as (suite, task, file, main lines, expected, recorded, extra)."""
    for task, lines, want, old, more in kodo_rows():
        recorded = {"kodo": plain(old["kodo"]), "semaprax_before": plain(old["semaprax"])}
        yield "kodo", task, "kodo_" + task, lines, want, recorded, more
    thera = receipt("thera/canonical.json")["cases"]
    for task, want in dict(
        bucket=2, clip=21, factorial=720, gcd=12, guarded=0, squares=285
    ).items():
        row = thera[task]
        require(row["expected"] == {"returned": str(want)}, "Thera receipt drift")
        recorded = {
            "thera": plain(row["thera"]),
            "thera_tight": plain(row["thera_compact"]),
            "semaprax_before": plain(row["canonical"]),
        }
        yield "thera", task, "thera_" + task, None, want, recorded, []
    row = receipt("ailangcore/execution.json")["cases"]["7"]["source"]
    recorded = {"ailangcore": plain(row[".aos"]), "semaprax_before": plain(row[".spx"])}
    yield "ailangcore", "sum", "ailangcore_sum", None, 28, recorded, []
    maps = receipt("ailangcore/maps.json")["cases"]
    for task, row in receipt("ailangcore/map_pair.json")["pairs"].items():
        recorded = {
            "ailangcore": plain(maps[task]["source"]),
            "semaprax_before": plain(row["source"]),
        }
        name = "ailangcore_map_" + task
        yield "ailangcore", "map_" + task, name, None, row["expected"], recorded, []
    for task, row in receipt("ailangcore/text.json")["cases"].items():
        if task in ("astral", "past"):
            continue  # The recorded AiLang program does not build at that revision.
        source = row["source"]
        recorded = {
            "ailangcore": plain(source["app.aos"]),
            "semaprax_before": plain(source["app.spx"]),
        }
        name = "ailangcore_text_" + task
        yield "ailangcore", "text_" + task, name, None, row["expected"], recorded, []
    yield "ailang", "calendar", "ailang_calendar", None, 28, {}, []


def tight(source):
    """Drop spaces that separate no words. Only for these sources."""
    # `Vec<i64> =` keeps its space, because `>=` is one token.
    gap = r"(?<!\w) +(?!=)|(?<!>) +(?!\w)"
    lines = (re.sub(gap, "", x) for x in source.splitlines())
    return "\n".join(x for x in lines if x) + "\n"


class Engines:
    def __init__(self, compiler, node, work):
        self.compiler, self.node, self.work = compiler, node, work

    def call(self, *argv):
        done = subprocess.run(
            [str(x) for x in argv],
            cwd=self.work,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=120,
            env={"PATH": os.defpath, "LC_ALL": "C", "TMPDIR": str(self.work)},
        )
        detail = done.stderr[:600].decode(errors="replace")
        require(done.returncode == 0, f"{argv[1:]}: {detail}")
        return done.stdout

    def format(self, source, *flags):
        with tempfile.TemporaryDirectory(dir=self.work) as name:
            path = Path(name) / "form.spx"
            path.write_text(source)
            self.call(self.compiler, "fmt", *flags, path)
            self.call(self.compiler, "fmt", *flags, path, "--check")
            return path.read_text()

    def run(self, source, want, *engines):
        """Check every engine and return the number of executions."""
        with tempfile.TemporaryDirectory(dir=self.work) as name:
            here = Path(name)
            file = here / "app.spx"
            file.write_text(source)
            build = (self.compiler, "build", file, "--target")
            for engine in engines:
                if engine == "interpreter":
                    out = self.call(self.compiler, "run", file)
                elif engine == "native":
                    self.call(*build, "native", "-o", here / "app")
                    out = self.call(here / "app")
                else:
                    out = self.web(source, build, here / "web")
                require(out == f"{want}\n".encode(), f"{engine}: {out} is not {want}")
            require(file.read_text() == source, "source drift")
        return len(engines)

    def web(self, source, build, target):
        ids = re.findall(r'@id\("([^"]+)"\)\nfn main\(', source)
        entry = ids[0] if ids else "auto"
        # Two programs only call string helpers without a loop. The compiler
        # names this profile for them and refuses the plain package.
        extra = ()
        if re.search(r"^    string_len(_chars)?\(", source, re.M):
            require(ids, "the String profile exports a stable id")
            extra = ("--profile", "internal-strings-v1", "--export", entry)
        self.call(*build, "web", *extra, "-o", target)
        return self.call(self.node, HERE / "run_web.mjs", target, entry)


def check(engines, item):
    """Run one program in every form; return the texts and the execution count."""
    _, task, file, lines, want, _, more = item
    base = (HERE / "short" / (file + ".spx")).read_text()
    short = base if lines is None else with_main(base, lines)
    explicit = engines.format(short)
    texts = {
        "explicit": explicit,
        "explicit_compact": engines.format(explicit, "--compact"),
        "short": short,
        "short_tight": tight(short),
        "short_auto_ids": ID_LINE.sub("", short),
    }
    require(engines.format(texts["short_tight"]) == explicit, "layout changed")
    every = ("interpreter", "native", "web")
    runs = 0
    for form in ("explicit", "short"):
        runs += engines.run(texts[form], want, *every)
        for extra, value in more:
            text = with_main(base, extra)
            text = engines.format(text) if form == "explicit" else text
            runs += engines.run(text, value, *every)
    for form in ("explicit_compact", "short_tight"):
        runs += engines.run(texts[form], want, "interpreter")
    runs += engines.run(texts["short_auto_ids"], want, "interpreter", "native")
    print(task, want, "agrees", file=sys.stderr, flush=True)
    return texts, runs


def sub(pattern, new, flags=0):
    return lambda source: re.sub(pattern, new, source, flags=flags)


def chain(*steps):
    def apply(source):
        for step in steps:
            source = step(source)
        return source

    return apply


# Each entry rewrites the short program into the hypothetical one without the
# construct. Those texts are counted and never compiled.
CONSTRUCTS = {
    "stable_id_of_main": sub(ID_LINE.pattern + r"(?=fn main\()", ""),
    "stable_id_of_other_functions": sub(ID_LINE.pattern + r"(?!fn main\()", ""),
    "module_header": sub(r"\Amodule [^\n]+\n\n?", ""),
    "statement_semicolons": sub(r";(?=\n| \})", ""),
    "i64_type_name": sub(r"\bi64\b", "int"),
    "usize_literal_suffix": sub(r"(?<=\d)usize\b", ""),
    "parameter_mode": sub(r": (?:borrow|own) ", ": "),
    "main_result_type": sub(r"fn main\(\) -> i64", "fn main()"),
    "named_owner_for_borrowed_argument": chain(
        sub(r"    let values = (\[[^\n]*\]);\n    (\w+)\(values", r"    \2(\1"),
        sub(
            r"    let left = ([^\n]*);\n    let right = ([^\n]*);\n"
            r"    let out = merge_sorted\(left, right\)",
            r"    let out = merge_sorted(\1, \2)",
        ),
    ),
    "collection_capacity": chain(
        sub(r"vec_with_capacity<i64>\(.*\);", "[];"), sub(r"map_new\(\dusize\)", "map_new()")
    ),
    "mutable_copy_of_parameter": chain(
        sub(
            r"fn gcd\(a: i64, b: i64\)(.*)requires a > 0 && b > 0(.*)"
            r"    let mut x = a;\n    let mut y = b;\n",
            r"fn gcd(mut x: i64, mut y: i64)\1requires x > 0 && y > 0\2",
            re.S,
        ),
        sub(r"bubble_sort\(values: own", "bubble_sort(mut out: own"),
        sub(r"n == values\.len\(\)", "n == out.len()"),
        sub(r"    let mut out = values;\n", ""),
    ),
    "length_conversion": sub(r"(len\(\)|len\(m\)|low|\bi) as i64", r"\1"),
    "length_parameter_of_owned_vector": chain(
        sub(r", n: usize\) -> Vec", ") -> Vec"),
        sub(r"    requires n == values\.len\(\)\n", ""),
        sub(r"result\.len\(\) == n\n", "result.len() == values.len()\n"),
        sub(r"in 1usize\.\.n ", "in 1usize..out.len() "),
        sub(r"0usize\.\.n - end", "0usize..out.len() - end"),
        sub(r"\], 5usize\)", "])"),
    ),
    "overflow_bound_clauses": chain(
        sub(r"    requires n > -9223372036854775808\n", ""),
        sub(r" && a <= 9223372036854775807 - b", ""),
        sub(r" && \(a != -9223372036854775808 \|\| b != -1\)", ""),
        sub(r" && n <= 92", ""),
        sub(r"base >= 0 && base <= 10 && exp >= 0 && exp <= 18", "base >= 0 && exp >= 0"),
    ),
    "explicit_type_of_local": sub(r"(let (?:mut )?\w+): [^=\n]+ =", r"\1 ="),
    "function_result_type": sub(r"(\bfn (?!main)\w+\([^\n]*\)) -> i64", r"\1"),
}


def add(rows, key):
    return {metric: sum(row[key][metric] for row in rows) for metric in METRICS}


def function_costs(counter, kodo, sources):
    """The functions alone, without header and entry point, against Kōdo."""
    recorded = {
        case["task"][:4]: plain(case["samples"]["kodo_algorithm"])
        for case in receipt("kodo/local-tokens.json")["cases"]
    }
    slugs = {**{t[:4]: t for t in TASKS}, **{k: v[0] for k, v in vectors.TASKS.items()}}
    names = {**{t[:4]: n for t, n in zip(TASKS, FUNCTIONS)}, **vectors.NAMES}
    rows = []
    for task, slug in slugs.items():
        spec = json.loads(upstream(kodo, f"tasks/{slug}.json"))
        other = algorithm(upstream(kodo, spec["solution"]), names[task], True)
        row = {"task": task, "kodo": plain(cost(counter, other))}
        require(recorded.get(task, row["kodo"]) == row["kodo"], "Kōdo recount drift")
        row["kodo_source"] = "receipt" if task in recorded else "counted here"
        for form in ("explicit", "short", "short_auto_ids"):
            text = sources[f"kodo_{task}"][form]
            text = text.split("\n\n", 1)[1]
            end = re.search(r'\n(?:@id\("app\.main"\)\n)?fn main\(', text)
            row[form] = plain(cost(counter, text[: end.start()].encode()))
        rows.append(row)
    keys = ("kodo", "explicit", "short", "short_auto_ids")
    return {"rows": rows, "totals": {key: add(rows, key) for key in keys}}


def measure(args):
    counter = TokenCounter()
    pins = [counter.identity(name) for name in PINNED_TOKENIZERS]
    require(all(p["package_version"] == "0.12.0" for p in pins), "tokenizer version")
    ail = (SUITE / "ailang/calendar/calendar.ail").read_bytes()
    before = (SUITE / "ailang/calendar/calendar.spx").read_bytes()
    rows, first, executions = [], {}, 0
    with tempfile.TemporaryDirectory(dir=args.scratch) as name:
        work = Path(name).resolve()
        engines = Engines(compiler_argv(args.compiler)[0], args.node, work)
        identity = compiler_identity([engines.compiler], work, 30)
        with ThreadPoolExecutor(args.jobs) as pool:
            checked = list(pool.map(lambda item: check(engines, item), programs()))
        for (suite, task, file, lines, want, recorded, _), (texts, runs) in zip(
            programs(), checked, strict=True
        ):
            base = (HERE / "short" / (file + ".spx")).read_text()
            require(file in first or texts["short"] == base, f"{file}: first input")
            executions += runs
            if suite == "ailang":
                recorded = {
                    "ailang": plain(cost(counter, ail)),
                    "semaprax_before": plain(cost(counter, before)),
                }
            first.setdefault(file, texts)
            counted = {form: cost(counter, texts[form].encode()) for form in FORMS}
            rows.append(
                dict(suite=suite, task=task, main=lines, expected=want)
                | counted
                | {"recorded": recorded}
            )
        require(file_sha(args.compiler) == identity["executable_sha256"], "compiler drift")
    require(
        {path.stem for path in (HERE / "short").iterdir()} == set(first),
        "unused short program",
    )
    totals = {}
    for suite in REVISIONS:
        mine = [row for row in rows if row["suite"] == suite]
        totals[suite] = {"programs": len(mine)} | {f: add(mine, f) for f in FORMS}
        for key in mine[0]["recorded"]:
            totals[suite][key] = add([row["recorded"] for row in mine], key)
    constructs = {}
    for label, change in CONSTRUCTS.items():
        saved = {}
        for file, texts in first.items():
            old, new = texts["short"], change(texts["short"])
            if old != new:
                saved[file] = {
                    name: counter.count(old.encode(), name)
                    - counter.count(new.encode(), name)
                    for name in PINNED_TOKENIZERS
                }
        constructs[label] = {
            "programs": len(saved),
            "tokens": {
                name: sum(row[name] for row in saved.values())
                for name in PINNED_TOKENIZERS
            },
            "by_suite": {
                suite: sum(
                    row["o200k_base"]
                    for file, row in saved.items()
                    if file.startswith(suite + "_")
                )
                for suite in REVISIONS
            },
        }
    return {
        "schema": "semaprax.source-tokens.v1",
        "source_commit": args.source_commit,
        "compiler": identity,
        "tokenizers": pins,
        "competitor_revisions": REVISIONS,
        "rows": rows,
        "totals": totals,
        "functions": function_costs(counter, args.kodo, first),
        "constructs": constructs,
        "executions": executions,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "kodo", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--source-commit", required=True)
    parser.add_argument("--jobs", type=int, default=2)
    args = parser.parse_args()
    paths = (args.compiler, args.kodo, args.node, args.scratch)
    require(all(path.is_absolute() for path in paths), "absolute paths required")
    print(json.dumps(measure(args), sort_keys=True, indent=1))


if __name__ == "__main__":
    main()
