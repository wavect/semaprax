"""Check depth, signed addition and post-failure recovery without timing."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
SOURCE = HERE / "seeded_sum.spx"
BATCH = HERE.parents[2] / "scripts/target_review/scalar_batch.mjs"
MAX = (1 << 63) - 1
LIMIT = 256
DEPTH = ["semaprax.runtime.v1", 1]
ADD = ["semaprax.arithmetic.v1", 1]
DEPTH_ERROR = (
    "SEMAPRAX runtime failure: call depth exceeded (256 frames)\n"
    "  help: a direct self call in tail position has no frame limit in a scalar "
    "function without effects or `ensures`; otherwise use a `while` loop; "
    "a function with many hundred local values counts as several frames\n"
)


def total(n):
    return n * (n + 1) // 2


# The base case consumes its own frame. Returning through n additions
# increases the running total monotonically by 1, 2, ..., n.
def oracle(n, base, *, main):
    if n + 1 + int(main) > LIMIT:
        return DEPTH
    answer = base + total(n)
    return ADD if answer > MAX else str(answer)


BOUND = MAX - total(254)
DIRECT_BOUND = MAX - total(255)
MAIN = ((254, BOUND), (254, BOUND + 1), (254, MAX), (255, BOUND))
RECOVER = (255, 0)
DIRECT = (
    MAIN[0],
    MAIN[1],  # final addition
    RECOVER,
    MAIN[2],  # first addition
    RECOVER,
    MAIN[3],  # main exhausts depth here, direct entry reaches the add
    RECOVER,
    (255, DIRECT_BOUND),
    (255, DIRECT_BOUND + 1),
    RECOVER,
    (255, MAX),
    RECOVER,
    (256, MAX),  # depth wins before even the first overflowing addition
    RECOVER,
)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def encode(value):
    return json.dumps(value, separators=(",", ":"), allow_nan=False).encode() + b"\n"


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def pin(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def invoke(work, *argv, data=b""):
    result = subprocess.run(
        argv,
        input=data,
        cwd=work,
        env=dict(HOME=str(work), TMPDIR=str(work), LC_ALL="C", PATH="/usr/bin:/bin"),
        capture_output=True,
        timeout=60,
    )
    return dict(
        exit=result.returncode, stdout=result.stdout.decode(), stderr=result.stderr.decode()
    )


def check(actual, code, out="", err=""):
    expected = dict(exit=code, stdout=out, stderr=err)
    require(actual == expected, ("unexpected process result", actual, expected))


def web(args, work):
    build = invoke(
        work, args.compiler, "build", "probe.spx", "--target", "web",
        "--export", "lib.down", "-o", "pkg",
    )
    check(build, 0, "built web package pkg\n")
    package = work / "pkg"
    manifest = pin(package / "semaprax.scalar-exports.json")
    request = ["lib.down", [[str(n), str(base)] for n, base in DIRECT]]
    data = encode(request)
    expected = dict(
        schema="semaprax.scalar-batch.v1",
        request=digest(data),
        package=manifest,
        results=[oracle(n, base, main=False) for n, base in DIRECT],
    )
    actual = invoke(work, args.node, BATCH, package, data=data)
    check(actual, 1, encode(expected).decode())
    return dict(request=request, exit=actual["exit"], reply=json.loads(actual["stdout"]))


def interpreter_outcome(expected):
    if expected == DEPTH:
        return {"kind": "call_depth_exceeded"}
    if expected == ADD:
        return {
            "kind": "failed",
            "status": {
                "schema": "semaprax.status.v1",
                "domain_id": "semaprax.arithmetic.v1",
                "code": 1,
                "class": "arithmetic",
                "retryable": False,
            },
        }
    return dict(kind="returned", type="i64", value=expected)


def main_entry(args, work, source, n, base):
    path = work / "probe.spx"
    path.write_bytes(source)
    expected = oracle(n, base, main=True)
    observed = invoke(work, args.compiler, "run", path.name, "--json")
    require(
        observed["exit"] == int(isinstance(expected, list)) and not observed["stderr"],
        observed,
    )
    payload = json.loads(observed["stdout"])["payload"]
    require(
        payload["function"] == dict(stable_id="app.main", name="main")
        and payload["arguments"] == []
        and payload["source"]["sha256"] == digest(
            b"semaprax.interpret.source.v1\0" + len(source).to_bytes(8, "little") + source
        )
        and encode(payload["outcome"]) == encode(interpreter_outcome(expected)),
        ("unexpected interpreter evidence", observed),
    )
    build = invoke(
        work, args.compiler, "build", path.name, "--target", "native", "-o", "app"
    )
    check(build, 0, "built native executable app\n")
    native = invoke(work, work / "app")
    if expected == DEPTH:
        check(native, 73, err=DEPTH_ERROR)
    elif expected == ADD:
        check(native, 71, err="SEMAPRAX checked arithmetic failure: addition overflow\n")
    else:
        check(native, 0, expected + "\n")
    require(path.read_bytes() == source, "source changed")
    return dict(
        args=[str(n), str(base)],
        source=digest(source),
        interpreter=dict(exit=observed["exit"], outcome=payload["outcome"]),
        native=native,
    )


def study(args, work):
    files = dict(
        compiler=args.compiler, node=args.node, batch=BATCH, fixture=SOURCE,
        driver=Path(__file__).resolve(),
    )
    tools = {name: pin(path) for name, path in files.items()}
    template = SOURCE.read_bytes()
    marker = b"sum(254, 9223372036854743422)"
    require(template.count(marker) == 1, "fixture entry drift")
    path = work / "probe.spx"
    path.write_bytes(template)
    direct = web(args, work)
    require(path.read_bytes() == template, "Web source changed")
    rows = []
    for i, (n, base) in enumerate(MAIN):
        case = work / str(i)
        case.mkdir()
        source = template.replace(marker, f"sum({n}, {base})".encode())
        rows.append(main_entry(args, case, source, n, base))
    require(tools == {name: pin(path) for name, path in files.items()}, "input drift")
    return dict(schema="semaprax.seeded-sum.v1", tools=tools, direct=direct, main=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--node", type=Path, default=shutil.which("node"))
    args = parser.parse_args()
    require(all(p and p.is_absolute() for p in vars(args).values()), "need absolute paths")
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        sys.stdout.buffer.write(encode(study(args, Path(dest))))
