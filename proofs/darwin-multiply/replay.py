"""Rebuild one checked arithmetic function and validate its linked arm64 entry."""

import argparse
import itertools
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
    OPERANDS,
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
import multiply as entry  # noqa: E402

SOURCE = "e11ff87f48abec098a4c2551860a05c12e695ad8105c9ce69259795c8fd46e78"
THEOREM = "c6bf001b40a6de797219b6a0abaa8e7cdf1477297d93a44dd4485789c4d00881"
GRAPH = "51b190b40cf9ef3355dbe3c7b473315f2f3920113519ec7aa20778773e36d04d"
GENERATED = "d01727c23a6fa6c686fb16dd698d317e34cf0c0469fbfc4f2aa0ec99a3aff468"
DRIVER = "6a5483938789a89f744756338d2569abee9124c48ac244847aea9a2721feb8a6"


# The two adjacent integers straddle the last representable positive square.
CASES = tuple(itertools.product(OPERANDS + (3037000499, 3037000500), repeat=2))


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
                "multiply.py",
                "Multiply.lean",
                "driver.c",
                "multiply.spx",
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
        result["drivers"]["Multiply.lean"] == THEOREM
        and result["drivers"]["multiply.spx"] == SOURCE
        and result["drivers"]["driver.c"] == DRIVER,
        "model changed",
    )
    return result


def theorem(work, lean):
    version = command(work, lean, "--version").decode().strip()
    require(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
    inventory = command(work, lean, "-j1", HERE / "Multiply.lean").decode().splitlines()
    require(
        inventory
        == [
            f"'Multiply.{name}' depends on axioms: [propext, Classical.choice, Quot.sound]"
            for name in ("exactProduct", "low", "accepted", "ordered")
        ],
        "axiom inventory drift",
    )
    return dict(version=version, inventory=inventory)


def oracle(a, b):
    require(all(type(x) is int and LO <= x <= HI for x in (a, b)), "operand bounds")
    value = a * b
    if not LO <= value <= HI:
        code = 3
        status = dict(
            schema="semaprax.status.v1",
            domain_id="semaprax.arithmetic.v1",
            code=code,
            **{"class": "arithmetic", "retryable": False},
        )
        return dict(
            kind="failed", status=status
        ), f"semaprax.arithmetic.v1|{code}\n".encode()
    return dict(kind="returned", type="i64", value=str(value)), f"ok|{value}\n".encode()


def selection(raw):
    require(entry.digest(raw) == GRAPH, "unexpected checked graph")
    graph = check.parse_json(raw)
    (node,) = [n for n in graph["nodes"] if n.get("id") == "lib.multiply"]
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
        and expr["op"] == "*"
        and [expr[k]["place"] for k in ("left", "right")]
        == [dict(root=p["id"], projections=[]) for p in params]
        and source["id"]["expression"] == expr["id"]
        and source["producer"]
        == dict(
            kind="checked_arithmetic",
            operation="mul",
            normalized_cases=[
                dict(kind="mul_overflow", code=3),
            ],
        ),
        "checked multiply selection",
    )
    return graph["revision"]


def build(args, work):
    for name in ("multiply.spx", "driver.c"):
        (work / name).write_bytes(read(HERE / name))
    require(
        file_id(work / "multiply.spx") == SOURCE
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
            and p["function"]["stable_id"] == "lib.multiply"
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
                "multiply.spx",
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
            and files["multiply.spx"] == SOURCE
            and files["generated.c"] == GENERATED
            and files["driver.c"] == DRIVER,
            "artifact drift",
        )
    require(ids == tools(args), "tool drift")
    result = dict(
        schema="semaprax.darwin-multiply.v1",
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
        print("multiply refused", err, file=sys.stderr)
        sys.exit(2)
