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

SOURCE = "a729d5a90620a6d0850d3f5296494a7ed92e3cc90bd43c761eb6305dd01cbc7f"
THEOREM = "a19239dac9ed2186dee2f5e0540eb8be0c1e8b7139696e433aca0fad24fe39d4"
GRAPH = "f5ec683190f9e28147b4b7449794c44ebc549f2e169763695f8dbf6254d9d473"
LO = -(1 << 63)
HI = (1 << 63) - 1
CASES = tuple(itertools.product((LO, LO + 1, -1, 0, 1, HI - 1, HI), repeat=2))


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
                "Distance.lean",
                "driver.c",
                "distance.spx",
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
        result["drivers"]["Distance.lean"] == THEOREM
        and result["drivers"]["distance.spx"] == SOURCE,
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
    inventory = command(work, lean, "-j1", HERE / "Distance.lean").decode().splitlines()
    require(
        inventory
        == [
            f"'Distance.{name}' depends on axioms: [propext, {extra}Quot.sound]"
            for name, extra in (
                ("ordered", ""),
                ("exact", "Classical.choice, "),
                ("wide", "Classical.choice, "),
            )
        ],
        "axiom inventory drift",
    )
    return dict(version=version, inventory=inventory)


def oracle(a, b):
    require(all(type(x) is int and LO <= x <= HI for x in (a, b)), "operand bounds")
    d = a - b
    if d < LO or d > HI or d == LO:
        code = 8 if d == LO else 2
        status = dict(
            schema="semaprax.status.v1",
            domain_id="semaprax.arithmetic.v1",
            code=code,
            **{"class": "arithmetic", "retryable": False},
        )
        return dict(
            kind="failed", status=status
        ), f"semaprax.arithmetic.v1|{code}\n".encode()
    return dict(
        kind="returned", type="i64", value=str(abs(d))
    ), f"ok|{abs(d)}\n".encode()


def build(args, work):
    for name in ("distance.spx", "driver.c"):
        (work / name).write_bytes(read(HERE / name))
    numbers = [str(x) for pair in CASES for x in pair]
    require(not command(work, args.helper, *numbers), "unexpected emitter stdout")
    raw = read(work / "graph.json")
    require(linked.digest(raw) == GRAPH, "unexpected checked graph")
    graph = check.parse_json(raw)
    (node,) = [n for n in graph["nodes"] if n.get("id") == "lib.distance"]
    require(
        [p["name"] for p in node["params"]] == ["a", "b"]
        and node["persistent"]
        and not node["effects"],
        "selection",
    )
    require(
        not command(
            work, args.clang, "-std=c11", "-O2", "-c", "driver.c", "-o", "driver.o"
        ),
        "compile output",
    )
    require(not command(work, args.clang, "driver.o", "-o", "probe"), "link output")
    return graph["revision"], read(work / "probe")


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
            and p["function"]["stable_id"] == "lib.distance"
            and p["arguments"] == params,
            "interpreter binding",
        )
        require(p["outcome"] == expected, "interpreter mismatch")
        native = command(work, work / "probe", str(a), str(b))
        require(native == out, "native mismatch")
        rows.append(
            dict(
                a=str(a),
                b=str(b),
                envelope=linked.digest(raw),
                result=out.decode().strip(),
            )
        )
    return rows


def study(args):
    ids = tools(args)
    prior = read(args.verify) if args.verify else None
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        lean = theorem(work, args.lean)
        revision, image = build(args, work)
        machine = linked.prove(image)
        observed = cases(work, revision)
        files = {
            name: file_id(work / name)
            for name in (
                "distance.spx",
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
            and files["distance.spx"] == SOURCE
            and files["driver.c"] == ids["drivers"]["driver.c"],
            "artifact drift",
        )
    require(ids == tools(args), "tool drift")
    result = dict(
        schema="semaprax.darwin-distance.v1",
        tools=ids,
        files=files,
        revision=revision,
        lean=lean,
        machine=machine,
        cases=observed,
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
        print("distance refused", err, file=sys.stderr)
        sys.exit(2)
