"""Count WebAssembly memory.copy bytes in a separate untimed build."""

import argparse
import json
import os
from pathlib import Path
import re
import tempfile

import measure

PROBE = """import {readFile} from 'node:fs/promises';
import {instantiateBytes} from './measured.mjs';
const {instance, output} = await instantiateBytes(
  await readFile('./measured.wasm'), {args: [process.argv[2]]});
const api = instance.exports;
const startBytes = api.bench_bytes.value;
const startCalls = api.bench_calls.value;
if (api.semaprax_main() !== 0n) throw new Error('unexpected status');
process.stdout.write(output().stdout);
process.stderr.write(JSON.stringify({
    bytes: Number(api.bench_bytes.value - startBytes),
    calls: Number(api.bench_calls.value - startCalls)
}));
"""

# Consume and return the top i32 immediately before each memory.copy. Neither
# address on the stack is touched. Append declarations so indices stay stable.
COUNTERS = """
  (global $bench_bytes (export "bench_bytes") (mut i64) (i64.const 0))
  (global $bench_calls (export "bench_calls") (mut i64) (i64.const 0))
  (func $bench_count (param i32) (result i32)
    global.get $bench_bytes local.get 0 i64.extend_i32_u i64.add global.set $bench_bytes
    global.get $bench_calls i64.const 1 i64.add global.set $bench_calls
    local.get 0)
)
"""


def instrument(web, tools, env):
    """Emit a private module and a matching host with normal digest checks."""
    original = measure.digest((web / "app.wasm").read_bytes())
    host = (web / "semaprax.js").read_text(encoding="utf-8")
    binding = f'const SPX_WASM_SHA256 = "{original}";'
    if host.count(binding) != 1:
        raise ValueError("unexpected module binding")
    wat = measure.run([tools, "print", "app.wasm"], web, env).stdout.decode().rstrip()
    if not wat.endswith(")") or "$bench_" in wat:
        raise ValueError("unexpected WebAssembly module")
    counted, sites = re.subn(
        r"(?m)^( +)memory\.copy\b", r"\1call $bench_count\n\1memory.copy", wat
    )
    if not sites or sites != wat.count("memory.copy"):
        raise ValueError("expected a direct memory.copy instruction at every site")
    (web / "measured.wat").write_text(counted[:-1] + COUNTERS, encoding="utf-8")
    measure.run([tools, "parse", "measured.wat", "-o", "measured.wasm"], web, env)
    measured = measure.digest((web / "measured.wasm").read_bytes())
    (web / "measured.mjs").write_text(
        host.replace(binding, f'const SPX_WASM_SHA256 = "{measured}";'),
        encoding="utf-8",
    )
    (web / "observe.mjs").write_text(PROBE, encoding="utf-8")
    return dict(original=original, measured=measured, sites=sites)


def observe(args, root):
    env = {"LC_ALL": "C", "TMPDIR": str(root), "PATH": os.defpath}
    cases, modules = [], {}
    sizes = (64, 256) if args.package_quality else measure.SIZES
    for text, pieces in measure.TEXTS.items():
        for layout in measure.LAYOUTS:
            work = root / (layout + "-" + text)
            work.mkdir()
            source = measure.program(layout, pieces)
            (work / "probe.spx").write_text(source, encoding="utf-8")
            measure.run(
                [args.semaprax, "build", "probe.spx", "--target", "web", "-o", "web"],
                work,
                env,
            )
            web = work / "web"
            modules[f"{text}/{layout}"] = instrument(web, args.wasm_tools, env)
            if args.package_quality:
                result = measure.run(
                    [args.semaprax, "package", "quality", "probe.spx", "--target", "wasm", "--json"],
                    work, env,
                )
                report = json.loads(result.stdout)
                if report["source_sha256"] != "sha256:" + measure.digest(source.encode()):
                    raise ValueError("quality report describes different source")
                sites = [row["function"] for row in report["warnings"]]
                if sites != (["bench.build"] if layout == "prepend" else []):
                    raise ValueError(f"unexpected growing-copy sites: {sites}")
                modules[f"{text}/{layout}"]["quality"] = dict(
                    revision=report["revision"], decision=report["decision"], sites=sites
                )
            for count in sizes:
                done = measure.run([args.node, "observe.mjs", count], web, env)
                if done.stdout != measure.expected_output(pieces, count):
                    raise ValueError(f"wrong output for {text}/{layout}/{count}")
                copies = json.loads(done.stderr)
                if count and (
                    copies["calls"] < count or copies["bytes"] < count * measure.WIDTH
                ):
                    raise ValueError("incomplete copy observation")
                cases.append(
                    dict(
                        text=text,
                        layout=layout,
                        joins=count,
                        source_sha256=measure.digest(source.encode()),
                        **copies,
                    )
                )
    if args.package_quality:
        for text in measure.TEXTS:
            counts = {(c["layout"], c["joins"]): c["bytes"] for c in cases if c["text"] == text}
            small, large = sizes
            if counts["append", large] > 6 * counts["append", small]:
                raise ValueError("append traffic exceeds the linear control budget")
            if counts["prepend", large] < 12 * counts["prepend", small]:
                raise ValueError("expected superlinear prepend traffic")
    return dict(
        semaprax_sha256=measure.digest(args.semaprax.read_bytes()),
        node=measure.run([args.node, "--version"], root, env).stdout.decode().strip(),
        wasm_tools=measure.run([args.wasm_tools, "--version"], root, env)
        .stdout.decode()
        .strip(),
        modules=modules,
        cases=cases,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=measure.tool, required=True)
    parser.add_argument("--package-quality", action="store_true",
                        help="check the package warning on the same fixtures at 64 and 256 joins")
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--node", type=measure.tool, required=True)
    parser.add_argument("--wasm-tools", type=measure.tool, default="wasm-tools")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(
        prefix="prepend-copies-", dir=args.scratch.resolve()
    ) as tmp:
        print(json.dumps(observe(args, Path(tmp)), indent=2))
