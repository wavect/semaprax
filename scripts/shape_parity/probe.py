#!/usr/bin/env python3
"""Compose value-yielding shapes and compare the engines on each program.

Every program holds one function `subject` whose value comes from two or three
nested shapes (match, if, if let, block, early exit, guard, call, `?`) of one
type, placed in one position (tail, let, argument, return, loop body). `main`
folds `subject` over a few inputs into one i64.

A program that `run` refuses at check is counted and skipped. Every other
program runs on the interpreter and with `--native`; value, output and exit
status must agree. Every `--web-every`-th accepted program is also built as a
web package and run three times in node, where the value must agree and the
host ledger of owned values must be empty after each run.

    probe.py --binary path/to/semaprax --out results-dir [--depth 2|3]
             [--sample N] [--seed S] [--web-every N] [--positions all|rotate]
             [--kinds i64,bool,string,point,bytes,vec]

The run is resumable: a program whose id is in `results.jsonl` is skipped.
Programs run one at a time.
"""
import argparse
import hashlib
import itertools
import json
import os
import random
import re
import shutil
import subprocess
import sys

PREAMBLE = '''module app.probe;

@id("p.point")
record Point {
    @id("p.point.x")
    x: i64,
    @id("p.point.y")
    y: i64,
}

@id("p.shape")
variant Shape {
    @id("p.shape.dot")
    Dot,
    @id("p.shape.box")
    Box {
        @id("p.shape.box.w")
        w: i64,
    },
    @id("p.shape.line")
    Line {
        @id("p.shape.line.l")
        l: i64,
    },
}

@id("p.half")
fn half(n: i64) -> Option<i64>
{
    if n % 2 == 0 { Some(n / 2) } else { None }
}

@id("p.parse")
fn parse(n: i64) -> Result<i64, i64>
{
    if n > 3 { Ok(n - 3) } else { Err(n) }
}

@id("p.read")
fn read(n: i64) -> Result<i64, string>
{
    if n > 3 { Ok(n - 3) } else { Err(string_concat("low ", string_from_i64(n))) }
}

@id("p.shape_of")
fn shape_of(n: i64) -> Shape
{
    if n % 3 == 0 { Shape::Dot } else { if n % 3 == 1 { Shape::Box { w: n } } else { Shape::Line { l: n + 1 } } }
}
'''

# name -> (source type, pass-through helper, digest helper, leaves, faulting leaf)
TYPES = {
    "i64": ("i64", '''@id("p.pass")
fn pass(v: i64) -> i64
{
    v
}
''', '''@id("p.digest")
fn digest(v: i64) -> i64
{
    v
}
''', ["{v} + 1", "{v} * 2", "7"], "100 / ({v} - 4)"),
    "bool": ("bool", '''@id("p.pass")
fn pass(v: bool) -> bool
{
    v
}
''', '''@id("p.digest")
fn digest(v: bool) -> i64
{
    if v { 1 } else { 0 }
}
''', ["{v} > 2", "true", "{v} % 2 == 0"], "100 / ({v} - 4) > 30"),
    "string": ("string", '''@id("p.pass")
fn pass(v: string) -> string
{
    v
}
''', '''@id("p.digest")
fn digest(v: string) -> i64
{
    string_len(v)
}
''', ['"lit"', "string_from_i64({v} * 100)", 'string_concat("n", string_from_i64({v}))'],
        "string_from_i64(100 / ({v} - 4))"),
    "point": ("Point", '''@id("p.pass")
fn pass(v: Point) -> Point
{
    v
}
''', '''@id("p.digest")
fn digest(v: Point) -> i64
{
    v.x * 10 + v.y
}
''', ["Point {{ x: {v}, y: 1 }}", "Point {{ x: 0, y: 2 }}", "Point {{ x: {v} + 1, y: {v} }}"],
        "Point {{ x: 100 / ({v} - 4), y: 3 }}"),
    "bytes": ("Bytes", '''@id("p.pass")
fn pass(v: own Bytes) -> Bytes
{
    v
}
''', '''@id("p.digest")
fn digest(v: own Bytes) -> i64
{
    let view = bytes_as_slice(v);
    if byte_len(view) == 3usize { 3 } else { 2 }
}
''', ["bytes_zeroed(3usize)", "bytes_zeroed(2usize)"], None),
    "vec": ("Vec<i64>", '''@id("p.pass")
fn pass(v: own Vec<i64>) -> Vec<i64>
{
    v
}
''', '''@id("p.digest")
fn digest(v: own Vec<i64>) -> i64
{
    vec_get<i64>(v, 0usize)
}
''', ["vec_of<i64>({v}, 1)", "vec_of<i64>(9)", "vec_of<i64>({v} + 2, {v}, 3)"],
        "vec_of<i64>(100 / ({v} - 4))"),
}

