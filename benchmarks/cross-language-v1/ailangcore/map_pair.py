"""Replay paired map entries and count work in generated SEMAPRAX Wasm hosts."""

import argparse
import json
from pathlib import Path
import platform
import shutil
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import map_study as ai  # noqa: E402

s, e, require = ai.s, ai.e, ai.require
AI_PIN = "3a49b63f0a152db12852eae65173f588b7cf9eb142f3e24c067b5e86ad0afdd4"
SIZES = {
    "ordered": (1000, 10000, 65536),
    "mixed": (1000, 10000),
    "reverse": (1000, 10000),
}
CAPACITY_JS = """
import {readFileSync} from "node:fs";
import {instantiateBytes, semanticStatus} from "./web/semaprax.js";
const {instance}=await instantiateBytes(readFileSync("web/app.wasm"));
try {instance.exports.semaprax_main();throw Error("unexpected success");}
catch(e) {
 const status=semanticStatus(e);
 if (!status || status.domain_id!=="semaprax.map.v2" || status.code!==3) throw e;
 console.log(status.domain_id+"/"+status.code);
}
"""


def entry(name):
    pairs, query, value = ai.CASES[name]
    model = dict(pairs)
    match query:
        case ("count",):
            answer = "i64_from_usize(map_len(m))"
            expected = len(model)
        case ("has", key):
            answer = f'if map_has(m, "{key}") {{ 1 }} else {{ 0 }}'
            expected = int(key in model)
        case ("get", key, default):
            answer = f'map_get_or(m, "{key}", {default})'
            expected = model.get(key, default)
        case _:
            raise ValueError("unrecognized query")
    require(expected == value, "answer drift")
    mutable = "mut " if pairs else ""
    puts = "".join(f'    m = map_set(m, "{key}", {n});\n' for key, n in pairs)
    return (
        """module index;

@id("index.answer")
record Answer {
    @id("index.value")
    value: i64,
}

@id("app.main")
fn main() -> i64
{
    let %sm = map_new(%dusize);
%s    let answer = Answer { value: %s };
    answer.value
}
"""
        % (mutable, len(pairs), puts, answer)
    ).encode()


def bulk(order, size):
    # 7919 is coprime to both mixed workload sizes. All orders build the
    # same dictionary and end with the same replacement and traversal.
    key = {"ordered": "i", "mixed": f"i * 7919 % {size}", "reverse": f"{size - 1} - i"}[
        order
    ]
    return (
        (e.HERE / "ordered.spx")
        .read_text()
        .replace("1000usize", f"{size}usize")
        .replace("i < 1000 {", f"i < {size} {{")
        .replace(", 999,", f", {size - 1},")
        .replace("let k = i;", f"let k = {key};")
        .encode()
    )


def build(compiler, folder, raw):
    folder.mkdir()
    path = folder / "app.spx"
    path.write_bytes(raw)

    def cli(*args):
        return s.invoke([compiler, *args], folder)

    graph = s.digest(cli("graph", "app.spx"))
    cli("fmt", "app.spx")
    cli("fmt", "app.spx", "--check")
    require(
        raw == path.read_bytes() and graph == s.digest(cli("graph", "app.spx")),
        ("round trip", path.read_bytes()[:400]),
    )
    for target in ("native", "web"):
        cli("build", "app.spx", "--target", target, "-o", target)
    return dict(
        graph=graph,
        artifacts={
            f: e.file_info(folder / f)
            for f in ("native", "web/app.wasm", "web/semaprax.js")
        },
    )


def paired(args, base, enc):
    path = e.HERE / "maps.json"
    require(s.pin(path) == AI_PIN, "SDK replay drift")
    archive = json.loads(path.read_bytes())
    out = {}
    for name, (_, _, value) in ai.CASES.items():
        other = archive["cases"][name]
        require(
            other["source"]["text"].encode() == ai.source(name)
            and other["expected"] == value,
            "pair mismatch",
        )
        require(
            all(
                other["runs"][host]
                == dict(exit=value % 256, stdout=e.ai(value), stderr="")
                for host in ("nativeVM", "wasi", "emscripten")
            ),
            "VM mismatch",
        )
        raw = entry(name)
        work = base / name
        record = build(args.compiler, work, raw)
        shutil.copyfile(e.HERE / "invoke.mjs", work / "invoke.mjs")
        commands = {
            "interpreter": [args.compiler, "run", "app.spx"],
            "native": ["./native"],
            "web": [args.node, "invoke.mjs", "spx"],
        }
        runs = {
            k: e.observation(cmd, work, 0, f"{value}\n")[0]
            for k, cmd in commands.items()
        }
        out[name] = dict(
            **record,
            source=dict(text=raw.decode(), **s.costs(raw, enc)),
            expected=value,
            runs=runs,
        )
    return out


