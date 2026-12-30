"""Compare four current SEMAPRAX arms with two archived Bend arms (#3605).

Run with trusted local tools, the archived reachable-pair scratch directory,
and a new empty scratch directory. The supplied revision is an operator claim.
"""
from __future__ import annotations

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

# Isolated Python (-I) does not add the script directory to sys.path.
spec = importlib.util.spec_from_file_location("reachable_pair", Path(__file__).resolve().with_name("reachable_pair.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
FIXTURES, WRAPPER, identity, oracle, require = (module.FIXTURES, module.WRAPPER, module.identity,
                                                 module.oracle, module.require)

RECEIPT = Path(__file__).resolve().parent / "evidence" / "reachable-pair-v1.json"
RECEIPT_SHA256 = "402438abcf3cbd3a4bfdfd70b8687b2f4ec389da687470e38920ddd6c76c8ca7"
LIBRARY = Path(__file__).resolve().parents[2] / "std/num-overflow/src/overflow.spx"
SPX_ARMS = ("plain-mask.spx", "pair-mask.spx", "plain-word.spx", "pair-word.spx")
BEND_ARMS = ("plain.bend", "pair.bend")
ARMS = SPX_ARMS + BEND_ARMS
# A Williams square balances position and ordered carryover across six blocks.
BASE = (0, 1, 5, 2, 4, 3)
ORDER = tuple(tuple((i + offset) % 6 for i in BASE) for offset in range(6))


def capture(args):
    root, spx, prior = (p.resolve(strict=True) for p in
                        (args.scratch, args.semaprax, args.prior))
    require(root.is_dir() and not any(root.iterdir()), "fresh work directory required")
    require(prior.is_dir() and prior != root, "archived directory required")
    require(len(args.revision) == 40 and all(c in "0123456789abcdef" for c in args.revision),
            "supply the full local SEMAPRAX build revision")
    require(identity(RECEIPT)["sha256"] == RECEIPT_SHA256, "receipt drift")
    receipt = json.loads(RECEIPT.read_text())
    require(receipt["schema"] == "semaprax.reachable-pair.native.v1" and
            receipt["authority"] is False, "unexpected receipt")
    require((platform.system(), platform.release(), platform.machine()) ==
            (receipt["os"], receipt["release"], receipt["target"]), "machine mismatch")
    clang = Path(shutil.which("clang") or "").absolute()
    require(clang.is_file() and identity(clang) == receipt["tools"]["clang"], "clang mismatch")
    require(oracle().decode() == receipt["expected"], "oracle mismatch")
    expected = receipt["expected"].encode()
    sources = {name: (FIXTURES / name).read_bytes() for name in ARMS}
    library_id = identity(LIBRARY)
    library = LIBRARY.read_bytes()
    start = library.index(b'@id("std.num.overflow.wrapping_mul_add_u32")')
    helper = library[start:library.index(b"\n@id(", start) + 1]
    step = b'@id("dispatch.step")'
    expression = b"(acc * 31 + n) & 4294967295"
    for variant in ("plain", "pair"):
        original = variant + ".spx"
        baseline = (FIXTURES / original).read_bytes()
        mask = sources[variant + "-mask.spx"]
        require(identity(FIXTURES / original) == receipt["arms"][original]["source"] and
                baseline.count(b"% 4294967296") == 1 and
                baseline.replace(b"% 4294967296", b"& 4294967295") == mask, "mask source mismatch")
        require(mask.count(step) == mask.count(expression) == 1 and
                mask.replace(step, helper + step).replace(expression, b"wrapping_mul_add_u32(acc, 31, n)")
                == sources[variant + "-word.spx"], "standard function or workload mismatch")
    for index, name in enumerate(BEND_ARMS, 2):
        record = receipt["arms"][name]
        require(identity(FIXTURES / name) == record["source"] and
                identity(prior / name) == record["source"] and
                identity(prior / f"arm{index}.c") == record["translation_unit"] and
                identity(prior / f"arm{index}") == record["binary"], "archived Bend artifact mismatch")
        require(record["clang_argv"] == ["-std=c11", "-O3", "<unit.c>", "-lpthread", "-lm", "-o", "<output>"],
                "archived Bend flags mismatch")
    wrapper = root / "clang"
    wrapper.write_text(WRAPPER)
    wrapper.chmod(0o700)
    env = dict(PATH=str(root) + os.pathsep + os.environ["PATH"], HOME=str(root), TMPDIR=str(root),
               XDG_CACHE_HOME=str(root), BENDRTS=receipt["bendrts"], REAL_CLANG=str(clang),
               CLANG_MODULE_CACHE_PATH=str(root / "modules"), LC_ALL="C")

    def command(argv, *, observe=None, timeout=90):
        proc = subprocess.run(argv, cwd=root, env=env if observe is None else dict(env, OBSERVE=str(observe)),
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)
        require(proc.returncode == 0, f"{argv[0]} returned {proc.returncode}: {proc.stderr[:700]!r}")
        return proc

    require(command([clang, "--version"]).stdout.decode().splitlines()[:2] == receipt["clang"],
            "clang version mismatch")
    tools = {"semaprax": identity(spx), "clang": identity(clang)}
    result = dict(schema="semaprax.word-comparison.native.v1", authority=False,
                  supplied_semaprax_revision=args.revision, target=platform.machine(),
                  os=platform.system(), release=platform.release(), tools=tools, library=library_id, clang=receipt["clang"],
                  expected=expected.decode(), bendrts=receipt["bendrts"],
                  prior_receipt=identity(RECEIPT), bend_revision=receipt["bend_revision"],
                  arms={}, samples=[])
    binaries = []
    for index, name in enumerate(SPX_ARMS):
        (root / name).write_bytes(sources[name])
        binary = root / f"arm{index}"
        argv = ["semaprax", "build", name, "--target", "native", "-o", binary.name]
        build = command([spx, *argv[1:]], observe=binary)
        flags = (root / f"arm{index}.flags").read_text().splitlines()
        require(len(flags) >= 3 and flags[-2] == "-o" and flags[-3].endswith(".c") and
                Path(flags[-1]).parent.parent == root and Path(flags[-1]).name == "program", "unrecognized compiler invocation")
        recorded = flags[:-3] + ["<unit.c>", "-o", "<output>"]
        expected_flags = receipt["arms"]["pair.spx" if index % 2 else "plain.spx"]["clang_argv"]
        require(recorded == expected_flags, "SEMAPRAX clang flags mismatch")
        require((root / name).read_bytes() == sources[name], "changed input")
        result["arms"][name] = dict(source=identity(root / name), argv=argv, clang_argv=recorded,
                                    translation_unit=identity(root / f"arm{index}.c"),
                                    binary=identity(binary), build_stderr_bytes=len(build.stderr))
        binaries.append(binary)
    for index, name in enumerate(BEND_ARMS, 2):
        record = receipt["arms"][name]
        result["arms"][name] = {key: record[key] for key in
                                ("source", "argv", "clang_argv", "translation_unit", "binary", "build_stderr_bytes")}
        result["arms"][name]["provenance"] = "archived reachable-pair receipt"
        binaries.append(prior / f"arm{index}")

    def sample(index, block):
        start = time.perf_counter_ns()
        process = command([binaries[index]], timeout=15)
        elapsed = time.perf_counter_ns() - start
        require(process.stdout == expected and not process.stderr,
                f"{ARMS[index]}: {process.stdout[:120]!r} {process.stderr[:120]!r}")
        result["samples"].append(dict(arm=ARMS[index], block=block, ns=elapsed, stdout=process.stdout.decode()))

    for index in range(6):
        sample(index, "warmup")
    for block, order in enumerate(ORDER):
        for index in order:
            sample(index, block)
    for index, name in enumerate(ARMS):
        record = result["arms"][name]
        require(record["binary"] == identity(binaries[index]) and
                sources[name] == (FIXTURES / name).read_bytes(), "artifact drift")
        if index < 4:
            require(record["source"] == identity(root / name) and
                    record["translation_unit"] == identity(root / f"arm{index}.c"), "build artifact drift")
        else:
            archived = index - 2
            require(record["source"] == identity(prior / name) and
                    record["translation_unit"] == identity(prior / f"arm{archived}.c"), "archive drift")
        record["median_ns"] = statistics.median(x["ns"] for x in result["samples"]
                                                if x["arm"] == name and x["block"] != "warmup")
    require(identity(LIBRARY) == library_id and tools == {"semaprax": identity(spx), "clang": identity(clang)} and
            identity(RECEIPT)["sha256"] == RECEIPT_SHA256, "tool or receipt drift")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("scratch", "semaprax", "prior"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--revision", required=True)
    try:
        print(json.dumps(capture(parser.parse_args()), sort_keys=True, separators=(",", ":")))
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