SHAPES = [
    "match_option", "match_option_none", "match_result", "match_owned", "match_variant",
    "match_scalar", "guard", "if", "if_else", "if_let", "block", "let_exit", "call", "try",
]
POSITIONS = ["tail", "let", "argument", "return", "loop"]
INPUTS = [0, 1, 2, 5, 6, 8, 12]


class Builder:
    def __init__(self, kind, position, shapes, fault):
        self.kind = kind
        self.position = position
        self.shapes = shapes
        self.fault = fault
        self.leaves = 0
        self.tries = "try" in shapes
        self.own_type = position in ("tail", "let", "return")

    def leaf(self, v):
        _, _, _, leaves, faulting = TYPES[self.kind]
        self.leaves += 1
        if self.fault and faulting and self.leaves == 2:
            return faulting.format(v=v)
        return leaves[(self.leaves - 1) % len(leaves)].format(v=v)

    def exit_value(self, v):
        value = self.leaf(v) if self.own_type else "0 - 5"
        return f"Ok({value})" if self.tries else value

    def build(self, shapes, v, d):
        if not shapes:
            return self.leaf(v)
        kind, rest = shapes[0], shapes[1:]
        if kind == "match_option":
            inner = self.build(rest, f"h{d}", d + 1)
            return f"match half({v}) {{ Some(h{d}) => {inner}, None => {self.leaf(v)}, }}"
        if kind == "match_option_none":
            other = self.leaf(f"h{d}")
            return f"match half({v}) {{ Some(h{d}) => {other}, None => {self.build(rest, v, d + 1)}, }}"
        if kind == "match_result":
            inner = self.build(rest, f"a{d}", d + 1)
            return f"match parse({v}) {{ Ok(a{d}) => {inner}, Err(e{d}) => {self.leaf(f'e{d}')}, }}"
        if kind == "match_owned":
            inner = self.build(rest, f"a{d}", d + 1)
            other = f"m{d}" if self.kind == "string" else self.leaf(v)
            return f"match read({v}) {{ Ok(a{d}) => {inner}, Err(m{d}) => {other}, }}"
        if kind == "match_variant":
            inner = self.build(rest, f"w{d}", d + 1)
            return (f"match shape_of({v}) {{ Shape::Dot => {self.leaf(v)}, Shape::Box {{ w: w{d} }} => {inner}, "
                    f"Shape::Line {{ l: l{d} }} => {self.leaf(f'l{d}')}, }}")
        if kind == "match_scalar":
            inner = self.build(rest, f"k{d}", d + 1)
            return f"match {v} {{ 0 => {self.leaf(v)}, k{d} if k{d} > 4 => {inner}, _ => {self.leaf(v)}, }}"
        if kind == "guard":
            inner = self.build(rest, f"g{d}", d + 1)
            return (f"match half({v}) {{ Some(g{d}) if g{d} > 2 => {inner}, Some(g{d}) => {self.leaf(f'g{d}')}, "
                    f"None => {self.leaf(v)}, }}")
        if kind == "if":
            inner = self.build(rest, v, d + 1)
            return f"if {v} > 4 {{ {inner} }} else {{ {self.leaf(v)} }}"
        if kind == "if_else":
            other = self.leaf(v)
            return f"if {v} > 4 {{ {other} }} else {{ {self.build(rest, v, d + 1)} }}"
        if kind == "if_let":
            inner = self.build(rest, f"i{d}", d + 1)
            return f"if let Some(i{d}) = half({v}) {{ {inner} }} else {{ {self.leaf(v)} }}"
        if kind == "block":
            return f"{{ let t{d} = {v} + 1; {self.build(rest, f't{d}', d + 1)} }}"
        if kind == "let_exit":
            leave = self.exit_value(v)
            inner = self.build(rest, f"x{d}", d + 1)
            return (f"{{ let x{d} = if let Some(y{d}) = half({v}) {{ y{d} }} else {{ return {leave}; }}; "
                    f"{inner} }}")
        if kind == "call":
            return f"pass({self.build(rest, v, d + 1)})"
        if kind == "try":
            return f"{{ let q{d} = parse({v})?; {self.build(rest, f'q{d}', d + 1)} }}"
        raise ValueError(kind)

    def source(self):
        name, passer, digest, _, _ = TYPES[self.kind]
        result = name if self.own_type else "i64"
        wrap = (lambda e: f"Ok({e})") if self.tries else (lambda e: e)
        if self.position == "tail":
            body = "    " + wrap(self.build(self.shapes, "n", 1))
        elif self.position == "let":
            body = f"    let v = {self.build(self.shapes, 'n', 1)};\n    {wrap('v')}"
        elif self.position == "argument":
            body = "    " + wrap(f"digest({self.build(self.shapes, 'n', 1)})")
        elif self.position == "return":
            body = f"    return {wrap(self.build(self.shapes, 'n', 1))};"
        else:
            body = ("    let mut total = 0;\n    for step in 0..3 {\n        let s = n + step;\n"
                    f"        let v = {self.build(self.shapes, 's', 1)};\n"
                    "        total = total + digest(v);\n    }\n    " + wrap("total"))
        declared = f"Result<{result}, i64>" if self.tries else result
        lines = []
        for index, value in enumerate(INPUTS):
            call = f"subject({value})"
            if self.tries:
                good = "digest(v)" if self.own_type else "v"
                lines.append(f"    let r{index} = match {call} {{ Ok(v) => {good}, Err(e) => 0 - e - 50, }};")
            elif self.own_type:
                lines.append(f"    let r{index} = digest({call});")
            else:
                lines.append(f"    let r{index} = {call};")
        total = " + ".join(f"r{index} * {index + 1}" for index in range(len(INPUTS)))
        return (f"{PREAMBLE}\n{passer}\n{digest}\n@id(\"p.subject\")\nfn subject(n: i64) -> {declared}\n{{\n{body}\n}}\n\n"
                f"@id(\"app.main\")\nfn main() -> i64\n{{\n" + "\n".join(lines) + f"\n    {total}\n}}\n")


