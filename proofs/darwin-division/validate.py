"""Rebuild one checked arithmetic function and validate its linked arm64 entry."""

import argparse
import hashlib
import itertools
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
SHARED = HERE.parent / "darwin-countdown"
sys.path[:0] = [
    str(HERE),
    str(SHARED),
    str(HERE.parents[1] / "scripts/verification_audit"),
]
import check  # noqa: E402
import linked  # noqa: E402
from macho import require  # noqa: E402

SOURCE = "12d877992a347cd02da4c694409af400e86f988f01647629485dc3eb07e2fd82"
THEOREM = "1e352d95ac49b476300197e32fe53c176f975cd1138a1788a4af4839ffa2f803"
GRAPH = "a9387e38a8bb89b25f0193d36ba224519d595edb4b67d9f40944450de6d99672"
LO = -(1 << 63)
HI = (1 << 63) - 1
OPERANDS = (LO, LO + 1, -7, -3, -1, 0, 1, 3, 7, HI - 1, HI)
CASES = tuple(itertools.product(OPERANDS, repeat=2))
# The interpreter starts at zero. Probe the transition separately via the C ABI.
DEPTHS = tuple(
    itertools.product(((LO, -1), (LO, 0), (LO, 3), (-7, 3)), (255, 256, (1 << 32) - 1))
)


