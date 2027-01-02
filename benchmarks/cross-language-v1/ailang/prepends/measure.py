"""Compare prepending and appending to a growing text in a loop, on three engines.

Both programs print the same bytes. Each is built once for an engine and takes the
number of pieces as an argument. Python derives the expected bytes on its own and
compares every byte of every trial. Runs are strictly serial.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import tempfile
import time

TIMEOUT = 120
TRIALS = 3
SIZES = (0, 1024, 4096, 16384)  # 0 shows the cost of starting and printing nothing.
LAYOUTS = ("append", "prepend")
ENGINES = ("interpreter", "native", "web")
WIDTH = 9
# Three different pieces of one byte width, so that a wrong order is visible.
TEXTS = {
    "ascii": ("abcdefghi", "jklmnopqr", "stuvwxyz0"),
    "non_ascii": ("é☃𝄞", "☃𝄞é", "𝄞é☃"),
}
LOOPS = {
    "append": """    let mut index = 0;
    while index < count {
        let start = index % 3 * 9;
        text = string_concat(text, string_slice(source, start, start + 9));
        index = index + 1;
        0
    }
""",
    "prepend": """    let mut index = count;
    while index > 0 {
        index = index - 1;
        let start = index % 3 * 9;
        text = string_concat(string_slice(source, start, start + 9), text);
        0
    }
""",
}
PROGRAM = """module bench.prepends;

permit { process.args.read, process.stdout.write }

@id("bench.build")
fn build(count: i64) -> string
{
    let source = "%s";
    let mut text = "";
%s    text
}

@id("app.main")
fn main() -> i64
    uses { process.args.read, process.stdout.write }
{
    let count = match arg_i64(0usize) { Option::Some { value: n } => n, Option::None {} => -1, };
    let text = build(count);
    print(text);
    0
}
"""
# The timer covers one cold call of main in a fresh process, without loading.
WEB_PROBE = """import {readFile} from 'node:fs/promises';
import {instantiateBytes} from './semaprax.js';
const {instance, output} = await instantiateBytes(
  await readFile('./app.wasm'), {args: [process.argv[2]]});
const start = performance.now();
const status = instance.exports.semaprax_main();
const main_ms = performance.now() - start;
if (status !== 0n) throw new Error(`main returned ${status}`);
process.stdout.write(output().stdout);
process.stderr.write(JSON.stringify({main_ms}));
"""


def digest(data):
    return hashlib.sha256(data).hexdigest()


def tool(name):
    """An absolute path that keeps the name, which some tools dispatch on."""
    found = shutil.which(name)
    if not found:
        raise argparse.ArgumentTypeError(f"no executable {name}")
    return Path(found).absolute()


def program(layout, pieces):
    return PROGRAM % ("".join(pieces), LOOPS[layout])


def expected_output(pieces, count):
    return b"".join(pieces[index % 3].encode() for index in range(count))


def logical_bytes(layout, count):
    """Bytes that the joins handle by the source alone. Nothing here is measured.

    A prepend cannot extend the old text, so each join copies all of it. For an
    append, `old_text` assumes extension in place and leaves out the copies that an
    engine makes when its allocation grows. `old_text_without_reuse` is the same
    append on an engine that makes a fresh text for each join.
    """
    fresh = WIDTH * count * (count - 1) // 2
    return {
        "pieces": WIDTH * count,
        "old_text": fresh if layout == "prepend" else 0,
        "old_text_without_reuse": fresh,
    }


def run(command, cwd, env):
    done = subprocess.run(
        [str(part) for part in command],
        cwd=cwd,
        env=env,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=TIMEOUT,
    )
    if done.returncode:
        detail = (done.stderr or done.stdout)[-2000:].decode("utf-8", "replace")
        raise RuntimeError(f"{command} exited {done.returncode}: {detail}")
    return done


def prepare(work, source, args, env):
    """Write one program, build it once per compiled engine, and give its commands."""
    work.mkdir()
    (work / "probe.spx").write_text(source, encoding="utf-8")
    for target, output in (("native", "app"), ("web", "web")):
        run(
            [args.semaprax, "build", "probe.spx", "--target", target, "-o", output],
            work,
            env,
        )
    (work / "web/probe.mjs").write_text(WEB_PROBE, encoding="utf-8")
    return {
        "interpreter": ([args.semaprax, "run", "probe.spx", "--"], work),
        "native": ([work / "app"], work),
        "web": ([args.node, "probe.mjs"], work / "web"),
    }


def trial(engine, command, cwd, env, count, expected):
    start = time.perf_counter_ns()
    done = run([*command, count], cwd, env)
    sample = {"process_ms": (time.perf_counter_ns() - start) / 1e6}
    if done.stdout != expected:
        raise ValueError(
            f"{engine} with {count} pieces: wrong output, {len(done.stdout)} bytes "
            f"for {len(expected)}"
        )
    if engine == "web":
        sample["main_ms"] = json.loads(done.stderr)["main_ms"]
    elif done.stderr:
        raise ValueError(f"{engine} wrote to stderr: {done.stderr[:400]!r}")
    return sample


def compare(engine, commands, env, count, expected):
    """Alternate which layout goes first, so that drift does not favour one."""
    samples = {layout: [] for layout in LAYOUTS}
    for number in range(TRIALS):
        for layout in LAYOUTS if number % 2 == 0 else reversed(LAYOUTS):
            command, cwd = commands[layout][engine]
            samples[layout].append(trial(engine, command, cwd, env, count, expected))
    return {
        layout: {
            name: {
                "median": round(statistics.median(row[name] for row in rows), 3),
                "samples": [round(row[name], 3) for row in rows],
            }
            for name in rows[0]
        }
        for layout, rows in samples.items()
    }


def measure(args, root):
    # The compiler looks Clang up by name. Offer only the selected one.
    (root / "bin").mkdir()
    (root / "bin/clang").symlink_to(args.clang)
    env = {
        "LC_ALL": "C",
        "TMPDIR": str(root),
        "PATH": os.pathsep.join([str(root / "bin"), "/usr/bin", "/bin"]),
    }
    sources, cases = {}, []
    for text, pieces in TEXTS.items():
        if any(len(piece.encode()) != WIDTH for piece in pieces):
            raise ValueError("every piece needs the same byte width")
        commands = {}
        for layout in LAYOUTS:
            source = program(layout, pieces)
            sources[f"{text}/{layout}"] = digest(source.encode())
            commands[layout] = prepare(root / f"{text}-{layout}", source, args, env)
        for count in SIZES:
            expected = expected_output(pieces, count)
            cases.append(
                {
                    "text": text,
                    "pieces": count,
                    "output_bytes": len(expected),
                    "output_sha256": digest(expected),
                    "logical_bytes": {
                        name: logical_bytes(name, count) for name in LAYOUTS
                    },
                    "engines": {
                        engine: compare(engine, commands, env, count, expected)
                        for engine in ENGINES
                    },
                }
            )
    return {
        "platform": platform.platform(),
        "semaprax_sha256": digest(args.semaprax.read_bytes()),
        "clang": run([args.clang, "--version"], root, env)
        .stdout.decode()
        .splitlines()[0],
        "node": run([args.node, "--version"], root, env).stdout.decode().strip(),
        "trials": TRIALS,
        "piece_bytes": WIDTH,
        "source_sha256": sources,
        "cases": cases,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=tool, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--clang", type=tool, required=True)
    parser.add_argument("--node", type=tool, required=True)
    args = parser.parse_args()
    args.scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(
        prefix="prepends-", dir=args.scratch.resolve()
    ) as directory:
        report = measure(args, Path(directory).resolve())
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