WEB_PROBE = r"""import {readFile} from 'node:fs/promises';
import {instantiateBytes,semanticStatus} from './observed.mjs';
globalThis.live=0;
const {instance}=await instantiateBytes(await readFile('./app.wasm'),{maxOwnedByteEntries:16});
let first;
for(let repeat=0;repeat<3;repeat++){
  let observed;
  try{observed=`ok|${instance.exports.semaprax_main()}`}
  catch(error){const status=semanticStatus(error);if(status===null)throw error;observed=`fault|${status.domain_id}|${status.code}`}
  if(globalThis.live!==0)observed+=`|live owners ${globalThis.live}`;
  if(first===undefined)first=observed;else if(first!==observed)throw Error(`unstable ${first} ${observed}`);
}
process.stdout.write(first);
"""

# The host ledger of owned values: counted so that a leak shows after one run.
LEDGER = [("entries.set(token, owned);", "globalThis.live++;"), ("entries.delete(decoded.token);", "globalThis.live--;")]


def run(arguments, cwd, limit=120):
    try:
        done = subprocess.run(arguments, cwd=cwd, capture_output=True, text=True, timeout=limit)
        return done.returncode, done.stdout, done.stderr
    except subprocess.TimeoutExpired:
        return -999, "", "timeout"


def normal(text, name):
    return text.replace(name, "F")


def observed(code, stdout, stderr, name):
    """What an engine showed. Each engine heads a language fault with its own
    first line, so a fault is its status and the indented fault, operand and
    source lines."""
    text = normal(stdout, name), normal(stderr, name)
    if code == 1 and "  fault: " in text[1]:
        return code, text[0], "\n".join(line for line in text[1].splitlines() if line.startswith("  ")
                                        and not line.startswith("  located by"))
    return code, text[0], text[1]


def signature(text):
    text = re.sub(r"\d+", "N", text.strip().splitlines()[0] if text.strip() else "")
    return text[:160]


