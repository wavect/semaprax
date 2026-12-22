"""Build matched recursive applications and time verified, fresh-process results."""

import argparse
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import tarfile
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import study as s  # noqa: E402

ROOT, HERE = s.ROOT, s.HERE
PROOF = ROOT / "proofs/darwin-sum/sum.spx"
BENCH = "examples/bench/loop_compute.aos"
BENCH_PIN = "e879fedc6656a5072e9e1b3b4bb5f3e5c2eb2a3a5f283a89e59fe82ac576dee3"
CASES = (0, 7, 64, 128)
MODES = ("aiVM", "native", "aiWasi", "web", "aiBrowser")
ROUNDS = 2 * len(MODES)
FILES = (
    "app.aibc1",
    "native",
    "web/app.wasm",
    "web/semaprax.js",
    "web/index.html",
    "web/package.json",
    "web/semaprax.manifest.json",
)
PAYLOADS = (
    "ailang",
    "bin/ailang",
    "bin/aivm-runtime",
    "libexec/ailang/cli/app.aibc1",
    "runtimes/wasm-wasi/aivm.wasm",
    "runtimes/wasm-browser/aivm.wasm",
    "runtimes/wasm-browser/aivm.mjs",
)
SCHEMA = "semaprax.ailangcore-execution.v1"


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def file_info(path):
    return dict(bytes=path.stat().st_size, sha256=s.pin(path))


def programs(n):
    require(n in CASES, "unknown case")
    out = {}
    for path, marker in [(HERE / "sum.aos", "Lit(value=64)"), (PROOF, "sum(64)")]:
        source = path.read_text()
        require(source.count(marker) == 1, "fixture drift")
        out[path.suffix] = source.replace(marker, marker.replace("64", str(n))).encode()
    return out


def sources(n, enc):
    return {k: dict(text=v.decode(), **s.costs(v, enc)) for k, v in programs(n).items()}


def total(n):
    return n * (n + 1) // 2


def ai(value):
    return f"Ok#ok1(type=int value={value})\n"


def answer(mode, n):
    value = total(n)
    return (value % 256, ai(value)) if mode.startswith("ai") else (0, f"{value}\n")


def observation(command, work, status, out, stdin=None, extra=None, err=""):
    env = dict(
        HOME=str(work),
        TMPDIR=str(work),
        PATH="/usr/bin:/bin",
        LC_ALL="C",
        **(extra or {}),
    )
    start = time.perf_counter_ns()
    run = subprocess.run(
        command,
        env=env,
        cwd=work,
        stdin=stdin or subprocess.DEVNULL,
        capture_output=True,
        timeout=30,
    )
    elapsed = time.perf_counter_ns() - start
    require(
        (run.returncode, run.stdout, run.stderr)
        == (status, out.encode(), err.encode()),
        (command[-2:], run.returncode, run.stdout[:140], run.stderr[:260]),
    )
    return dict(
        exit=run.returncode, stdout=run.stdout.decode(), stderr=run.stderr.decode()
    ), elapsed


def order(i):
    # Every mode visits each slot twice. Reverse the second cycle.
    seq = MODES if i < len(MODES) else MODES[::-1]
    k = i % len(seq)
    return seq[k:] + seq[:k]


