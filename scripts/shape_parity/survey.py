#!/usr/bin/env python3
"""Build every accepted program of the repository for the Web and natively.

A program is a committed `.spx` file or a Rust string that starts with
`module `. One that `check` accepts must build into a Wasm module that node
validates and loads, and into C that the C compiler takes, or be refused with a
diagnostic. Everything else is a finding: an invalid module, a load error, a
panic, a C compiler error, a time limit.

    survey.py --binary path/to/semaprax --out results-dir [--projects]
              [--only-accepted older/results.jsonl]
    survey.py --report results-dir

Programs run one at a time, and none while the compiler is being built. The run is resumable: a program whose digest is in
`results.jsonl` is skipped. `--projects` builds the Project folders instead.
"""
import argparse
import ast
import collections
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys

from probe import yield_to_compile

REPO = pathlib.Path(__file__).resolve().parents[2]
RAW = re.compile(r'\br(#+)"(\s*(?://[^\n]*\n\s*)*module [a-z].*?)"\1', re.S)
PLAIN = re.compile(r'(?<![\w#])"(module [a-z](?:[^"\\]|\\.)*)"', re.S)
LOAD = r"""import {readFileSync, existsSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
const dir = process.argv[2];
const file = ['app.wasm', 'dist/app.wasm', 'module.wasm'].map(name => `${dir}/${name}`).find(existsSync);
if (!file) { console.log('no module'); process.exit(); }
const bytes = readFileSync(file);
if (!WebAssembly.validate(bytes)) {
  try { new WebAssembly.Module(bytes); } catch (error) { console.log('INVALID ' + error.message); }
  process.exit();
}
try {
  const runtime = await import(pathToFileURL(`${dir}/semaprax.js`));
  if (typeof runtime.instantiateBytes !== 'function') { console.log('valid, no instantiateBytes'); process.exit(); }
  await runtime.instantiateBytes(bytes, {clockMs: 0});
  console.log('loads');
} catch (error) { console.log(`LOAD ${error.constructor.name} ${error.message}`); }
process.exit();
"""


def tracked(pattern):
    names = subprocess.run(["git", "ls-files", "-z", pattern], cwd=REPO, capture_output=True, text=True).stdout
    return [name for name in names.split("\0") if name]


def programs():
    """(origin, text), each text once."""
    seen = set()

    def fresh(text):
        digest = hashlib.sha256(text.encode()).hexdigest()
        return digest not in seen and not seen.add(digest)

    for name in tracked("*.spx"):
        try:
            text = (REPO / name).read_text()
        except (UnicodeDecodeError, FileNotFoundError):
            continue
        if fresh(text):
            yield name, text
    for name in tracked("*.rs"):
        try:
            code = (REPO / name).read_text()
        except (UnicodeDecodeError, FileNotFoundError):
            continue
        found = [(match.start(), match[2]) for match in RAW.finditer(code)]
        for match in PLAIN.finditer(code):
            text = re.sub(r"\\\n\s*", "", match[1])
            text = re.sub(r"\\u\{([0-9a-fA-F_]+)\}", lambda m: chr(int(m[1].replace("_", ""), 16)), text)
            try:
                found.append((match.start(), ast.literal_eval('"""' + text.replace('"""', '\\"\\"\\"') + '"""')))
            except (SyntaxError, ValueError):
                pass
        for start, text in found:
            # The text of a `format!` without a field of its own.
            if "{{" in text and not re.search(r"(?<!\{)\{\w*\}(?!\})", text):
                text = text.replace("{{", "{").replace("}}", "}")
            if fresh(text):
                yield f"{name}:{code.count(chr(10), 0, start) + 1}", text


def projects():
    for name in tracked("*semaprax.toml"):
        yield name, None


def run(arguments, cwd, limit=60):
    try:
        done = subprocess.run(arguments, cwd=cwd, capture_output=True, text=True, errors="replace", timeout=limit,
                              stdin=subprocess.DEVNULL)
        return done.returncode, done.stdout + done.stderr
    except subprocess.TimeoutExpired:
        return -999, "TIME LIMIT"