def validate_work(order, size, before, after):
    require(before["get"] == after["get"], "lookup drift")
    require(after["replace"] <= before["replace"] + 1, "replacement regression")
    if order == "mixed":
        require(
            abs(after["build"] - before["build"]) * 100 <= before["build"],
            "mixed work drift",
        )
    elif order == "ordered":
        require(
            before["build"] > size
            and after["build"] == size - 1
            and after["replace"] == 1,
            "ordered regression",
        )
    else:
        # The second descending key compares against the only entry.
        # Subsequent first-key insertions need one comparison each.
        require(
            order == "reverse"
            and before["build"] > size
            and after["build"] == size - 1,
            "reverse regression",
        )


def count(args, root, order, size):
    raw = bulk(order, size)
    want = size * (size - 1) - (size - 1) - 5
    results = {}
    for label, compiler in (("before", args.baseline), ("after", args.compiler)):
        folder = root / f"{order}-{size}-{label}"
        row = build(compiler, folder, raw)
        row["native"] = e.observation(["./native"], folder, 0, f"{want}\n")[0]
        if size == 1000:
            row["interpreter"] = e.observation(
                [compiler, "run", "app.spx"], folder, 0, f"{want}\n"
            )[0]
        shutil.copyfile(e.HERE / "map_work.mjs", folder / "map_work.mjs")
        stats = json.loads(s.invoke([args.node, "map_work.mjs", str(size)], folder))
        require(
            stats["value"] == str(want)
            and all(
                type(stats[k]) is int and stats[k] > 0
                for k in ("get", "build", "replace")
            ),
            "measurement",
        )
        results[label] = dict(**row, work=stats)
    a, b = results.values()
    require(
        a["graph"] == b["graph"]
        and a["artifacts"]["web/app.wasm"] == b["artifacts"]["web/app.wasm"],
        "semantic input or core module changed",
    )
    validate_work(order, size, a["work"], b["work"])
    return dict(source=s.digest(raw), **results)


def capacity(args, base):
    folder = base / "limit"
    row = build(args.compiler, folder, bulk("ordered", 100000))
    outcome = json.loads(
        s.invoke([args.compiler, "run", "app.spx", "--json"], folder, status=1)
    )["payload"]["outcome"]
    require(
        outcome["kind"] == "failed"
        and outcome["status"]["domain_id"] == "semaprax.map.v2"
        and outcome["status"]["code"] == 3,
        "wrong capacity failure",
    )
    native = e.observation(
        ["./native"],
        folder,
        73,
        "",
        err="SEMAPRAX operation failure: semaprax.map.v2/3\n",
    )[0]
    web = e.observation(
        [args.node, "--input-type=module", "-e", CAPACITY_JS],
        folder,
        0,
        "semaprax.map.v2/3\n",
    )[0]
    return dict(**row, interpreter=outcome, native=native, web=web)


def pins(args):
    return dict(
        baseline=s.pin(args.baseline),
        compiler=s.pin(args.compiler),
        node=s.pin(args.node),
        system=platform.system(),
        machine=platform.machine(),
        release=platform.release(),
        tokenizer=s.tiktoken.__version__,
        python=s.pin(Path(sys.executable)),
        drivers={
            p: s.pin(e.HERE / p)
            for p in (
                "map_pair.py",
                "map_study.py",
                "maps.json",
                "ordered.spx",
                "map_work.mjs",
                "invoke.mjs",
                "execution.py",
                "study.py",
            )
        },
    )


def study(args):
    tools = pins(args)
    require(tools["baseline"] != tools["compiler"], "identical compilers")
    enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        pairs = paired(args, base, enc)
        limit = capacity(args, base)
        work = {
            f"{order}:{n}": count(args, base, order, n)
            for order, sizes in SIZES.items()
            for n in sizes
        }
    require(tools == pins(args), "inputs changed")
    return dict(
        schema="semaprax.map-comparison.v1",
        tools=tools,
        pairs=pairs,
        limit=limit,
        work=work,
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for k in ("compiler", "baseline", "node", "scratch", "verify"):
        parser.add_argument("--" + k, type=Path, required=k != "verify")
    args = parser.parse_args()
    require(
        all(p is None or p.is_absolute() for p in vars(args).values()),
        "absolute paths required",
    )
    report = s.encode(study(args)) + b"\n"
    require(len(report) <= 65536, "report limit")
    if args.verify:
        with args.verify.open("rb") as f:
            require(f.read(65537) == report, "replay mismatch")
    sys.stdout.buffer.write(report)


if __name__ == "__main__":
    main()
