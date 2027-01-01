"""Compare clang hints or two scoped steps on receipt-bound checked C (#3614, #3620)."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess
import sys
import time

spec = importlib.util.spec_from_file_location("reachable_pair", Path(__file__).resolve().with_name("reachable_pair.py"))
r = importlib.util.module_from_spec(spec)
spec.loader.exec_module(r)
RECEIPT = Path(__file__).resolve().parent / "evidence/word-comparison-v1.json"
PIN = "89c2fb4c594cdbb6d10d9b3d2064e1e06f12b180067bcae27f87c9449bdef113"
NEEDLE = b"    for (;;) {\n        int64_t __attribute__((unused)) spx_internal_2 = {0};"
PRAGMA = b"    #pragma clang loop unroll_count(2)\n"
NAMES = ("plain-original", "pair-original", "plain-unroll", "pair-unroll")
CONTROL = b'''extern void __attribute__((noduplicate)) opaque(void);
void control(int n) {
  #pragma clang loop unroll_count(2)
  for (int i = 0; i < n; ++i) opaque();
}
'''


def diagnostics(raw, root):
    # Preserve the sandbox denials but remove per-user cache and scratch paths.
    return re.sub(r"/var/folders/[^']+/xcrun_db-[A-Za-z0-9]+", "<xcrun-cache>",
                  raw.decode().replace(str(root), "<scratch>"))


def duplicate(source):
    # This is deliberately tied to two authenticated complete units. It is
    # not a C parser or a general rewrite for arbitrary labels and scopes.
    r.require(source.count(NEEDLE) == 1, "expected one checked loop")
    start = source.index(NEEDLE) + len(b"    for (;;) {\n")
    end = source.index(b"    }\n    int64_t __attribute__((unused)) spx_internal_9", start)
    step = source[start:end]
    r.require(step.count(b"break;") == 1 and step.count(b"goto spx_epilogue;") == 2,
              "unexpected exit shape")
    scoped = b"        {\n" + step + b"        }\n"
    return source[:start] + scoped * 2 + source[end:]


def capture(args):
    root, word = (p.resolve(strict=True) for p in (args.scratch, args.word))
    r.require(root.is_dir() and not any(root.iterdir()) and word.is_dir() and root != word,
              "fresh scratch and archived word directory required")
    r.require(r.identity(RECEIPT)["sha256"] == PIN, "receipt drift")
    receipt = json.loads(RECEIPT.read_text())
    r.require(receipt["schema"] == "semaprax.word-comparison.native.v1" and
              receipt["authority"] is False, "unexpected receipt")
    r.require((platform.system(), platform.release(), platform.machine()) ==
              (receipt["os"], receipt["release"], receipt["target"]), "machine mismatch")
    clang = Path(shutil.which("clang") or "").absolute()
    r.require(r.identity(clang) == receipt["tools"]["clang"], "clang mismatch")
    expected = r.oracle()
    r.require(expected.decode() == receipt["expected"], "oracle mismatch")
    env = dict(PATH=os.environ["PATH"], HOME=str(root), TMPDIR=str(root),
               CLANG_MODULE_CACHE_PATH=str(root / "modules"), LC_ALL="C", BENDRTS=receipt["bendrts"])

    def run(argv, timeout=90):
        return subprocess.run(argv, cwd=root, env=env, stdin=subprocess.DEVNULL,
                              capture_output=True, timeout=timeout)

    version = run([clang, "--version"])
    r.require(version.returncode == 0 and version.stdout.decode().splitlines()[:2] == receipt["clang"],
              "clang version mismatch")
    inputs = {}
    prior = args.duplicate_with_bend
    names = NAMES
    orders = r.ORDER * 2
    schema = "semaprax.clang-unroll.native.v1"
    if prior:
        prior = prior.resolve(strict=True)
        r.require(prior.is_dir() and prior not in (root, word), "expected Bend archive")
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        from iteration_controls import controls
        from word_comparison import ORDER, BEND_ARMS

        orders = ORDER
        names = NAMES[:2] + ("plain-duplicated", "pair-duplicated") + BEND_ARMS
        schema = "semaprax.scoped-iterations.native.v1"
    result = dict(schema=schema, authority=False,
                  receipt=r.identity(RECEIPT), clang=receipt["tools"]["clang"],
                  clang_version=receipt["clang"], target=receipt["target"], os=receipt["os"],
                  release=receipt["release"], expected=expected.decode(), arms={}, samples=[])
    binaries = []
    for i, name in enumerate(("plain-word.spx", "pair-word.spx")):
        record = receipt["arms"][name]
        index = i + 2
        for path, key in ((word / name, "source"), (word / f"arm{index}.c", "translation_unit"),
                          (word / f"arm{index}", "binary")):
            r.require(r.identity(path) == record[key], "archive mismatch")
            inputs[path] = record[key]
        flags = (word / f"arm{index}.flags").read_text().splitlines()
        r.require(len(flags) >= 3 and flags[-2] == "-o" and flags[-3].endswith(".c") and
                  Path(flags[-1]).name == "program" and
                  flags[:-3] + ["<unit.c>", "-o", "<output>"] == record["clang_argv"],
                  "archive flags mismatch")
        inputs[word / f"arm{index}.flags"] = r.identity(word / f"arm{index}.flags")
        source = (word / f"arm{index}.c").read_bytes()
        r.require(source.count(NEEDLE) == 1, "loop site is not unique")
        transformed = duplicate(source) if prior else source.replace(NEEDLE, PRAGMA + NEEDLE, 1)
        unit = root / f"arm{i}.c"
        unit.write_bytes(transformed)
        binary = root / f"arm{i}"
        build = run([clang, *flags[:-3], unit, "-o", binary])
        r.require(build.returncode == 0, f"clang failed: {build.stderr[:700]!r}")
        result["arms"][names[i]] = dict(source=record["source"], translation_unit=record["translation_unit"],
                                        binary=record["binary"], clang_argv=record["clang_argv"],
                                        provenance="word comparison receipt")
        result["arms"][names[i + 2]] = dict(source=record["source"], translation_unit=r.identity(unit),
                                            binary=r.identity(binary), clang_argv=record["clang_argv"],
                                            build_stderr=diagnostics(build.stderr, root))
        binaries.append(word / f"arm{index}")
    binaries += [root / "arm0", root / "arm1"]
    if prior:
        result["bend_revision"] = receipt["bend_revision"]
        result["bendrts"] = receipt["bendrts"]
        for index, name in enumerate(BEND_ARMS, 2):
            record = receipt["arms"][name]
            for path, key in ((prior / name, "source"), (prior / f"arm{index}.c", "translation_unit"),
                              (prior / f"arm{index}", "binary")):
                r.require(r.identity(path) == record[key], "Bend archive mismatch")
                inputs[path] = record[key]
            result["arms"][name] = {key: record[key] for key in
                                    ("source", "translation_unit", "binary", "clang_argv")}
            binaries.append(prior / f"arm{index}")
        result["controls"] = controls(root, (word / "arm2.c").read_bytes(), duplicate, clang,
                                      receipt["arms"]["plain-word.spx"]["clang_argv"][:-3], run)
    else:
        control = root / "control.c"
        control.write_bytes(CONTROL)
        flags = receipt["arms"]["plain-word.spx"]["clang_argv"][:-3]
        check = run([clang, *flags, "-c", control, "-o", root / "control.o"])
        result["unsuitable_control"] = dict(source=r.identity(control), status=check.returncode,
                                            stdout=check.stdout.decode(), stderr=diagnostics(check.stderr, root),
                                            clang_argv=flags + ["-c", "<unit.c>", "-o", "<output>"])

    def sample(i, block):
        start = time.perf_counter_ns()
        p = run([binaries[i]], timeout=15)
        elapsed = time.perf_counter_ns() - start
        r.require(p.returncode == 0 and p.stdout == expected and not p.stderr, "sample failed")
        result["samples"].append(dict(arm=names[i], block=block, ns=elapsed, stdout=p.stdout.decode()))

    for i in range(len(names)):
        sample(i, "warmup")
    for block, order in enumerate(orders):
        for i in order:
            sample(i, block if prior else block // len(r.ORDER))
    for i, name in enumerate(names):
        record = result["arms"][name]
        r.require(record["binary"] == r.identity(binaries[i]), "binary drift")
        if 2 <= i < 4:
            r.require(record["translation_unit"] == r.identity(root / f"arm{i - 2}.c"), "unit drift")
        record["median_ns"] = statistics.median(x["ns"] for x in result["samples"]
                                                if x["arm"] == name and x["block"] != "warmup")
    r.require(all(r.identity(path) == digest for path, digest in inputs.items()) and
              r.identity(clang) == receipt["tools"]["clang"] and r.identity(RECEIPT)["sha256"] == PIN,
              "input drift")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--duplicate-with-bend", type=Path, metavar="ARCHIVE",
                        help="test two complete scoped iterations against original and Bend")
    for key in ("scratch", "word"):
        parser.add_argument("--" + key, type=Path, required=True)
    try:
        print(json.dumps(capture(parser.parse_args()), sort_keys=True, separators=(",", ":")))
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
