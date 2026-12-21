"""Cold process timing for exact artifacts from the scale study."""

import argparse
import json
from pathlib import Path
import shutil
import statistics
import sys
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import scale as x  # noqa: E402

s, e, vm, require = x.s, x.e, x.vm, x.require
ROOT = x.ROOT
PAIR = "2daa27c6f86e4ed3cde67f44eb36a9e97334db67ca654ae3dc14f91e133d7e04"
SAMPLES = 10


def schedules(names):
    for i in range(SAMPLES):
        offset = (i // 2) % len(names)
        order = names[offset:] + names[:offset]
        yield order if i % 2 == 0 else order[::-1]


def summary(ns):
    require(
        len(ns) == SAMPLES and all(type(v) is int and v > 0 for v in ns), "sample count"
    )
    return dict(ns=ns, medianNs=statistics.median(ns))


def observe(commands):
    samples = {name: [] for name in commands}
    for cmd in commands.values():
        e.observation(*cmd)
    for order in schedules(list(commands)):
        for name in order:
            samples[name].append(e.observation(*commands[name])[1])
    return {key: summary(value) for key, value in samples.items()}


def compare(args, base, sdk, order, n, record, other):
    name = f"{order}:{n}"
    string = order == "string"
    raw = vm.source(n, "spx") if string else x.pair.bulk(order, n)
    want = vm.reference(n) if string else (n - 1) ** 2 - 5
    commands = {}
    artifacts = {}
    for mode, compiler in [("before", args.baseline), ("after", args.compiler)]:
        work = base / f"{order}-{mode}"
        row = x.pair.build(compiler, work, raw)
        require(
            all(v == record[mode][k] for k, v in row.items()),
            "benchmark artifact mismatch",
        )
        shutil.copyfile(ROOT / "invoke.mjs", work / "invoke.mjs")
        prefix = e.sandbox(sdk, work)
        for host, cmd in [
            ("native", ["./native"]),
            ("web", [args.node, "invoke.mjs", "spx"]),
        ]:
            commands[mode + "-" + host] = (
                [*prefix, *cmd],
                work,
                0,
                str(want) + chr(10),
            )
        for path, info in row["artifacts"].items():
            artifacts[work / path] = info
        artifacts[work / "invoke.mjs"] = e.file_info(ROOT / "invoke.mjs")
    if string:
        work = base / "ailang"
        work.mkdir()
        (work / "app.aos").write_bytes(vm.source(n, "aos"))
        shutil.copyfile(sdk / vm.m.MAP, work / "map.aos")
        prefix = e.sandbox(sdk, work)
        e.observation(
            [*prefix, sdk / "ailang", "build", "app.aos", "--no-cache", "--out", "out"],
            work,
            0,
            vm.m.BUILD["stdout"],
        )
        artifacts[work / "out/app.aibc1"] = other["artifact"]
        commands["nativeVM"] = (
            [*prefix, sdk / "bin/aivm-runtime", "run", "out/app.aibc1"],
            work,
            want % 256,
            e.ai(want),
        )

    def check():
        require(
            all(e.file_info(path) == info for path, info in artifacts.items()),
            (name, "input drift"),
        )

    check()
    results = observe(commands)
    check()
    return results


def run(args):
    def inputs():
        require(
            s.pin(ROOT / "scale.json") == PAIR
            and s.pin(ROOT / "scale_vm.json") == x.SDK_CAPTURE,
            "study drift",
        )
        current = json.loads((ROOT / "scale.json").read_bytes())
        other = json.loads((ROOT / "scale_vm.json").read_bytes())
        require(
            current["tools"] == x.pins(args) and other["tools"] == vm.pins(args),
            "tool drift",
        )
        return current, other

    current, other = inputs()
    cases = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        with tarfile.open(args.archive) as ar:
            require(all(x.isfile() or x.isdir() for x in ar), "unexpected SDK entry")
            ar.extractall(base, filter="data")
        sdk = base / s.RELEASE

        def sdk_check():
            require(
                all(e.file_info(sdk / f) == info for f, info in other["sdk"].items()),
                "SDK drift",
            )

        sdk_check()
        for order, n in [(k, 10000) for k in x.ORDERS] + [("string", 100000)]:
            k = f"{order}:{n}"
            cases[k] = compare(
                args, base, sdk, order, n, current["cases"][k], other["cases"][str(n)]
            )
        sdk_check()
    inputs()
    return dict(
        schema="semaprax.ailangcore-scale-times.v1",
        compilerCapture=PAIR,
        vmCapture=x.SDK_CAPTURE,
        driver=s.pin(ROOT / "scale_timing.py"),
        samples=SAMPLES,
        cases=cases,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for k in ("node", "archive", "upstream", "compiler", "baseline", "scratch"):
        parser.add_argument("--" + k, type=Path, required=True)
    args = parser.parse_args()
    require(
        all(v.is_absolute() for v in vars(args).values()), "absolute paths required"
    )
    print(s.encode(run(args)).decode())
