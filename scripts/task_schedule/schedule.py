#!/usr/bin/env python3
"""Developer tool for one checked, zero-input, provider-free native task scope."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from recording import LIMITS, SCHEMA, compare, decode, digest, encode, load, require, seal, validate
from explore import explore
from force import force
from probe import instrument

sys.path.insert(0, str(HERE.parents[1] / "benchmarks/native-task-graph-v1"))
import measure


def dependencies(graph):
    require(graph["schema"] in ("semaprax.graph.v10", "semaprax.graph.v15") and graph["permits"] == [],
            "expected a provider-free v10 or v15 graph")
    scopes = []
    for node in graph["nodes"]:
        require(not node.get("effects"), "effectful graph")
        for scope in node.get("task_scopes", []):
            require(node["id"] == graph["entrypoint"] and not node["params"],
                    "expected an argument-free entry scope")
            scopes.append(scope)
    require(len(scopes) == 1, "expected exactly one task scope")
    slots, masks = {}, []
    for task in scopes[0]["tasks"]:
        predecessors = {slots[edge["task"]] for edge in task["dependencies"]}
        slots[task["id"]] = len(masks)
        masks.append(sum(1 << slot for slot in predecessors))
    return masks


def command(*args, env):
    try:
        return measure.command(args, "local tool", env=env)
    except ValueError:
        raise ValueError("local tool failed") from None


def build(options, root, expected=None):
    compiler = options.compiler.resolve(strict=True)
    clang = options.clang.absolute()
    workers = options.workers
    require(1 <= workers <= 16 and os.pathsep not in str(root), "bad worker or scratch bound")
    with options.source.open("rb") as stream:
        raw = stream.read(1048577)
    require(len(raw) <= 1048576, "source exceeds 1 MiB")
    bindings = dict(source=digest(raw))
    if expected is not None:
        validate(expected)
        require(workers == expected["workers"] and bindings["source"] == expected["inputs"]["source"],
                "stale source or worker bound")
    with compiler.open("rb") as stream:
        bindings["compiler"] = hashlib.file_digest(stream, "sha256").hexdigest()
    source = root / "main.spx"
    source.write_bytes(raw)
    tools = root / "bin"
    tools.mkdir()
    wrapper = tools / "clang"
    wrapper.write_text(measure.WRAPPER)
    wrapper.chmod(0o700)
    env = dict(os.environ, PATH=f"{tools}{os.pathsep}{os.environ.get('PATH', os.defpath)}",
               TASK_GRAPH_CLANG=str(clang), TMPDIR=str(root), LC_ALL="C")
    bindings["clang_version"] = digest(command(clang, "--version", env=env).encode())
    graph = json.loads(command(compiler, "graph", source, env=env))
    masks = dependencies(graph)
    bindings["graph"] = digest(encode(graph))
    try:
        unit = measure.emit(compiler, env, source, root / "unit.c")
    except ValueError:
        raise ValueError("failed to capture native unit") from None
    bindings["unit"] = digest(unit.encode())
    if expected is not None:
        require(bindings == expected["inputs"] and masks == expected["dependencies"],
                "stale compiler, graph, toolchain or unit")
        variants = {"forced": force(unit, masks, workers, expected["events"])}
    else:
        variants = {"plain": unit, "probe": instrument(unit)}
    for name, text in variants.items():
        path = root / (name + ".c")
        path.write_text(text)
        command(clang, *measure.FLAGS, f"-DSPX_TASK_WORKERS={workers}", path,
                "-o", root / name, env=env)
    return dict(schema=SCHEMA, workers=workers, inputs=bindings, dependencies=masks,
                providers="none", limits=LIMITS)


def observe(binary):
    run = measure.run(binary)
    lines = run["stderr"].splitlines(keepends=True)
    ordinary = []
    probe = None
    replayed = False
    for line in lines:
        if line.startswith("SPX_DIVERGED "):
            raise ValueError(f"event {int(line.split()[1])}: native divergence")
        if line == "SPX_REPLAYED\n":
            require(not replayed and binary.name == "forced", "unexpected replay")
            replayed = True
        elif line.startswith("SPX_SCHEDULE "):
            require(probe is None and binary.name == "probe", "unexpected schedule")
            probe = decode(line.removeprefix("SPX_SCHEDULE ").encode())
            require(type(probe) is dict and probe.keys() == {"dependencies", "events", "wakes", "workers", "started"},
                    "invalid probe output")
        else:
            ordinary.append(line)
    require(run["exit"] >= 0, "native signal")
    require(binary.name != "forced" or replayed, "missing forced graph")
    require(binary.name != "probe" or probe is not None, "missing or over-budget native graph")
    return (digest(encode([run["exit"], run["stdout"], "".join(ordinary)])),
            probe, run["wall_ns"])


def capture(root, metadata, reverse=False):
    runs = {name: observe(root / name) for name in
            (("probe", "plain") if reverse else ("plain", "probe"))}
    result, trace, _ = runs["probe"]
    require(result == runs["plain"][0], "instrumentation changed the result")
    require(metadata["dependencies"] == trace["dependencies"], "different native dependencies")
    require(metadata["workers"] == trace["workers"], "wrong native worker limit")
    record = seal(dict(metadata, result=result, events=trace["events"],
                       wakes=trace["wakes"], started=trace["started"]))
    validate(record)
    return record, {name: run[2] for name, run in runs.items()}


def execute(options):
    if options.mode == "checkpoint-replay":
        import checkpoint
        return checkpoint.execute(options)
    if options.mode in ("flow-check", "flow-replay"):
        import flow
        return flow.execute(options)
    if options.mode == "compare":
        return compare(load(options.trace), load(options.other))
    if options.mode == "explore":
        record = load(options.trace)
        failures = [int(x) for x in options.failures.split(",")] if options.failures else []
        return explore(record["dependencies"], record["workers"], failures,
                       options.max_schedules, options.max_steps)
    expected = load(options.trace) if options.mode == "replay" else None
    with tempfile.TemporaryDirectory(dir=options.scratch.resolve(strict=True)) as path:
        root = Path(path)
        metadata = build(options, root, expected)
        if expected is not None:
            result, _, elapsed = observe(root / "forced")
            require(result == expected["result"], "different native result")
            return dict(replayed_decisions=True, same_result=True, simulated_overlap=True,
                        replayed_os_wakes=False, wall_ns=elapsed)
        record, times = capture(root, metadata)
        raw = encode(record)
        with options.trace.open("xb") as stream:
            stream.write(raw)
        return dict(validate(record), trace_bytes=len(raw), wall_ns=times)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    checkpoint = modes.add_parser("checkpoint-replay")
    for name in ("source", "trace", "driver"):
        checkpoint.add_argument("--" + name, type=Path, required=True)
    for mode in ("flow-check", "flow-replay"):
        sub = modes.add_parser(mode)
        for name in ("source", "compiler", "scratch", "trace"):
            sub.add_argument("--" + name, type=Path, required=True)
        sub.add_argument("--max-states", type=int, default=4096)
        sub.add_argument("--max-steps", type=int, default=65536)
    for mode in ("record", "replay", "compare", "explore"):
        sub = modes.add_parser(mode)
        sub.add_argument("--trace", type=Path, required=True)
        if mode in ("record", "replay"):
            for name in ("source", "compiler", "clang", "scratch"):
                sub.add_argument("--" + name, type=Path, required=True)
            sub.add_argument("--workers", type=int, required=True)
        elif mode == "compare":
            sub.add_argument("--other", type=Path, required=True)
        else:
            sub.add_argument("--failures", default="")
            sub.add_argument("--max-schedules", type=int, default=64)
            sub.add_argument("--max-steps", type=int, default=50000)
    try:
        print(encode(execute(parser.parse_args())).decode())
    except (OSError, KeyError, TypeError, RecursionError, subprocess.SubprocessError):
        sys.exit("schedule: invalid input or local tool failure")
    except ValueError as error:
        sys.exit(f"schedule: {error}")


if __name__ == "__main__":
    main()