def file_id(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def read(path, maximum=1 << 20):
    require(path.is_file() and not path.is_symlink(), "regular file required")
    with path.open("rb") as f:
        data = f.read(maximum + 1)
    require(0 < len(data) <= maximum, "input size")
    return data


def tools(args):
    import z3

    require(
        platform.system() == "Darwin" and platform.machine() == "arm64",
        "expected Apple silicon Mac",
    )
    require(z3.get_version_string() == "5.5.0", "expected Z3 5.5.0")
    result = {
        name: file_id(getattr(args, name)) for name in ("helper", "clang", "lean")
    }
    result["drivers"] = {
        f.name: file_id(f)
        for f in [
            HERE / name
            for name in (
                "validate.py",
                "linked.py",
                "Division.lean",
                "driver.c",
                "division.spx",
                "emit.rs",
            )
        ]
        + [
            SHARED / name
            for name in ("machine.py", "decode.py", "state.py", "macho.py")
        ]
        + [Path(check.__file__)]
    }
    result["z3"] = z3.get_full_version()
    require(
        result["drivers"]["Division.lean"] == THEOREM
        and result["drivers"]["division.spx"] == SOURCE,
        "model changed",
    )
    return result


def command(work, *argv):
    env = {
        "LC_ALL": "C",
        "PATH": "/usr/bin:/bin",
        "TMPDIR": str(work),
        "HOME": str(work),
    }
    code, out, err = check.run_command(argv, work, env=env)
    require(code == 0 and not err, ("command failed", str(argv[0]), err[:200]))
    return out


def theorem(work, lean):
    version = command(work, lean, "--version").decode().strip()
    require(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
    inventory = command(work, lean, "-j1", HERE / "Division.lean").decode().splitlines()
    require(
        inventory
        == [
            f"'Division.{name}' depends on axioms: [propext, Classical.choice, Quot.sound]"
            for name in ("ordered", "truncate")
        ],
        "axiom inventory drift",
    )
    return dict(version=version, inventory=inventory)


def oracle(a, b):
    require(all(type(x) is int and LO <= x <= HI for x in (a, b)), "operand bounds")
    if b == 0 or (a == LO and b == -1):
        code = 4 if b == 0 else 5
        status = dict(
            schema="semaprax.status.v1",
            domain_id="semaprax.arithmetic.v1",
            code=code,
            **{"class": "arithmetic", "retryable": False},
        )
        return dict(
            kind="failed", status=status
        ), f"semaprax.arithmetic.v1|{code}\n".encode()
    magnitude = abs(a) // abs(b)
    value = -magnitude if (a < 0) != (b < 0) else magnitude
    return dict(kind="returned", type="i64", value=str(value)), f"ok|{value}\n".encode()


def selection(raw):
    require(linked.digest(raw) == GRAPH, "unexpected checked graph")
    graph = check.parse_json(raw)
    (node,) = [n for n in graph["nodes"] if n.get("id") == "lib.division"]
    params = node["params"]
    expr = node["body"]["tail"]
    (source,) = node["cleanup"]["status_sources"]
    require(
        node["persistent"]
        and not node["effects"]
        and not node["body"]["statements"]
        and [(p["name"], p["type_id"]) for p in params] == [("a", "i64"), ("b", "i64")]
        and node["return_type_id"] == expr["type_id"] == "i64"
        and expr["kind"] == "binary"
        and expr["op"] == "/"
        and [expr[k]["place"] for k in ("left", "right")]
        == [dict(root=p["id"], projections=[]) for p in params]
        and source["id"]["expression"] == expr["id"]
        and source["producer"]
        == dict(
            kind="checked_arithmetic",
            operation="div",
            normalized_cases=[
                dict(kind="division_by_zero", code=4),
                dict(kind="division_overflow", code=5),
            ],
        ),
        "checked division selection",
    )
    return graph["revision"]


def build(args, work):
    for name in ("division.spx", "driver.c"):
        (work / name).write_bytes(read(HERE / name))
    numbers = [str(x) for pair in CASES for x in pair]
    require(not command(work, args.helper, *numbers), "unexpected emitter stdout")
    revision = selection(read(work / "graph.json"))
    require(
        not command(
            work, args.clang, "-std=c11", "-O2", "-c", "driver.c", "-o", "driver.o"
        ),
        "compile output",
    )
    require(not command(work, args.clang, "driver.o", "-o", "probe"), "link output")
    return revision, read(work / "probe")


def cases(work, revision):
    rows = []
    for i, (a, b) in enumerate(CASES):
        raw = read(work / f"case-{i}.json", 65536)
        p = check.parse_json(raw)["payload"]
        expected, out = oracle(a, b)
        params = [
            dict(index=j, name=name, type="i64", value=str(x))
            for j, (name, x) in enumerate([("a", a), ("b", b)])
        ]
        require(
            p["source"]["revision"] == revision
            and p["function"]["stable_id"] == "lib.division"
            and p["arguments"] == params,
            "interpreter binding",
        )
        require(p["outcome"] == expected, "interpreter mismatch")
        native = command(work, work / "probe", str(a), str(b), "0")
        require(native == out, "native mismatch")
        rows.append(
            dict(
                a=str(a),
                b=str(b),
                envelope=linked.digest(raw),
                result=out.decode().strip(),
            )
        )
    depth_rows = []
    for (a, b), depth in DEPTHS:
        expected = b"semaprax.runtime.v1|1\n" if depth >= 256 else oracle(a, b)[1]
        native = command(work, work / "probe", str(a), str(b), str(depth))
        require(native == expected, "native depth mismatch")
        depth_rows.append(
            dict(a=str(a), b=str(b), depth=depth, result=native.decode().strip())
        )
    return rows, depth_rows


def study(args):
    ids = tools(args)
    prior = read(args.verify) if args.verify else None
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        lean = theorem(work, args.lean)
        revision, image = build(args, work)
        machine = linked.prove(image)
        observed, depths = cases(work, revision)
        files = {
            name: file_id(work / name)
            for name in (
                "division.spx",
                "graph.json",
                "driver.c",
                "generated.c",
                "driver.o",
                "probe",
            )
        }
        require(
            files["probe"] == linked.digest(image)
            and files["graph.json"] == GRAPH
            and files["division.spx"] == SOURCE
            and files["driver.c"] == ids["drivers"]["driver.c"],
            "artifact drift",
        )
    require(ids == tools(args), "tool drift")
    result = dict(
        schema="semaprax.darwin-division.v1",
        tools=ids,
        files=files,
        revision=revision,
        lean=lean,
        machine=machine,
        cases=observed,
        native_depths=depths,
    )
    raw = json.dumps(result, separators=(",", ":"), sort_keys=True).encode() + b"\n"
    require(prior is None or prior == raw, "receipt mismatch")
    return raw


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("helper", "clang", "lean", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    require(
        all(p is None or p.is_absolute() for p in vars(args).values()),
        "absolute paths required",
    )
    sys.stdout.buffer.write(study(args))


if __name__ == "__main__":
    try:
        main()
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        subprocess.SubprocessError,
    ) as err:
        print("division refused", err, file=sys.stderr)
        sys.exit(2)