def summarize(samples, n):
    require(len(samples) == ROUNDS * len(MODES), "missing samples")
    stats = {}
    for j, item in enumerate(samples):
        mode = order(j // len(MODES))[j % len(MODES)]
        status, out = answer(mode, n)
        ns = item["ns"]
        require(type(ns) is int and 0 < ns <= 35_000_000_000, "invalid duration")
        require(
            s.encode(item)
            == s.encode(dict(mode=mode, ns=ns, exit=status, stdout=out, stderr="")),
            "sample mismatch",
        )
    for mode in MODES:
        values = [x["ns"] for x in samples if x["mode"] == mode]
        median = statistics.median(values)
        stats[mode] = dict(
            medianNs=median,
            madNs=statistics.median(abs(v - median) for v in values),
            minNs=min(values),
            maxNs=max(values),
        )
    return stats


def sandbox(sdk, work):
    return [
        "/usr/bin/sandbox-exec",
        "-D",
        f"SDK={sdk}",
        "-D",
        f"WORK={work}",
        "-f",
        HERE / "sdk.sb",
    ]


def launchers(args, sdk, work):
    shutil.copyfile(args.upstream / BENCH, work / "original.aos")
    env = {"AILANG_BOOTSTRAP_COMPILER": str(sdk / "ailang")}
    result = {}
    refusal = "Err#err1(code=RUN001 message=\"Native build failed: entry export 'start' not found\" nodeId=build)\n"
    for name, binary, path, extra, status, out in [
        ("upstream", "ailang", "original.aos", {}, 2, refusal),
        ("upstreamModular", "bin/ailang", "original.aos", {}, 127, ai(127)),
        (
            "upstreamBootstrap",
            "bin/ailang",
            "original.aos",
            env,
            2,
            refusal + "\n" + ai(2),
        ),
        ("adapted", "ailang", "app.aos", {}, 32, ai(2080)),
        ("adaptedModular", "bin/ailang", "app.aos", {}, 127, ai(127)),
        (
            "adaptedBootstrap",
            "bin/ailang",
            "app.aos",
            env,
            32,
            ai(2080) + "\n" + ai(32),
        ),
        ("bytecode", "bin/ailang", "app.aibc1", {}, 32, ai(2080) + "\n" + ai(32)),
    ]:
        cmd = [*sandbox(sdk, work), sdk / binary, "run", path]
        if binary == "ailang":
            cmd.append("--no-cache")
        err = refusal if name == "upstream" else ""
        result[name] = observation(
            cmd, work, status, "" if err else out, extra=extra, err=err
        )[0]
    return result


def case(args, sdk, work, enc, n):
    work.mkdir()
    for ext, raw in programs(n).items():
        (work / ("app" + ext)).write_bytes(raw)
    for source, name in [
        (PAYLOADS[4], "ai.wasm"),
        (PAYLOADS[5], "browser.wasm"),
        (PAYLOADS[6], "aivm.mjs"),
    ]:
        shutil.copyfile(sdk / source, work / name)
    shutil.copyfile(HERE / "invoke.mjs", work / "invoke.mjs")
    restrict = sandbox(sdk, work)
    compiler = args.compiler
    observation(
        [*restrict, sdk / "ailang", "build", "app.aos", "--no-cache", "--out", "out"],
        work,
        0,
        'Ok#ok1(type=string value="out/app.aibc1")\n',
    )
    shutil.copyfile(work / "out/app.aibc1", work / "app.aibc1")
    observation([compiler, "run", "app.spx"], work, *answer("native", n))
    for target, name, output in [
        ("native", "native", "built native executable native\n"),
        ("web", "web", "built web package web\n"),
    ]:
        observation(
            [compiler, "build", "app.spx", "--target", target, "-o", name],
            work,
            0,
            output,
        )
    record = dict(
        source=sources(n, enc),
        expected=total(n),
        artifacts={f: file_info(work / f) for f in FILES},
    )
    if n == 64:
        record["launchers"] = launchers(args, sdk, work)
    node = [args.node, "--disable-warning=ExperimentalWarning", "invoke.mjs"]
    commands = {
        "aiVM": [sdk / "bin/aivm-runtime", "run", "app.aibc1"],
        "native": ["./native"],
        "web": [*node, "spx"],
        "aiWasi": [*node, "ai"],
        "aiBrowser": [*node, "browser"],
    }

    def execute(mode):
        with (work / "app.aibc1").open("rb") as stream:
            return observation(
                [*restrict, *commands[mode]],
                work,
                *answer(mode, n),
                stdin=stream if mode == "aiWasi" else None,
            )

    record["runs"] = {mode: execute(mode)[0] for mode in MODES}
    timing = None
    if n == 64 and args.time:
        measured = []
        for i in range(ROUNDS):
            for mode in order(i):
                outcome, ns = execute(mode)
                measured.append(dict(mode=mode, ns=ns, **outcome))
        timing = dict(samples=measured, stats=summarize(measured, n), argument=n)
    require(
        record["artifacts"] == {f: file_info(work / f) for f in FILES}, "artifact drift"
    )
    require(
        all(
            (work / ("app" + ext)).read_bytes() == raw
            for ext, raw in programs(n).items()
        ),
        "source drift",
    )
    return record, timing


def pins(args):
    def git(*parts):
        return subprocess.check_output(["git", "-C", args.upstream, *parts]).strip()

    require(
        git("rev-parse", "HEAD").decode() == s.UPSTREAM
        and git("status", "--porcelain") == b""
        and s.pin(args.upstream / BENCH) == BENCH_PIN,
        "upstream drift",
    )
    require(s.pin(args.archive) == s.SDK_SHA, "SDK archive drift")
    drivers = [
        HERE / name
        for name in ("execution.py", "study.py", "sdk.sb", "invoke.mjs", "sum.aos")
    ] + [PROOF]
    return dict(
        drivers={str(p.relative_to(ROOT)): s.pin(p) for p in drivers},
        compiler=s.pin(args.compiler),
        node=s.pin(args.node),
        python=s.pin(Path(sys.executable)),
        system=platform.system(),
        machine=platform.machine(),
        release=platform.release(),
        sdk=s.SDK_SHA,
        upstream=s.UPSTREAM,
        original=BENCH_PIN,
    )


def run(args):
    before = pins(args)
    enc = {name: s.tiktoken.get_encoding(name) for name in s.ENCODINGS}
    result = dict(schema=SCHEMA, tools=before, cases={})
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        with tarfile.open(args.archive) as archive:
            require(all(m.isfile() or m.isdir() for m in archive), "unexpected entry")
            archive.extractall(base, filter="data")
        sdk = base / s.RELEASE
        result["sdk"] = {f: file_info(sdk / f) for f in PAYLOADS}
        for n in CASES:
            result["cases"][str(n)], timing = case(args, sdk, base / str(n), enc, n)
            if timing:
                measured = timing
        require(result["sdk"] == {f: file_info(sdk / f) for f in PAYLOADS}, "SDK drift")
    require(before == pins(args), "input drift")
    raw = s.encode(result) + b"\n"
    if args.verify:
        require(args.verify.read_bytes() == raw, "observation drift")
    if args.time:
        raw = (
            s.encode(
                dict(
                    schema="semaprax.ailangcore-timing.v1",
                    evidence=s.digest(raw),
                    **measured,
                )
            )
            + b"\n"
        )
    return raw


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("node", "archive", "compiler", "scratch", "upstream", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument(
        "--time",
        action="store_true",
        help="emit timings bound to --verify instead of deterministic evidence",
    )
    args = parser.parse_args()
    require(not args.time or args.verify, "timing requires verified baseline")
    require(
        all(p.is_absolute() for p in vars(args).values() if isinstance(p, Path)),
        "absolute paths required",
    )
    sys.stdout.buffer.write(run(args))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError, tarfile.TarError) as err:
        print("execution refused", err, file=sys.stderr)
        sys.exit(2)
