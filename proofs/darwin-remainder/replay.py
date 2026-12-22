"""Rebuild one checked arithmetic function and validate its linked arm64 entry."""

import argparse
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
DIVISION = HERE.parent / "darwin-division"
sys.path[:0] = [str(DIVISION), str(HERE)]
# The quotient probe sets up the countdown model and verification audit imports.
from validate import (  # noqa: E402
    CASES,
    DEPTHS,
    HI,
    LO,
    SHARED,
    check,
    command,
    file_id,
    read,
    require,
)
import remainder as entry  # noqa: E402

SOURCE = "0045b7e057eadaa7bbac15b57bc909a078e7828865da87d5c99f1f9dfb757e32"
THEOREM = "8a2ab8c8841d26e612560ec6c71c2859c9e109899008ec42b353d1760d3a2c5c"
GRAPH = "5199348e743fa812e0382a7d0421c736069d0576332f9b4e0db01b69a84b8743"
GENERATED = "8a3cdef33aee1257b0dc006f0789f38f3325320cef238caf24f10bc394e0d832"
DRIVER = "ec8e380e7805fc297f4609cfa2c08bbba75cba5ba745b49c982ca55cb13b1225"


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
                "replay.py",
                "remainder.py",
                "Remainder.lean",
                "driver.c",
                "remainder.spx",
                "emit.rs",
            )
        ]
        + [
            SHARED / name
            for name in ("machine.py", "decode.py", "state.py", "macho.py")
        ]
        + [Path(check.__file__), DIVISION / "linked.py", DIVISION / "validate.py"]
    }
    result["z3"] = z3.get_full_version()
    require(
        result["drivers"]["Remainder.lean"] == THEOREM
        and result["drivers"]["remainder.spx"] == SOURCE
        and result["drivers"]["driver.c"] == DRIVER,
        "model changed",
    )
    return result


def theorem(work, lean):
    version = command(work, lean, "--version").decode().strip()
    require(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
    inventory = (
        command(work, lean, "-j1", HERE / "Remainder.lean").decode().splitlines()
    )
    require(
        inventory
        == [
            "'Remainder.ordered' depends on axioms: [propext, Classical.choice, Quot.sound]",
            "'Remainder.signedMagnitude' depends on axioms: [propext, Quot.sound]",
            "'Remainder.truncate' depends on axioms: [propext, Classical.choice, Quot.sound]",
        ],
        "axiom inventory drift",
    )
    return dict(version=version, inventory=inventory)


def oracle(a, b):
    require(all(type(x) is int and LO <= x <= HI for x in (a, b)), "operand bounds")
    if b == 0 or (a == LO and b == -1):
        code = 6 if b == 0 else 7
        status = dict(
            schema="semaprax.status.v1",
            domain_id="semaprax.arithmetic.v1",
            code=code,
            **{"class": "arithmetic", "retryable": False},
        )
        return dict(
            kind="failed", status=status
        ), f"semaprax.arithmetic.v1|{code}\n".encode()
    # Do not use Python's signed %, which rounds the quotient down.
    magnitude = abs(a) % abs(b)
    value = -magnitude if a < 0 else magnitude
    quotient = abs(a) // abs(b)
    if (a < 0) != (b < 0):
        quotient = -quotient
    require(a == quotient * b + value and abs(value) < abs(b), "oracle decomposition")
    return dict(kind="returned", type="i64", value=str(value)), f"ok|{value}\n".encode()


def selection(raw):
    require(entry.digest(raw) == GRAPH, "unexpected checked graph")
    graph = check.parse_json(raw)
    (node,) = [n for n in graph["nodes"] if n.get("id") == "lib.remainder"]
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
        and expr["op"] == "%"
        and [expr[k]["place"] for k in ("left", "right")]
        == [dict(root=p["id"], projections=[]) for p in params]
        and source["id"]["expression"] == expr["id"]
        and source["producer"]
        == dict(
            kind="checked_arithmetic",
            operation="rem",
            normalized_cases=[
                dict(kind="remainder_by_zero", code=6),
                dict(kind="remainder_overflow", code=7),
            ],
        ),
        "checked remainder selection",
    )
    return graph["revision"]


def build(args, work):
    for name in ("remainder.spx", "driver.c"):
        (work / name).write_bytes(read(HERE / name))
    require(
        file_id(work / "remainder.spx") == SOURCE
        and file_id(work / "driver.c") == DRIVER,
        "unreviewed inputs",
    )
    numbers = [str(x) for pair in CASES for x in pair]
    require(not command(work, args.helper, *numbers), "unexpected emitter stdout")
    revision = selection(read(work / "graph.json"))
    require(
        entry.digest(read(work / "generated.c")) == GENERATED, "unreviewed generated C"
    )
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
            and p["function"]["stable_id"] == "lib.remainder"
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
                envelope=entry.digest(raw),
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
        machine = entry.prove(image)
        observed, depths = cases(work, revision)
        files = {
            name: file_id(work / name)
            for name in (
                "remainder.spx",
                "graph.json",
                "driver.c",
                "generated.c",
                "driver.o",
                "probe",
            )
        }
        require(
            files["probe"] == entry.digest(image)
            and files["graph.json"] == GRAPH
            and files["remainder.spx"] == SOURCE
            and files["generated.c"] == GENERATED
            and files["driver.c"] == DRIVER,
            "artifact drift",
        )
    require(ids == tools(args), "tool drift")
    result = dict(
        schema="semaprax.darwin-remainder.v1",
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
        print("remainder refused", err, file=sys.stderr)
        sys.exit(2)
