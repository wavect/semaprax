"""Run exact private linker and emitter regressions on a monitored Linux runner."""

import hashlib
import os
import sys
from pathlib import Path
import re
import signal
import subprocess
import tempfile

TEST = "workspace_graph::tests::shared_project_entry_matches_independent_links_and_refusals"


EMISSION = "codegen::native_emit::emission::validation_reuse_tests::ordinary_route_matches_complete_previous_emission_and_removes_one_validation"
COMMAND = "codegen::native_command_io::command_runner_budget_is_opt_in"
MAX_SWAP_GROWTH_KIB = 48 * 1024


def pressure():
    # Linux PSI "some" measures time lost to stalled memory allocations.
    path = Path("/proc/pressure/memory")
    if not path.is_file():
        return False
    fields = path.read_text().splitlines()[0].split()
    if fields[0] != "some" or not fields[1].startswith("avg10="):
        raise RuntimeError("unrecognized memory pressure observation")
    return float(fields[1].split("=")[1]) >= 1


def memory():
    fields = {}
    for line in Path("/proc/meminfo").read_text().splitlines():
        key, value = line.split(":", 1)
        fields[key] = int(value.split()[0])
    available = fields["MemAvailable"]
    group = Path("/sys/fs/cgroup")
    limit = group / "memory.max"
    if limit.is_file() and (raw := limit.read_text().strip()) != "max":
        used = int((group / "memory.current").read_text())
        stats = dict(
            line.split() for line in (group / "memory.stat").read_text().splitlines()
        )
        available = min(
            available, (int(raw) - used + int(stats["inactive_file"])) // 1024
        )
    return available, fields["SwapTotal"] - fields["SwapFree"]


def check_output(output, test=TEST):
    passed = [
        line
        for line in output.splitlines()
        if line.startswith("test ") and " ... " in line
    ]
    if (
        passed != [f"test {test} ... ok"]
        or len(
            re.findall(
                r"^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out;",
                output,
                re.M,
            )
        )
        != 1
    ):
        raise RuntimeError("expected exactly one passing focused test")


