"""Compare two countdown loops with authenticated word and Bend controls (#3610)."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import time

spec = importlib.util.spec_from_file_location(
    "word_comparison", Path(__file__).resolve().with_name("word_comparison.py")
)
w = importlib.util.module_from_spec(spec)
spec.loader.exec_module(w)

RECEIPT = Path(__file__).resolve().parent / "evidence/word-comparison-v1.json"
RECEIPT_SHA256 = "89c2fb4c594cdbb6d10d9b3d2064e1e06f12b180067bcae27f87c9449bdef113"
MATCHED = RECEIPT.with_name("two-step-v1.json")
MATCHED_SHA256 = "6c0428bc33fd9fece08c40301062c559e9e1977a7188979af762811f558198d2"


def fixed_source(src):
    start = src.index(b'@id("std.num.overflow.wrapping_mul_add_u32")')
    end = src.index(b'@id("dispatch.step")', start)
    old = b"wrapping_mul_add_u32(acc, 31, n)"
    new = b"let mask = 4294967295; (acc & mask) * 31 + (n & mask) & mask"
    w.require(src.count(old) == 1, "unexpected helper call count")
    return (src[:start] + src[end:]).replace(old, new)


def capture(args):
    if args.fixed:
        new = ("plain-fixed.spx", "pair-fixed.spx")
        baseline = ("plain-two.spx", "pair-two.spx", "plain-two.bend", "pair-two.bend")
    else:
        new = ("plain-two.spx", "pair-two.spx")
        baseline = ("plain-word.spx", "pair-word.spx", "plain.bend", "pair.bend")
    arms = new + baseline
    root, spx, word, prior = (
        p.resolve(strict=True)
        for p in (args.scratch, args.semaprax, args.word, args.prior)
    )
    w.require(
        root.is_dir() and not any(root.iterdir()), "fresh work directory required"
    )
    w.require(
        word.is_dir() and prior.is_dir() and root not in (word, prior),
        "invalid archive",
    )
    w.require(w.identity(RECEIPT)["sha256"] == RECEIPT_SHA256, "receipt drift")
    receipt = json.loads(RECEIPT.read_text())
    w.require(
        receipt["schema"] == "semaprax.word-comparison.native.v1"
        and receipt["authority"] is False,
        "unexpected receipt",
    )
    w.require(
        (platform.system(), platform.release(), platform.machine())
        == (receipt["os"], receipt["release"], receipt["target"]),
        "machine mismatch",
    )
    clang = Path(shutil.which("clang") or "").absolute()
    tools = {"semaprax": w.identity(spx), "clang": w.identity(clang)}
    w.require(tools == receipt["tools"], "compiler mismatch")
    expected = w.oracle()
    w.require(expected.decode() == receipt["expected"], "oracle mismatch")
    if args.fixed:
        w.require(
            w.identity(MATCHED)["sha256"] == MATCHED_SHA256, "matched receipt drift"
        )
        matched = json.loads(MATCHED.read_bytes())
        w.require(
            matched["schema"] == "semaprax.two-step.native.v1"
            and matched["authority"] is False
            and all(matched["tools"][key] == value for key, value in tools.items())
            and matched["bend_revision"] == receipt["bend_revision"]
            and matched["bendrts"] == receipt["bendrts"],
            "matched control mismatch",
        )
        receipt["arms"] = matched["arms"]
    sources = {name: (w.FIXTURES / name).read_bytes() for name in arms}
    one = b"""    while remaining > 0 {
        remaining = remaining - 1;
        acc = step(remaining, acc, rare);
    }
    acc
"""
    two = b"""    while remaining > 1 {
        acc = step(remaining - 1, acc, rare);
        remaining = remaining - 2;
        acc = step(remaining, acc, rare);
    }
    if remaining == 1 { step(0, acc, rare) } else { acc }
