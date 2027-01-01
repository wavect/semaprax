"""Check effectful map and filter on three backends, with refusal controls.

One native and one Web build run every case. Refusals only use the checker
and the interpreter.
"""

import json
import os
import re
import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

PROJECT = Path(__file__).resolve().parent
SPX = Path(os.environ["SPX"]).resolve()
NODE = os.environ.get("NODE") or "node"
MAPPED = "3\n4\n5\n6\n"
AUDITED = "3\n4\n5\n6\n1\n3\n2\n8\n"
ARGS = "process.args.read"
OUT = "process.stdout.write"
ERR = "process.stderr.write"

PROBE = """import {readFile} from 'node:fs/promises';
import {instantiateBytes, semanticStatus} from './semaprax.js';
const bytes = await readFile('./app.wasm');
const text = value => new TextDecoder('utf-8', {fatal: true}).decode(value);
const rows = [];
for (let mode = 0; mode < 7; ++mode) {
  const {instance, output} = await instantiateBytes(bytes, {args: Array(mode).fill('x')});
  // A failed instance must settle its owners and stay usable.
  for (let pass = 0; pass < (mode === 1 || mode === 2 ? 32 : 1); ++pass) {
    let result;
    try { result = String(instance.exports.semaprax_main()); }
    catch (error) {
      const status = semanticStatus(error);
      if (!status) throw error;
      result = [status.domain_id, status.code];
    }
    const {stdout, stderr} = output();
    const row = [result, text(stdout), text(stderr)];
    if (pass === 0) rows.push(row);
    else if (JSON.stringify(row) !== JSON.stringify(rows[mode])) throw Error('unstable failure');
  }
}
console.log(JSON.stringify(rows));
"""

def invoke(*args, cwd=None, env=None):
    return subprocess.run(
        [str(a) for a in args],
        cwd=cwd,
        env=env,
        text=True,
        capture_output=True,
        timeout=120,
    )


def run(*args, status=0, **options):
    p = invoke(*args, **options)
    assert p.returncode == status, (args, p.returncode, p.stdout, p.stderr)
    return p


def replace(text, old, new, count=1):
    assert text.count(old) == count, (old, text.count(old))
    return text.replace(old, new)


def check_host(command, label):
    """`command` runs the program with the argument count that selects a case."""
    good = run(*command(0))
    assert (good.stdout, good.stderr) == (MAPPED, AUDITED), (label, good)
    for mode, prefix in [(1, ("2\n13\n", [])), (2, ("", ["2", "13"]))]:
        bad = run(*command(mode), status=1)
        # stderr also carries the diagnostic, so compare only callback lines.
        lines = [line for line in bad.stderr.splitlines() if line.isdigit()]
        assert (bad.stdout, lines) == prefix, (label, mode, bad)
        assert "arithmetic" in bad.stderr.lower(), (label, mode, bad)
    for mode in range(3, 7) if label == "native" else ():
        scaled = run(*command(mode))
        assert (scaled.stdout, scaled.stderr) == ("", ""), (label, mode, scaled)
    print(f"{label}: values, order, call counts and failures passed")


def check_identities():
    joined = json.loads(run(SPX, "graph", "--joined", PROJECT).stdout)
    graph = joined["graph"]
    rows = {
        (row["template_id"], row["callback_id"]): row["effects"]
        for row in graph["effect_instances"]
    }
    step, app, tests = "effectful.list.", "effectful.app.", "effectful.tests."
    assert rows == {
        (step + "map_effect", app + "lookup"): [OUT],
        (step + "map_effect", app + "weigh"): [ARGS],
        (step + "map_effect", tests + "double"): [],
        (step + "filter_effect", app + "audit"): [ERR],
        (step + "filter_effect", app + "gate"): [ARGS],
        (step + "filter_effect", tests + "positive"): [],
    }, rows
    nodes = {n["id"]: n for n in graph["nodes"] if n["kind"] == "function"}
    assert nodes[app + "annotate"]["effects"] == [OUT]
    assert nodes[app + "approve"]["effects"] == [ERR]
    print("checked identities and effect sets passed")


def measured_steps(mode):
    p = run(SPX, "run", PROJECT, "--step-profile", "1", "--", *["x"] * mode)
    assert not p.stdout
    return int(re.search(r"step profile: (\d+) steps", p.stderr).group(1))


