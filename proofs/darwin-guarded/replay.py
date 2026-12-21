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

SOURCE = "916de66d93d758e7192f1bafbe7ab07932fa68c8f88e7963db88cf4f1e775a5e"
GRAPH = "a55881bd87635877e206e8a3fe0e016f9bbb006b8072a0671e3d0adbe4311418"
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
            (
                HERE.parents[1] / "benchmarks/cross-language-v1/thera/cases/guarded.spx"
                if name == "guarded.spx"
                else HERE / name
            )
            for name in (
                "replay.py",
                "linked.py",
                "Guarded.lean",
                "driver.c",
                "guarded.spx",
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
        result["drivers"]["guarded.spx"] == SOURCE,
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
    inventory = command(work, lean, "-j1", HERE / "Guarded.lean").decode().splitlines()
    require(
        inventory
        == [
            f"'Guarded.{name}' depends on axioms: [propext]"
            for name in ("zero_short_circuits", "overflow", "depth_first")
        ],
        "axiom inventory",
    )
    return dict(version=version, inventory=inventory)


def oracle(a, b):
    require(all(type(x) is int and LO <= x <= HI for x in (a, b)), "operand bounds")
    if b == 0:
        return dict(kind="returned", type="i64", value="0"), b"ok|0\n"
    if a == LO and b == -1:
        status = dict(
            schema="semaprax.status.v1",
            domain_id="semaprax.arithmetic.v1",
            code=5,
            **{"class": "arithmetic", "retryable": False},
        )
        return dict(kind="failed", status=status), b"semaprax.arithmetic.v1|5\n"
    magnitude = abs(a) // abs(b)
    quotient = -magnitude if (a < 0) != (b < 0) else magnitude
    value = int(quotient > 3)
    return dict(kind="returned", type="i64", value=str(value)), f"ok|{value}\n".encode()


def selection(raw):
    require(linked.digest(raw) == GRAPH, "unexpected checked graph")
    graph = check.parse_json(raw)
    (node,) = [n for n in graph["nodes"] if n.get("id") == "app.guarded"]
    require(
        node["persistent"]
        and not node["effects"]
        and not node["requires_graph"]
        and not node["ensures_graph"]
        and not node["calls"]
        and [(p["name"], p["type_id"]) for p in node["params"]]
        == [("x", "i64"), ("y", "i64")],
        "graph signature",
    )
    tail = node["body"]["tail"]

    def expression(e):
        if e["kind"] == "block":
            require(not e["statements"], "unexpected statements")
            return expression(e["tail"])
        if e["kind"] == "binary":
            return e["op"], expression(e["left"]), expression(e["right"])
        if e["kind"] == "place":
            require(not e["place"]["projections"], "unexpected projection")
            (param,) = [p for p in node["params"] if p["id"] == e["place"]["root"]]
            return param["name"]
        require(e["kind"] == "int" and e["type_id"] == "i64", "unexpected literal")
        return e["value"]

    require(
        not node["body"]["statements"]
        and tail["kind"] == "if"
        and expression(tail["condition"])
        == ("&&", ("!=", "y", "0"), (">", ("/", "x", "y"), "3"))
        and expression(tail["then"]) == "1"
        and expression(tail["else"]) == "0",
        "graph expression",
    )
    return graph["revision"]


def build(args, work):
    for name in ("guarded.spx", "driver.c"):
        (work / name).write_bytes(
            read(
                HERE.parents[1] / "benchmarks/cross-language-v1/thera/cases/guarded.spx"
                if name == "guarded.spx"
                else HERE / name
            )
        )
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
            for j, (name, x) in enumerate([("x", a), ("y", b)])
        ]
        require(
            p["source"]["revision"] == revision
            and p["function"]["stable_id"] == "app.guarded"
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
        mutations = linked.mutation_controls(image)
        observed, depths = cases(work, revision)
        files = {
            name: file_id(work / name)
            for name in (
                "guarded.spx",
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
            and files["guarded.spx"] == SOURCE
            and files["driver.c"] == ids["drivers"]["driver.c"],
            "artifact drift",
        )
    require(ids == tools(args), "tool drift")
    result = dict(
        schema="semaprax.darwin-guarded.v1",
        tools=ids,
        files=files,
        revision=revision,
        lean=lean,
        machine=machine,
        mutations=mutations,
        cases=observed,
        native_depths=depths,
    )
    raw = json.dumps(result, separators=(",", ":"), sort_keys=True).encode() + b"\n"
    require(prior is None or read(args.verify) == prior == raw, "receipt mismatch")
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
        print("guarded refused", err, file=sys.stderr)
        sys.exit(2)