def outcome(code, output):
    """`ok`, `refused CODE: message`, or what went wrong."""
    if code == 0:
        return "ok"
    line = next((line for line in output.splitlines() if "panicked" in line), None)
    if line:
        return "PANIC " + output[output.index(line):][:300]
    found = re.search(r"error\[(SPX-[A-Z]+\d+)\]: ([^\n]*)", output)
    if found and not re.search(r"\.c:\d+:\d+: |\bclang\b|\bld: |\blinker\b", output):
        return f"refused {found[1]}: {found[2][:240]}"
    return f"FAILED {code} " + output[:600]


def survey(options):
    out = pathlib.Path(options.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    binary = str(pathlib.Path(options.binary).resolve())
    loader = out / "load.mjs"
    loader.write_text(LOAD)
    log = out / "results.jsonl"
    done = {json.loads(line)["digest"] for line in log.open()} if log.exists() else set()
    only = None
    if options.only_accepted:
        only = {row["digest"] for row in map(json.loads, open(options.only_accepted)) if row["check"] == "ok"}
    with log.open("a") as handle:
        for origin, text in projects() if options.projects else programs():
            digest = hashlib.sha256((text or origin).encode()).hexdigest()[:16]
            if digest in done or (only is not None and digest not in only):
                continue
            yield_to_compile()
            work = out / "work"
            shutil.rmtree(work, ignore_errors=True)
            work.mkdir()
            if text is None:
                target = str((REPO / origin).parent)
            else:
                (work / "program.spx").write_text(text)
                target = "program.spx"
            row = {"digest": digest, "origin": origin, "check": outcome(*run([binary, "check", target], work))}
            if row["check"] == "ok":
                row["web"] = outcome(*run([binary, "build", target, "--target", "web", "-o", str(work / "web")], work))
                if row["web"] == "ok":
                    row["module"] = run(["node", str(loader), str(work / "web")], work)[1].strip()[:400]
                row["native"] = outcome(*run([binary, "build", target, "--target", "native", "-o", str(work / "native")], work))
            handle.write(json.dumps(row) + "\n")
            handle.flush()
    report(options.out)


def report(folder):
    rows = [json.loads(line) for line in open(os.path.join(folder, "results.jsonl"))]
    accepted = [row for row in rows if row["check"] == "ok"]
    print(f"{len(rows)} checked, {len(accepted)} accepted; "
          f"web: {sum(row['web'] == 'ok' for row in accepted)} build; "
          f"native: {sum(row['native'] == 'ok' for row in accepted)} build")
    findings, refusals = collections.defaultdict(list), collections.defaultdict(list)
    for row in rows:
        for part in ("check", "web", "module", "native"):
            value = row.get(part, "ok")
            if value in ("ok", "loads", "valid, no instantiateBytes"):
                continue
            key = re.sub(r"`[^`]*`", "`…`", re.sub(r"\d+", "#", value.split("\n")[0]))[:230]
            (refusals if value.startswith("refused") else findings)[f"{part}: {key}"].append(row["origin"])
    for title, table in (("FINDINGS", findings), ("REFUSALS OF AN ACCEPTED PROGRAM", refusals)):
        table = {key: names for key, names in table.items() if title == "FINDINGS" or not key.startswith("check")}
        print(f"\n## {title}: {sum(map(len, table.values()))}")
        for key, names in sorted(table.items(), key=lambda item: -len(item[1])):
            print(f"{len(names):5}  {key}\n         {'  '.join(names[:3])}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--binary")
    parser.add_argument("--out")
    parser.add_argument("--projects", action="store_true")
    parser.add_argument("--only-accepted")
    parser.add_argument("--report")
    chosen = parser.parse_args()
    if chosen.report:
        report(chosen.report)
    elif chosen.binary and chosen.out:
        survey(chosen)
    else:
        sys.exit("--binary and --out, or --report")
