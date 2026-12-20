"""Cross-check every minimal relaxation with finite cells and fresh source proofs."""

import argparse
import importlib.util
from itertools import product
import json
import operator
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("vera_measure", HERE / "measure.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
require = m.require
GRAPH = m.ROOT / "scripts/graph_review"
CASES = {
    "independent": ("x != 42", "x == 0", "x != 0", "y == 0", "y != 0"),
    "overlap": ("x != 42", "x >= 0", "x < 0", "x == 0"),
    "division": ("x != 0", "x == 0"),
    "feasible": ("x != 42", "x >= 0", "x == 0"),
}
OPS = {"!=": operator.ne, "==": operator.eq, ">=": operator.ge, "<": operator.lt}
# Representatives of (-inf,0), {0}, (0,42), {42}, (42,+inf).
CELLS = (-1, 0, 1, 42, 43)


def names(case):
    return "xy" if case == "independent" else "x"


def fixtures(case, removed=()):
    params = names(case)
    clauses = [c for i, c in enumerate(CASES[case]) if i not in removed]
    # Vera indexes repeated parameters of one type from the right.
    x = f"@Int.{len(params) - 1}"
    vera = "public fn score(" + ", ".join(["@Int"] * len(params)) + " -> @Int)\n"
    spx = (
        'module probe;\n\n@id("probe.score")\nfn score('
        + ", ".join(f"{p}: i64" for p in params)
        + ") -> i64\n"
    )
    for clause in clauses:
        param = x if clause[0] == "x" else "@Int.0"
        vera += f"  requires({param}{clause[1:]})\n"
        spx += f"    requires {clause}\n"
    if case == "division":
        vpost, post, vbody, body = "true", "true", "1 / @Int.0", "1 / x"
    else:
        vpost, post, vbody, body = "@Int.result == 0", "result == 0", x, "x"
    vera += f"  ensures({vpost})\n  effects(pure)\n{{\n  {vbody}\n}}\n"
    spx += f"    ensures {post}\n{{\n    {body}\n}}\n\n"
    spx += '@id("app.main")\nfn main() -> i64\n    ensures result == 0\n{\n    0\n}\n'
    return vera.encode(), spx.encode()


def violations(case, args):
    env = dict(zip(names(case), args, strict=True))
    bad = set()
    for i, c in enumerate(CASES[case]):
        name, op, n = c.split()
        require(op in OPS and n in ("0", "42"), "unsupported cell partition")
        if not OPS[op](env[name], int(n)):
            bad.add(i)
    return bad


def enumerate_sets(case):
    size = len(CASES[case])
    cells = [
        (args, violations(case, args))
        for args in product(CELLS, repeat=len(names(case)))
    ]
    unsat = []
    for mask in range(1 << size):
        keep = {i for i in range(size) if mask & (1 << i)}
        if all(keep & bad for _, bad in cells):
            unsat.append(keep)

    def minimal(sets):
        rows = {tuple(sorted(s)) for s in sets if not any(t < s for t in sets)}
        return [list(r) for r in sorted(rows, key=lambda r: (len(r), r))]

    choices = minimal([bad for _, bad in cells])
    if not unsat:
        choices = []
    return dict(
        conflicts=minimal(unsat),
        choices=choices,
        counts=dict(
            conflicting=len(unsat), satisfiable=(1 << size) - len(unsat), unsafe=0
        ),
    )


def witness(case, arguments, removed):
    require(
        type(arguments) is list and len(arguments) == len(names(case)),
        "wrong argument count",
    )
    values = []
    for text in arguments:
        require(type(text) is str and 0 < len(text) <= 20, "invalid model")
        n = int(text)
        require(str(n) == text and -(1 << 63) <= n < (1 << 63), "invalid integer")
        values.append(n)
    require(
        violations(case, values) == set(removed),
        "model does not witness minimal relaxation",
    )


def expected_phase(case, removed):
    for args in product(CELLS, repeat=len(names(case))):
        if violations(case, args) <= set(removed):
            if case == "division":
                if args[0] == 0:
                    return "body"
            elif args[0] != 0:
                return "ensures"
    return None


def check_analysis(case, analysis):
    oracle = enumerate_sets(case)
    if not oracle["conflicts"]:
        require(analysis == dict(status="satisfiable"), "failed feasible control")
        return []
    choices = analysis["choices"]
    require(
        analysis["status"] == "explained"
        and len(analysis["clauses"])
        == len(set(analysis["clauses"]))
        == len(CASES[case])
        and all(type(i) is str and i for i in analysis["clauses"])
        and encode(analysis["counts"]) == encode(oracle["counts"])
        and encode(analysis["conflicts"]) == encode(oracle["conflicts"])
        and encode([c["remove"] for c in choices]) == encode(oracle["choices"])
        and type(analysis["minimum_deletions"]) is int
        and analysis["minimum_deletions"] == len(oracle["choices"][0]),
        "cell oracle disagreement",
    )
    for choice in choices:
        removed = choice["remove"]
        witness(case, choice["arguments"], removed)
        phase = expected_phase(case, removed)
        result = choice["projection"]
        if phase is None:
            require(result == dict(status="proved", failure=None), "expected proof")
        else:
            require(
                result["status"] == "refuted" and result["failure"]["phase"] == phase,
                "wrong projection",
            )
    return choices


def encode(value):
    return json.dumps(value, sort_keys=True, allow_nan=False).encode()


def vera_result(case, source, raw, code, original):
    summary = m.semantic_verify(raw, code)
    hits = [d for d in m.decode(raw)["diagnostics"] if d.get("error_code") == "E538"]
    result = dict(ok=summary["ok"], diagnostics=summary["diagnostics"], site=None)
    if original and case != "feasible":
        require(not summary["ok"] and len(hits) == 1, "missing E538")
        site = hits[0]["location"]
        line = site["line"]
        require(
            site["file"] == "probe.vera"
            and type(line) is int
            and 2 <= line < 2 + len(CASES[case])
            and site["column"] == 3
            and hits[0]["source_line"] == source.decode().splitlines()[line - 1],
            "invalid E538 location",
        )
        result["site"] = dict(index=line - 2, clause=CASES[case][line - 2])
    else:
        require(
            not hits and (not original or summary["ok"]),
            "unexpected E538 or failed control",
        )
    return result


def compare_proof(proof, choice):
    (row,) = [r for r in proof["rows"] if r["id"] == "probe.score"]
    result = choice["projection"]
    require(
        row["status"] == proof["status"] == result["status"], "fresh proof disagreement"
    )
    failed = [o for o in row["obligations"] if o["status"] == "refuted"]
    if result["status"] == "proved":
        require(
            not failed and all(o["status"] == "proved" for o in row["obligations"]),
            "incomplete fresh proof",
        )
        return None
    (part,) = failed
    require(
        all(part[k] == result["failure"][k] for k in ("phase", "index", "reason")),
        "wrong failing obligation",
    )
    replay = part["replay"]
    require(
        replay["interpreter"] and replay["trace"] and replay["status"], "missing replay"
    )
    return part


def run(compiler, scratch):
    require(
        scratch.is_absolute() and scratch.is_dir(), "private absolute scratch required"
    )
    files = dict(
        compiler=compiler,
        driver=Path(__file__).resolve(),
        measure=HERE / "measure.py",
        source_measure=Path(m.k.__file__),
        profile=GRAPH / "conflict_sets.py",
        body=GRAPH / "prove_body.py",
    )

    def pins():
        return {k: m.file_hash(p) for k, p in files.items()}

    tools = pins()
    identity = m.vera_identity()
    observations = {}
    engine = None
    with tempfile.TemporaryDirectory(prefix="conflict-trial-", dir=scratch) as root:
        work = Path(root)
        env = dict(HOME=root, TMPDIR=root, LC_ALL="C", PATH="/usr/bin:/bin")
        vp, sp = work / "probe.vera", work / "probe.spx"

        def execute(case, choice=None):
            nonlocal engine
            original = choice is None
            v, s = fixtures(case, () if original else choice["remove"])
            vp.write_bytes(v)
            sp.write_bytes(s)
            vc, vr, ve = m.invoke(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    "-c",
                    "from vera.cli import main; main()",
                    "verify",
                    "--json",
                    vp.name,
                ],
                work,
                env,
            )
            driver = files["profile" if original else "body"]
            cmd = [
                sys.executable,
                "-I",
                "-B",
                driver,
                "--compiler",
                compiler,
                "--scratch",
                work,
                "--source",
                sp,
            ]
            if original:
                cmd += ["--root", "probe.score"]
            sc, sr, se = m.invoke(cmd, work, env)
            require(
                not ve and not se and vp.read_bytes() == v and sp.read_bytes() == s,
                "source or tool drift",
            )
            doc = m.decode(sr)
            require(doc["authority"] == "none", "unexpected authority")
            if original:
                require(
                    sc == 0
                    and doc["schema"] == "semaprax.conflict-sets.v1"
                    and doc["driver"] == tools["profile"]
                    and doc["root"] == "probe.score",
                    "invalid profile",
                )
            proof = doc["proof"] if original else doc
            if engine is None:
                engine = proof["tools"]
            require(
                proof["schema"] == "semaprax.body-proof.v1"
                and proof["authority"] == "none"
                and proof["compiler"] == tools["compiler"]
                and proof["source"] == m.k.sha256(s)
                and proof["tools"] == engine,
                "proof binding drift",
            )
            result = dict(
                vera=vera_result(case, v, vr, vc, original),
                sources=dict(vera=m.k.sha256(v), semaprax=m.k.sha256(s)),
                graph=proof["graph"],
                report=m.k.sha256(sr),
            )
            if original:
                result["analysis"] = doc["analysis"]
                result["clauses"] = list(CASES[case])
            else:
                require(
                    sc == (0 if proof["status"] == "proved" else 3),
                    "unexpected fresh exit",
                )
                result.update(
                    remove=choice["remove"],
                    status=proof["status"],
                    failure=compare_proof(proof, choice),
                )
            return result

        for case in CASES:
            result = execute(case)
            choices = check_analysis(case, result["analysis"])
            result["fresh"] = [execute(case, choice) for choice in choices]
            observations[case] = result

    require(pins() == tools and m.vera_identity() == identity, "tool drift")
    return dict(
        schema="semaprax.vera-conflict-trial.v1",
        authority="none",
        tools=tools,
        engine=engine,
        vera=identity,
        observations=observations,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    try:
        raw = encode(run(args.compiler, args.scratch)) + b"\n"
        require(len(raw) <= m.LIMIT, "capture too large")
        if args.verify:
            require(
                args.verify.is_absolute()
                and args.verify.is_file()
                and args.verify.stat().st_size <= m.LIMIT
                and args.verify.read_bytes() == raw,
                "stale capture",
            )
        sys.stdout.buffer.write(raw)
        return 0
    except (
        ValueError,
        TypeError,
        OSError,
        AttributeError,
        KeyError,
        ImportError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Conflict trial refused. {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
