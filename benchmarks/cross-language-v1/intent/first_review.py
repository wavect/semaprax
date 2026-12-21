"""Compare a trusted local optimized build with the pinned editor experiment."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys
import tempfile
from time import perf_counter_ns

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import bursts as b  # noqa: E402
import editor_history as history  # noqa: E402

sys.path.insert(0, str(b.e.EDITOR))
from interactive.resident import ReviewWorker  # noqa: E402

encode = b.e.l.r.s.encode


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def reconstructed(cli):
    """Only the CLI changes. Re-derive every dependent digest from original data."""
    data = history.burst_archive()
    require(re.fullmatch(r"sha256:[0-9a-f]{64}", cli), "invalid CLI digest")
    tools = data["tools"]
    require(cli[7:] != tools["binaries"]["compiler"], "same CLI")
    tools["binaries"]["compiler"] = cli[7:]
    chain = data["history"]
    pins = chain["tools"]
    pins["compiler"] = cli
    thera = b.e.history
    scale = thera.scale
    latest = thera._archive("scale", thera.PRIOR)
    middle = thera._archive("discovery", latest["baseline"])
    first = thera._archive("workspace", middle["baseline"])
    inner = history.digest(scale.encode(first | {"tools": pins}))
    for prior in (middle, latest):
        inner = history.digest(scale.encode(prior | {"tools": pins, "replay": inner}))
    chain["scale_digest"] = inner
    # The sixth study predates both the burst driver and its editor pin.
    prior_tools = {k: v for k, v in tools.items() if k not in ("editor", "interactive")}
    editor = history.archive() | {"tools": prior_tools, "history": chain}
    data["replay"] = history.digest(encode(editor))
    return encode(data)


def compare(raw, cli):
    require(raw == reconstructed(cli), "optimized archive drift")
    return history.digest(raw)


def validate(samples, build):
    require(
        set(build) == {"binaries", "compiler", "flags", "inputs", "rustc"}, "build keys"
    )
    require(
        build["flags"]
        == [
            "-Cpanic=abort",
            "-Ccodegen-units=512",
            "-Cdebug-assertions=off",
            "-Coverflow-checks=on",
            "-Cpasses=default<O1>",
        ],
        "build flags",
    )
    require(set(build["binaries"]) == {"cli", "probe", "worker"}, "companions")
    require(build["compiler"] == build["binaries"]["worker"], "worker identity")
    files = {
        "manifest": "Cargo.toml",
        "lock": "Cargo.lock",
        "cli": "src/main.rs",
        "cli_driver": "src/cli_driver.rs",
        "worker": "scripts/graph_review/preview_worker.rs",
        "builder": "scripts/graph_review/build_worker.py",
        "probe": "scripts/graph_review/first_graph.rs",
        "fixture": "benchmarks/cross-language-v1/vera/recursion/good.spx",
    }
    crates = {
        "ed25519_dalek",
        "getrandom",
        "rustix",
        "same_file",
        "semaprax",
        "serde",
        "serde_json",
        "sha2",
        "sigstore_verify",
    }
    require(set(build["inputs"]) == set(files) | crates, "build inputs")
    for key, name in files.items():
        require(digest(b.c.ROOT / name) == build["inputs"][key], "input drift " + name)
    for value in [*build["inputs"].values(), *build["binaries"].values()]:
        require(re.fullmatch(r"sha256:[0-9a-f]{64}", value), "digest shape")
    require(set(samples) == {"unit", "rounds"} and samples["unit"] == "ns", "time unit")
    require(len(samples["rounds"]) == 3, "rounds")
    baseline = history.burst_archive()["sessions"]
    for row in samples["rounds"]:
        require(set(row) == set(b.MODES), "modes")
        for mode, group in row.items():
            require(
                set(group) == set(baseline[mode]) - {"control"},
                "sample keys",
            )
            require(all(type(v) is int and v > 0 for v in group.values()), "time")


def phases(path, scratch):
    source = (HERE / "lint.spx").read_bytes()
    with tempfile.TemporaryDirectory(dir=scratch) as dest:
        worker = ReviewWorker(str(path), dest)
        try:
            t = perf_counter_ns()
            ordinary = worker.check(source)
            checked = perf_counter_ns()
            first = worker.check_review(source)
            reviewed = perf_counter_ns()
            repeat = worker.check_review(source)
            end = perf_counter_ns()
            worker.close()
            require(
                first == repeat and ordinary == first[0] and first[1] is not None,
                "phase drift",
            )
            return history.digest(encode(first)), [
                checked - t,
                reviewed - checked,
                end - reviewed,
            ]
        finally:
            worker.abort()


def run(args):
    build = json.loads(b.c.read(args.build, 1 << 16))
    del build["library"]  # never follow a path supplied in an observation
    samples = json.loads(b.c.read(args.timings, 1 << 16))
    validate(samples, build)
    cli = build["binaries"]["cli"]
    archived = compare(b.c.read(args.archive, 1 << 20), cli)
    paths = dict(development=args.development, optimized=args.compiler)
    pins = dict(
        development=history.burst_archive()["history"]["tools"]["compiler"],
        optimized=cli,
    )
    require(
        all(p.is_absolute() for p in [*paths.values(), args.scratch]), "absolute paths"
    )
    require({k: digest(v) for k, v in paths.items()} == pins, "binary drift")
    observations = []
    hashes = set()
    for i in range(3):
        row = {}
        for mode in list(paths) if i % 2 == 0 else list(reversed(paths)):
            sha, row[mode] = phases(paths[mode], args.scratch)
            hashes.add(sha)
        observations.append(row)
    require(len(hashes) == 1, "phase mismatch")
    require({k: digest(v) for k, v in paths.items()} == pins, "binary drift")
    return encode(
        dict(
            schema="semaprax.intent-first-review.v1",
            build=build,
            development=history.BURST_PIN,
            optimized=archived,
            samples=samples,
            phases_ns=observations,
            review=hashes.pop(),
            driver=digest(Path(__file__)),
        )
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("compiler", "development", "scratch", "archive", "timings", "build"):
        parser.add_argument("--" + name, type=Path, required=True)
    sys.stdout.buffer.write(run(parser.parse_args()))