def run(test, root):
    low, baseline = memory()
    if low < 1024 * 1024 or pressure():
        raise RuntimeError("insufficient initial memory headroom")
    print(f"Initial available {low} KiB, swap used {baseline} KiB", flush=True)
    with tempfile.TemporaryFile() as log:
        proc = subprocess.Popen(
            [
                "cargo",
                "test",
                "--offline",
                "--locked",
                "-j1",
                "-p",
                "semaprax",
                "--example",
                "opt_private_fixture",
                test,
                "--",
                "--exact",
                "--test-threads=1",
                "--format=pretty",
            ],
            cwd=root,
            stdout=log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        try:
            while proc.poll() is None:
                available, swap = memory()
                low = min(low, available)
                if (
                    available < 768 * 1024
                    or swap > baseline + MAX_SWAP_GROWTH_KIB
                    or pressure()
                ):
                    raise RuntimeError(
                        f"pressure stop, available {available} KiB and swap used {swap} KiB"
                    )
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    continue
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    os.killpg(proc.pid, signal.SIGKILL)
                    proc.wait()
            print(
                f"Minimum sampled available {low} KiB, final swap used {memory()[1]} KiB"
            )
            size = log.tell()
            log.seek(max(0, size - 65536))
            output = log.read().decode("utf-8", errors="replace")
            print(output[-4000:])
        if proc.returncode:
            raise SystemExit(proc.returncode)
        check_output(output, test)


def replace_once(text, before, after):
    if text.count(before) != 1:
        raise ValueError(f"expected exactly one {before!r}")
    return text.replace(before, after, 1)


def selected(text, name):
    """Preserve the exact body, changing only registration and visibility."""
    start = "#[test]\nfn " + name + "() {"
    if text.count(start) != 1:
        raise ValueError(f"test not unique: {name}")
    a = text.index(start)
    b = text.index("\n}\n", a) + 3
    original = text[a:b]
    if "#[test]" in original[len(start) :] or "assert" not in original:
        raise ValueError("unexpected test shape")
    print(
        f"source test {name} sha256={hashlib.sha256(original.encode()).hexdigest()}",
        flush=True,
    )
    return replace_once(original, "#[test]\nfn ", "pub fn ")


def materialize(root):
    # This is a private copy. No hooks, registrations or artifacts are added
    # to the checkout or distributed library.
    src = root / "src"
    ws = src / "workspace_graph.rs"
    c = src / "codegen"
    emission = c / "native_emit" / "emission.rs"
    mapper = c / "native_emit" / "mod.rs"
    command = c / "native_command_io.rs"
    resource = c / "native_resource.rs"
    names = [s.split("::")[-1] for s in (TEST, COMMAND, EMISSION)]

    def read(path):
        return path.read_bytes().decode("utf-8")

    def write(path, data):
        path.write_bytes(data.encode("utf-8"))

    scalar = "    pub(crate) fn linked_scalar_program_with_roots("
    graph = replace_once(read(ws), "    #[cfg(test)]\n" + scalar, scalar)
    helper, _ = read(src / "workspace_graph/tests/record_traversal.rs").split(
        "\nfn sources()", 1
    )
    if (
        not helper.startswith("use super::*;")
        or helper.count("fn canonical_source(") != 1
    ):
        raise ValueError("canonical source helper drift")
    linker = selected(read(src / "workspace_graph/tests.rs"), names[0])
    write(
        ws,
        graph
        + "\nmod opt_probe {\n"
        + helper
        + "\n"
        + linker
        + "}\npub use opt_probe::"
        + names[0]
        + ";\n",
    )
    # Keep the original module and function. Only the test registration is
    # turned into a public entry inside this ephemeral library.
    command_src = read(command)
    command_fn = selected(command_src, names[1])
    original = "#[test]\n" + command_fn.removeprefix("pub ")
    write(command, replace_once(command_src, original, command_fn))
    # The unchanged historical emitter uses the ordinary validation counter.
    res = read(resource)
    for indent in ("    ", "        "):
        call = "record_ordinary_validation();"
        res = replace_once(
            res, "\n" + indent + "#[cfg(test)]\n" + indent + call, "\n" + indent + call
        )
    for item in (
        "thread_local! {\n    static ORDINARY_VALIDATIONS:",
        "pub(super) fn record_ordinary_validation()",
        "pub(super) fn take_ordinary_validation_count()",
    ):
        res = replace_once(res, "#[cfg(test)]\n" + item, item)
    write(resource, res)
    before = '#[path = "emission_before.rs"]\nmod before;'
    current = replace_once(read(emission), "#[cfg(test)]\n" + before, before)
    tests = read(c / "native_emit/validation_reuse_tests.rs")
    definitions = tests.split("#[test]\n", 1)[0]
    prior = selected(tests, names[2])
    write(
        emission,
        current
        + "\nmod opt_probe {\n"
        + definitions
        + prior
        + "}\npub use opt_probe::"
        + names[2]
        + ";\n",
    )
    legacy = "fn emit_aggregate_declarations("
    mapped = replace_once(read(mapper), "#[cfg(test)]\n" + legacy, legacy)
    write(mapper, mapped + "\npub use emission::" + names[2] + ";\n")
    owner = src / "codegen.rs"
    write(
        owner,
        read(owner)
        + "\npub use native_command_io::"
        + names[1]
        + ";\npub use native_emit::"
        + names[2]
        + ";\n",
    )
    # Use the normal library profile plus one small libtest example. Every
    # wrapper calls the original assertions, never a handwritten equivalent.
    with (root / "examples" / "opt_private_fixture.rs").open(
        "x", encoding="utf-8"
    ) as out:
        out.write("fn main() {}\n")
        for index, name in enumerate(names):
            module = "workspace_graph" if index == 0 else "codegen"
            out.write(f"#[test]\nfn {name}() {{ semaprax::{module}::{name}(); }}\n")


def focused_copy():
    with tempfile.TemporaryDirectory(prefix="opt-private-") as directory:
        root = Path(directory) / "source"
        subprocess.run(
            ["git", "clone", "--quiet", "--local", "--no-checkout", ".", str(root)],
            check=True,
        )
        head = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
        subprocess.run(
            ["git", "checkout", "--quiet", "--detach", head], cwd=root, check=True
        )
        materialize(root)
        for test in (TEST, COMMAND, EMISSION):
            run(test.split("::")[-1], root)


if __name__ == "__main__":
    if sys.argv[1:] != ["--focused-copy"]:
        raise SystemExit("usage: opt_linker_test.py --focused-copy")
    focused_copy()
