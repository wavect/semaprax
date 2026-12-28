"""One Linux pair of corrected historical codec fixtures, never a cost comparison."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile

import cargo_test_image as cargo
import libtest_summary
import opt886_fixture as fixture
from opt886_fixture import ROOT, TIPS, git, require

PAIRS = {"886": TIPS[:2], "888": TIPS[2:]}
SELECTORS = ["string_settlement::codec_allocation::string_vectors::" + s for s in fixture.CASES]
STAGES = ("initial", "request", "response", "final")
PATHS = ("semaprax.toml", "src/app.spx", "src/schema.spx", "src/tests.spx")
RUST = "1.97.1"
HOST = "x86_64-unknown-linux-gnu"
REFUSAL = ('called `Result::unwrap()` on an `Err` value: [Diagnostic { code: "SPX-G171", '
           'severity: Error, message: "Workspace Semantic Graph `builder_bytes` exceeds 67108864", '
           'path: None, span: None, help: ')
ENV = dict(CARGO_BUILD_JOBS="1", CARGO_INCREMENTAL="0", CARGO_NET_OFFLINE="true",
           CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_DEV_DEBUG="0", RUSTFLAGS="-C debuginfo=0",
           RUSTUP_TOOLCHAIN=RUST, CARGO_BUILD_TARGET=HOST, RUST_BACKTRACE="0", RUST_TEST_THREADS="1")


def read_case(log, index, status):
    selector = SELECTORS[index]
    labels = ("valid",) if index == 0 else ("bytes", "items")
    expected = [(label, stage, path) for label in labels for stage in STAGES for path in PATHS]
    rows, tests, summaries, failures, panics = [], [], [], [], []
    with log.open(encoding="utf-8") as lines:
        for raw in lines:
            line = raw.rstrip("\n")
            if "OPT886_SOURCE" in line:
                parts = line.split()
                require(len(parts) == 6 and parts[0] == "OPT886_SOURCE" and len(rows) < len(expected)
                        and tuple(parts[1:4]) == expected[len(rows)]
                        and re.fullmatch("[1-9][0-9]{0,9}", parts[4])
                        and re.fullmatch("[a-f0-9]{64}", parts[5]), "unexpected source checkpoint")
                rows.append(dict(label=parts[1], stage=parts[2], path=parts[3],
                                 bytes=int(parts[4]), sha256=parts[5]))
            elif line.startswith("test result:"):
                summaries.append(libtest_summary.parse_summary(line))
            elif line.startswith("test "):
                tests.append(line)
            if "panicked at " in line:
                panics.append(line)
            if "SPX-" in line:
                failures.append(line)
    require(len(summaries) == 1 and summaries[0] and status in (0, 101), "incomplete harness")
    summary = summaries[0]
    if status == 0:
        require(tests == [f"test {selector} ... ok"] and libtest_summary.passed_selection(summary, 1)
                and not failures and not panics and len(rows) == len(expected), "incomplete success")
    else:
        require(tests == [f"test {selector} ... FAILED"] and summary["result"] == "FAILED"
                and summary["failed"] == 1 and summary["passed"] == summary["ignored"] == summary["measured"] == 0
                and len(panics) == len(failures) == 1 and f"thread '{selector}'" in panics[0]
                and f"panicked at {fixture.VECTORS}:" in panics[0]
                and failures[0].startswith(REFUSAL)
                and re.fullmatch(r'(?:None|Some\("(?:[^"\\]|\\.)*"\)) \}\]', failures[0][len(REFUSAL):])
                and failures[0].count("Diagnostic {") == 1 and len(rows) % 16 in (0, 4, 8)
                and rows, "unexpected failure or incomplete refusal")
    return dict(selector=selector, checkpoints=rows, passed=status == 0,
                refusal=failures[0] if failures else None)


def compare_case(selector, left, right):
    require(left["selector"] == right["selector"] == selector, "wrong case")
    for a, b in zip(left["checkpoints"], right["checkpoints"]):
        require(a == b, f"source mismatch: {a} versus {b}")
    return min(len(left["checkpoints"]), len(right["checkpoints"]))


def compare(before, after):
    require(len(before) == len(after) == 2, "need both cases in both images")
    shared = sum(compare_case(*args) for args in zip(SELECTORS, before, after))
    return dict(shared_checkpoints=shared, qualified=shared == 48 and
                all(case["passed"] for case in before + after))


def native_image(log, root):
    images, finished = [], []
    for msg in cargo.build_messages(log):
        if msg.get("reason") == "build-finished":
            finished.append(msg.get("success"))
        binary = cargo.test_executable(msg)
        if binary and cargo.matches_target(msg, root, "native", "test", "tests/native.rs"):
            images.append(binary)
    require(cargo.successful_build(finished) and len(images) == 1, "expected one native image")
    return images[0]


def exercise(root, output, arms, raw, overlay, env, fetch, lock):
    arm = arms[-1]
    tip = arm["tip"]
    fixture.install(root, tip, raw, overlay)
    target = root / "target" / "opt886"
    tmp = root / "opt886-tmp"
    tmp.mkdir()
    env = dict(env, TMPDIR=str(tmp), CARGO_TARGET_DIR=str(target))

    def logged(label, command, **extra):
        log = output / f"{tip[:9]}-{label}.log"
        with log.open("xb") as stream:
            status = subprocess.run(command, cwd=root, env=dict(env, **extra), stdout=stream,
                                    stderr=subprocess.STDOUT, pass_fds=(lock,)).returncode
        arm["logs"][log.name] = dict(status=status, sha256=cargo.file_digest(log), command=command)
        return log, status

    def authenticate():
        require(git(root, "rev-parse", "HEAD").decode().strip() == tip
                and set(git(root, "diff", "--name-only", "HEAD").decode().splitlines()) == set(overlay)
                and all((root / p).read_bytes() == data for p, data in overlay.items()), "overlay drift")

    base = ["rustup", "run", RUST, "cargo"]
    if fetch:
        _, code = logged("fetch", base + ["fetch", "--locked", "--target", HOST], CARGO_NET_OFFLINE="false")
        require(code == 0, "locked fetch failed")
    authenticate()
    log, code = logged("build", base + ["test", "--locked", "--offline", "-p", "semaprax",
                                       "--test", "native", "--no-run", "--message-format=json"])
    require(code == 0, "native build failed")
    binary = native_image(log, root)
    arm["image"] = cargo.binary_snapshot(binary, root, target, HOST)
    for i, selector in enumerate(SELECTORS):
        authenticate()
        require(cargo.binary_snapshot(binary, root, target, HOST) == arm["image"], "binary drift")
        log, code = logged(f"case{i}", [str(binary), selector, "--exact", "--show-output",
                                        "--test-threads=1", "--color=never"])
        require(cargo.binary_snapshot(binary, root, target, HOST) == arm["image"], "binary drift")
        authenticate()
        arm["cases"].append(read_case(log, i, code))
        if len(arms) == 2:
            compare_case(selector, arms[0]["cases"][i], arm["cases"][i])


def audited_inputs(pair, result):
    pins, raw, overlay = fixture.audit(pair)
    if pair == "888":
        result["historical_compatibility"] = {
            "reason": "E0026 src/project/json_codec/decode_only.rs:506 SuperMethod lacks type_arguments",
            "original": "https://github.com/wavect/semaprax/actions/runs/52108374595/job/161125402783",
            "pristine_source": False,
        }
    result.update(blobs=pins, overlay={p: fixture.sha256(b).hexdigest() for p, b in overlay.items()})
    return raw, overlay


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pair", required=True, choices=PAIRS)
    parser.add_argument("--scratch-root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--fetch-missing", action="store_true")
    parser.add_argument("--fetch-dependencies", action="store_true")
    args = parser.parse_args()
    require(platform.system() == "Linux" and platform.machine() == "x86_64", "Linux x86_64 required")
    scratch = args.scratch_root.resolve(strict=True)
    args.output.mkdir(mode=0o700)
    env = os.environ.copy()
    # read_case expects the status line before the captured checkpoints.
    env.pop("RUST_TEST_NOCAPTURE", None)
    for key in ("RUSTC", "RUSTDOC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_ENCODED_RUSTFLAGS"):
        env.pop(key, None)
    env.update(ENV)
    clang = shutil.which(env.get("CLANG", "clang"))
    require(clang, "Clang required")
    env["CLANG"] = str(Path(clang).resolve(strict=True))
    result = dict(pair=args.pair, corrected_external_fixture=True, qualified=False, arms=[],
                  environment=ENV, fixture_sha256=cargo.file_digest(Path(fixture.__file__)),
                  runner_sha256=cargo.file_digest(Path(__file__)))
    lock = os.open("/tmp/semaprax-heavy-job.lock", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        for tool, cmd in (("rustc", ["rustup", "run", RUST, "rustc", "-vV"]),
                          ("clang", [env["CLANG"], "--version"])):
            result[tool] = subprocess.check_output(cmd, env=env, text=True)
        require(f"host: {HOST}" in result["rustc"].splitlines() and
                f"release: {RUST}" in result["rustc"].splitlines(), "wrong toolchain")
        # audit() compares all four Git inputs. Only the selected pair is built.
        if args.fetch_missing:
            require(git(ROOT, "remote", "get-url", "origin").decode().strip() in (
                "https://github.com/wavect/semaprax.git", "https://github.com/wavect/semaprax",
                "git@github.com:wavect/semaprax.git"), "unexpected origin")
        for tip in TIPS:
            try:
                git(ROOT, "cat-file", "-e", tip + "^{commit}")
            except subprocess.CalledProcessError:
                require(args.fetch_missing, f"missing {tip}")
                git(ROOT, "fetch", "--no-tags", "--no-write-fetch-head", "--no-recurse-submodules", "origin", tip)
        raw, overlay = audited_inputs(args.pair, result)
        with tempfile.TemporaryDirectory(dir=scratch, prefix="opt886-") as directory:
            for tip in PAIRS[args.pair]:
                root = Path(directory) / tip
                arm = dict(tip=tip, cases=[], logs={}, removed=False)
                result["arms"].append(arm)
                git(ROOT, "worktree", "add", "--detach", str(root), tip)
                try:
                    exercise(root, args.output, result["arms"], raw, overlay, env, args.fetch_dependencies, lock)
                finally:
                    git(ROOT, "worktree", "remove", "--force", str(root))
                    require(not root.exists(), "worktree teardown failed")
                    arm["removed"] = True
        result.update(compare(*(a["cases"] for a in result["arms"])))
    except BaseException as error:
        result.update(error=str(error), qualified=False)
        raise
    finally:
        os.close(lock)
        (args.output / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print("qualified complete fixtures" if result["qualified"] else "SPX-G171 diagnostic only",
          result["shared_checkpoints"], "shared checkpoints")


if __name__ == "__main__":
    main()