"""
    for before, after in zip(baseline[:2], new):
        if args.fixed:
            w.require(
                fixed_source(sources[before]) == sources[after], "fixed source drift"
            )
            continue
        w.require(
            sources[before].count(one) == 1
            and sources[before].replace(one, two) == sources[after],
            "loop edit drift",
        )
    controls = []
    for i, name in enumerate(baseline):
        archive = word if i < 2 else prior
        index = i if args.fixed else 2 + i % 2
        record = receipt["arms"][name]
        w.require(
            w.identity(w.FIXTURES / name) == record["source"]
            and w.identity(archive / name) == record["source"]
            and w.identity(archive / f"arm{index}.c") == record["translation_unit"]
            and w.identity(archive / f"arm{index}") == record["binary"],
            "control mismatch",
        )
        controls.append((archive, index, record))
    wrapper = root / "clang"
    wrapper.write_text(w.WRAPPER)
    wrapper.chmod(0o700)
    env = dict(
        PATH=str(root) + os.pathsep + os.environ["PATH"],
        HOME=str(root),
        TMPDIR=str(root),
        XDG_CACHE_HOME=str(root),
        BENDRTS=receipt["bendrts"],
        REAL_CLANG=str(clang),
        CLANG_MODULE_CACHE_PATH=str(root / "modules"),
        LC_ALL="C",
    )

    def command(argv, *, observe=None, timeout=90):
        p = subprocess.run(
            argv,
            cwd=root,
            env=env if observe is None else dict(env, OBSERVE=str(observe)),
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=timeout,
        )
        w.require(
            p.returncode == 0, f"{argv[0]} returned {p.returncode}: {p.stderr[:700]!r}"
        )
        return p

    w.require(
        command([clang, "--version"]).stdout.decode().splitlines()[:2]
        == receipt["clang"],
        "clang version mismatch",
    )
    result = dict(
        schema="semaprax.fixed-word.native.v1"
        if args.fixed
        else "semaprax.countdown.native.v1",
        authority=False,
        tools=tools,
        supplied_semaprax_revision=receipt["supplied_semaprax_revision"],
        os=receipt["os"],
        release=receipt["release"],
        target=receipt["target"],
        clang=receipt["clang"],
        bendrts=receipt["bendrts"],
        expected=expected.decode(),
        bend_revision=receipt["bend_revision"],
        prior_receipt=w.identity(RECEIPT),
        arms={},
        samples=[],
    )
    if args.fixed:
        result["matched_receipt"] = w.identity(MATCHED)
    binaries = []
    for i, name in enumerate(new):
        (root / name).write_bytes(sources[name])
        binary = root / f"arm{i}"
        argv = ["semaprax", "build", name, "--target", "native", "-o", binary.name]
        build = command([spx, *argv[1:]], observe=binary)
        flags = (root / f"arm{i}.flags").read_text().splitlines()
        w.require(
            len(flags) >= 3
            and flags[-2] == "-o"
            and flags[-3].endswith(".c")
            and Path(flags[-1]).parent.parent == root
            and Path(flags[-1]).name == "program",
            "unrecognized compiler invocation",
        )
        recorded = flags[:-3] + ["<unit.c>", "-o", "<output>"]
        w.require(
            recorded == receipt["arms"][baseline[i]]["clang_argv"],
            "compiler flags mismatch",
        )
        w.require((root / name).read_bytes() == sources[name], "changed input")
        result["arms"][name] = dict(
            source=w.identity(root / name),
            argv=argv,
            clang_argv=recorded,
            translation_unit=w.identity(root / f"arm{i}.c"),
            binary=w.identity(binary),
            build_stderr_bytes=len(build.stderr),
        )
        binaries.append(binary)
    for name, (archive, index, record) in zip(baseline, controls):
        result["arms"][name] = {
            key: record[key]
            for key in (
                "source",
                "argv",
                "clang_argv",
                "translation_unit",
                "binary",
                "build_stderr_bytes",
            )
        }
        result["arms"][name]["provenance"] = (
            "two-step receipt"
            if args.fixed
            else "word comparison receipt"
            if name.endswith(".spx")
            else "reachable-pair receipt via word comparison receipt"
        )
        binaries.append(archive / f"arm{index}")

    def sample(i, block):
        start = time.perf_counter_ns()
        process = command([binaries[i]], timeout=15)
        elapsed = time.perf_counter_ns() - start
        w.require(
            process.stdout == expected and not process.stderr,
            f"{arms[i]}: incorrect output",
        )
        result["samples"].append(
            dict(arm=arms[i], block=block, ns=elapsed, stdout=process.stdout.decode())
        )

    for i in range(6):
        sample(i, "warmup")
    for block, order in enumerate(w.ORDER):
        for i in order:
            sample(i, block)
    for i, name in enumerate(arms):
        record = result["arms"][name]
        archive, index = (root, i) if i < 2 else controls[i - 2][:2]
        w.require(
            record["binary"] == w.identity(binaries[i])
            and record["source"] == w.identity(archive / name)
            and record["translation_unit"] == w.identity(archive / f"arm{index}.c")
            and sources[name] == (w.FIXTURES / name).read_bytes(),
            "artifact drift",
        )
        record["median_ns"] = statistics.median(
            x["ns"]
            for x in result["samples"]
            if x["arm"] == name and x["block"] != "warmup"
        )
    w.require(
        tools == {"semaprax": w.identity(spx), "clang": w.identity(clang)}
        and w.identity(RECEIPT)["sha256"] == RECEIPT_SHA256
        and (not args.fixed or w.identity(MATCHED)["sha256"] == MATCHED_SHA256),
        "tool or receipt drift",
    )
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--fixed",
        action="store_true",
        help="use two-step controls from --word (SEMAPRAX) and --prior (Bend)",
    )
    for key in ("scratch", "semaprax", "word", "prior"):
        parser.add_argument("--" + key, type=Path, required=True)
    try:
        print(
            json.dumps(
                capture(parser.parse_args()), sort_keys=True, separators=(",", ":")
            )
        )
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