def check_scaling():
    steps = {mode: measured_steps(mode) for mode in range(3, 7)}
    # Four times the input: linear work grows by about four, quadratic by 16.
    assert steps[5] <= 5 * steps[3], steps
    for through_steps, direct in [(3, 4), (5, 6)]:
        assert steps[through_steps] <= 3 * steps[direct], steps
    print(f"interpreter steps, 1024 and 4096 items: {steps}")


def check_refusals(work):
    root = work / "refusals"
    shutil.copytree(PROJECT / "src", root / "src")
    shutil.copyfile(PROJECT / "semaprax.toml", root / "semaprax.toml")
    app, library = root / "src/app.spx", root / "src/list.spx"
    source, steps = app.read_text(), library.read_text()
    weigh_all = '@id("effectful.app.weigh_all")\n'
    head = weigh_all + "fn weigh_all(values: borrow Vec<i64>) -> Vec<i64>\n    uses { "
    cases = [
        (
            "module permission",
            replace(source, f"permit {{ {ARGS}, ", "permit { "),
            steps,
            ("SPX-E101", "SPX-G172"),
        ),
        (
            "caller effect",
            replace(source, head + ARGS, head + OUT)
            .replace("fn step_total(values: borrow Vec<i64>) -> i64\n    uses { process.args.read }", "fn step_total(values: borrow Vec<i64>) -> i64\n    uses { process.args.read, process.stdout.write }")
            .replace("fn scale(mode: usize) -> i64\n    uses { process.args.read }", "fn scale(mode: usize) -> i64\n    uses { process.args.read, process.stdout.write }"),
            steps,
            ("SPX-E102",),
        ),
        (
            "callback signature",
            replace(source, "map_effect(values, lookup)", "map_effect(values, audit)"),
            steps,
            ("SPX-E160",),
        ),
        (
            "non-repeatable effect",
            source.replace(f"{{ {ARGS}", f"{{ fs.write, {ARGS}"),
            steps,
            ("SPX-T252",),
        ),
    ]
    for label, text, module, codes in cases:
        app.write_text(text)
        library.write_text(module)
        refused = run(SPX, "check", root, status=1)
        report = refused.stdout + refused.stderr
        assert any(code in report for code in codes), (label, report)
        attempt = invoke(SPX, "run", root)
        assert attempt.returncode != 0 and attempt.stdout == "", (label, attempt)
        print(f"refused before any output: {label}")

    # A checked program still needs the grant of the host.
    library.write_text(steps)
    env_read = "process.environment.read"
    text = source.replace(f"uses {{ {OUT} }}", f"uses {{ {env_read}, {OUT} }}")
    text = text.replace(f"{{ {ERR}, {OUT} }}", f"{{ {env_read}, {ERR}, {OUT} }}")
    text = text.replace(f"{{ {ARGS}, {ERR},", f"{{ {ARGS}, {env_read}, {ERR},")
    lookup = f"fn lookup(value: i64) -> i64\n    uses {{ {env_read}, {OUT} }}\n{{\n"
    text = replace(
        text, lookup, lookup + '    let rate = env_get_or("EFFECTFUL_RATE", "none");\n'
    )
    app.write_text(text)
    run(SPX, "fmt", root)
    denied = run(SPX, "run", root, status=2)
    assert denied.stdout == "" and "--allow-env" in denied.stderr, denied
    granted = run(SPX, "run", root, "--allow-env", "EFFECTFUL_RATE")
    assert (granted.stdout, granted.stderr) == (MAPPED, AUDITED), granted
    print("refused before any output: missing host grant")


def main(work):
    run(SPX, "fmt", PROJECT, "--check")
    run(SPX, "check", PROJECT)
    run(SPX, "test", PROJECT)
    check_identities()
    check_host(lambda n: [SPX, "run", PROJECT, "--", *["x"] * n], "interpreter")

    check_scaling()
    check_refusals(work)

    native = work / "native"
    run(SPX, "build", PROJECT, "--target", "native", "-o", native)
    check_host(lambda n: [native, *["x"] * n], "native")

    site = work / "site"
    run(SPX, "build", PROJECT, "--target", "web", "-o", site)
    (site / "probe.mjs").write_text(PROBE)
    rows = json.loads(run(NODE, "probe.mjs", cwd=site).stdout)
    failed = [["semaprax.arithmetic.v1", 4], "", ""]
    assert rows == [["0", MAPPED, AUDITED], failed, failed] + [["0", "", ""]] * 4, rows
    print("WebAssembly: values, order, call counts and failures passed")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run this verifier with Python assertions enabled")
    with TemporaryDirectory(dir=os.environ.get("TMPDIR")) as scratch:
        main(Path(scratch).resolve())