def plan(depth, sample, seed, positions, kinds):
    chosen = []
    combos = list(itertools.product(SHAPES, repeat=depth))
    cases = [(kind, shapes) for shapes in combos for kind in kinds]
    rng = random.Random(seed)
    if sample and sample < len(cases):
        cases = rng.sample(cases, sample)
    for number, (kind, shapes) in enumerate(cases):
        where = POSITIONS if positions == "all" else [POSITIONS[rng.randrange(len(POSITIONS))]]
        for position in where:
            chosen.append((kind, position, shapes, number % 4 == 3))
    return chosen


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--depth", type=int, default=2)
    parser.add_argument("--sample", type=int, default=0)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--web-every", type=int, default=10)
    parser.add_argument("--positions", default="rotate")
    parser.add_argument("--kinds", default=",".join(TYPES))
    parser.add_argument("--print", help="kind:position:shape,shape[:fault] prints one program")
    options = parser.parse_args()
    if options.print:
        parts = options.print.split(":")
        print(Builder(parts[0], parts[1], tuple(parts[2].split(",")), len(parts) > 3).source())
        return
    os.makedirs(options.out, exist_ok=True)
    log = os.path.join(options.out, "results.jsonl")
    done = set()
    if os.path.exists(log):
        with open(log) as handle:
            done = {json.loads(line)["id"] for line in handle}
    work = os.path.join(options.out, "work")
    os.makedirs(work, exist_ok=True)
    accepted = 0
    with open(log, "a") as handle:
        for kind, position, shapes, fault in plan(options.depth, options.sample, options.seed, options.positions,
                                                 options.kinds.split(",")):
            label = f"{kind}:{position}:{','.join(shapes)}" + (":fault" if fault else "")
            if label in done:
                continue
            source = Builder(kind, position, shapes, fault).source()
            name = "p" + hashlib.sha256(label.encode()).hexdigest()[:10] + ".spx"
            path = os.path.join(work, name)
            with open(path, "w") as out:
                out.write(source)
            record = {"id": label}
            code, stdout, stderr = run([options.binary, "run", name], work)
            if "error[SPX-" in stderr or "error[SPX-" in stdout:
                found = re.search(r"error\[(SPX-[A-Z0-9]+)\]", stdout + stderr)
                record.update(state="refused", code=found.group(1))
                os.remove(path)
            else:
                accepted += 1
                interpreter = observed(code, stdout, stderr, name)
                code, stdout, stderr = run([options.binary, "run", name, "--native"], work)
                native = observed(code, stdout, stderr, name)
                record.update(state="same" if interpreter == native else "differs", interpreter=interpreter[0])
                if interpreter != native:
                    record.update(native=native[0], cause=signature(native[2] or native[1]),
                                  interpreter_output=(interpreter[1] + interpreter[2])[-300:],
                                  native_output=(native[1] + native[2])[-300:])
                if options.web_every and accepted % options.web_every == 0:
                    package = os.path.join(work, "web")
                    shutil.rmtree(package, ignore_errors=True)
                    code, stdout, stderr = run([options.binary, "build", name, "--target", "web", "-o", "web"], work)
                    if code != 0:
                        record.update(web="build", web_cause=signature(stderr or stdout))
                    else:
                        with open(os.path.join(package, "semaprax.js")) as runtime:
                            text = runtime.read()
                        # A package without owned values has a runtime without the ledger.
                        if all(text.count(statement) == 1 for statement, _ in LEDGER):
                            for statement, count in LEDGER:
                                text = text.replace(statement, f"{statement} {count}")
                        else:
                            record.update(ledger="absent")
                        with open(os.path.join(package, "observed.mjs"), "w") as out:
                            out.write(text)
                        with open(os.path.join(package, "probe.mjs"), "w") as out:
                            out.write(WEB_PROBE)
                        code, stdout, stderr = run(["node", "probe.mjs"], package)
                        expected = (f"ok|{interpreter[1].strip().splitlines()[-1]}"
                                    if interpreter[0] == 0 and interpreter[1].strip() else "fault")
                        agrees = code == 0 and (stdout == expected or (expected == "fault" and stdout.startswith("fault|")))
                        record.update(web="same" if agrees else "differs")
                        if not agrees:
                            record.update(web_output=(stdout + stderr)[-300:], web_expected=expected)
                if record["state"] == "same" and record.get("web", "same") == "same":
                    os.remove(path)
                else:
                    record["file"] = name
            handle.write(json.dumps(record) + "\n")
            handle.flush()
    print("done", file=sys.stderr)


if __name__ == "__main__":
    main()
