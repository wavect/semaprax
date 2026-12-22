"""Check one finite owned String variant function and replay every input."""

import argparse
from itertools import product
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import regression
import review
from regression import require


SCALARS = ("bool", "i64")
FIELDS = (*SCALARS, "string")
LENGTHS = {
    "core.string.len": lambda value: len(value.encode("utf-8")),
    "core.string.len_chars": len,
}
MAX_PARAMS = 4
INTERPRETER = "semaprax.interpret.internal-strings.v1"


def layout(nodes, variant):
    """Read declaration order and types from persistent member identities."""

    def children(parent, key, kind):
        ids = parent[key]
        require(len(set(ids)) == len(ids) <= 16, "invalid member count")
        for i, identity in enumerate(ids):
            child = nodes[identity]
            require(
                child["kind"] == kind
                and child["owner"] == parent["id"]
                and type(child["index"]) is int
                and child["index"] == i,
                "invalid member identity",
            )
            yield child

    require(variant["type_parameters"] == [], "monomorphic variant required")
    cases = {}
    for case in children(variant, "cases", "variant_case"):
        fields = {}
        for field in children(case, "fields", "case_field"):
            require(field["type_id"] in FIELDS, "unsupported owned payload")
            fields[field["id"]] = field["type_id"]
        cases[case["id"]] = fields
    require(
        any("string" in f.values() for f in cases.values()), "String field required"
    )
    return cases


def check_cleanup(plan, local, owner, cases):
    """Cross-check the local inventory only. The compiler owns plan replay."""
    require(
        plan["kind"] == "cleanup_plan" and plan["schema"] == "semaprax.cleanup-plan.v6",
        "expected owned cleanup plan",
    )
    slots = [
        s for s in plan["slots"] if s["storage"] == dict(kind="value", value=local)
    ]
    require(len(slots) == 1, "expected one local cleanup slot")
    shape = slots[0]["field_liveness_shape"]
    require(
        shape["kind"] == "variant" and shape["declaration"] == owner,
        "cleanup owner mismatch",
    )
    for case, (identity, fields) in zip(shape["cases"], cases.items(), strict=True):
        require(case["case"] == identity, "cleanup case mismatch")
        for member, (key, t) in zip(case["fields"], fields.items(), strict=True):
            leaf = member["shape"]
            require(
                member["field"] == key
                and (
                    (leaf["kind"] == "leaf" and leaf["lifecycle"] == "core.string.drop")
                    if t == "string"
                    else leaf["kind"] == "no_drop"
                ),
                "cleanup field mismatch",
            )


def members(expr, cases):
    pending = dict(cases[expr["case"]])
    for pair in expr["fields"]:
        key = pair["field"]
        require(key in pending, "unknown or duplicate field")
        yield key, pending.pop(key), pair
    require(not pending, "incomplete field list")


class Lower:
    """Check all syntax first. Only the selected branch executes for a tuple."""

    def __init__(self, variant, cases):
        self.owner = variant["id"]
        self.nominal = variant["type_id"]
        self.cases = cases
        self.steps = 0

    def term(self, e, env, t):
        self.steps += 1
        require(self.steps <= 512, "expression limit")
        mode = "value" if t in SCALARS else "own"
        require(
            e["type_id"] == t and e["ownership_mode"] == mode,
            "invalid type or ownership",
        )
        kind = e["kind"]
        if kind == "block":
            require(e["statements"] == [], "expected expression block")
            return self.term(e["tail"], env, t)
        if kind == "if":
            condition = self.term(e["condition"], env, "bool")
            yes = self.term(e["then"], env, t)
            no = self.term(e["else"], env, t)
            return lambda values: yes(values) if condition(values) else no(values)
        if t == self.nominal:
            require(
                kind == "construct_variant" and e["variant"] == self.owner,
                "expected direct owned constructor",
            )
            fields = [
                (key, self.term(pair["value"], env, ty))
                for key, ty, pair in members(e, self.cases)
            ]
            return lambda values: (e["case"], {k: fn(values) for k, fn in fields})
        require(t in FIELDS, "unsupported expression type")
        if kind == "place":
            p = e["place"]
            require(
                p["projections"] == [] and env.get(p["root"]) == t, "unsupported place"
            )
            return lambda values: values[p["root"]]
        if kind in ("int", "bool", "string"):
            v = e["value"]
            if kind == "int":
                require(
                    t == "i64" and str(int(v)) == v and -(1 << 63) <= int(v) < 1 << 63,
                    "invalid integer",
                )
                v = int(v)
            elif kind == "bool":
                require(t == "bool" and type(v) is bool, "invalid boolean")
            else:
                require(
                    t == "string" and len(v.encode("utf-8")) <= 4096, "invalid String"
                )
            return lambda values: v
        if kind == "binary":
            ty = e["left"]["type_id"]
            require(
                t == "bool" and ty in FIELDS and e["op"] in ("==", "!="),
                "unsupported operator",
            )
            left = self.term(e["left"], env, ty)
            right = self.term(e["right"], env, ty)
            return lambda values: (left(values) == right(values)) == (e["op"] == "==")
        if kind == "call":
            require(
                t == "i64" and e["callee"] in LENGTHS and len(e["args"]) == 1,
                "unsupported call",
            )
            value = self.term(e["args"][0], env, "string")
            return lambda values: LENGTHS[e["callee"]](value(values))
        raise ValueError("unsupported expression")

    def arms(self, match, local, env, t):
        subject = match["scrutinee"]
        require(
            match["kind"] == "match"
            and match["result_ownership_mode"] == "value"
            and match["ownership_mode"] == "own"
            and match["exhaustive"] is True
            and match["type_id"] == t
            and subject["kind"] == "place"
            and subject["type_id"] == self.nominal
            and subject["ownership_mode"] == "own"
            and subject["place"] == dict(root=local, projections=[]),
            "expected exhaustive match own of local",
        )
        arms = {}
        for arm in match["arms"]:
            p = arm["pattern"]
            require(
                arm["kind"] == "match_arm"
                and "guard" not in arm
                and p["kind"] == "variant_pattern"
                and p["variant"] == self.owner
                and p["case"] not in arms,
                "expected one unguarded pattern per case",
            )
            scope, bindings = dict(env), {}
            for key, ty, pair in members(p, self.cases):
                b = pair["binding"]
                require(
                    b["type_id"] == ty
                    and b["id"] not in scope
                    and b["ownership_mode"] == ("own" if ty == "string" else "value"),
                    "unsupported field binding",
                )
                scope[b["id"]] = ty
                bindings[b["id"]] = key
            arms[p["case"]] = bindings, self.term(arm["value"], scope, t)
        require(arms.keys() == self.cases.keys(), "missing case")
        return arms


def profile(graph, root):
    require(
        graph["schema"] == "semaprax.graph.v22"
        and graph["view"] == {"kind": "module"}
        and re.fullmatch("sha256:[0-9a-f]{64}", graph["revision"]),
        "unsupported graph",
    )
    require(graph["permits"] == [], "effects unsupported")
    nodes = {n["id"]: n for n in graph["nodes"]}
    require(len(nodes) == len(graph["nodes"]) <= 512, "invalid node inventory")
    variants = []
    for n in nodes.values():
        if n["identity_origin"] == "compiler_owned":
            continue
        require(
            n["persistent"] is True and n["identity_origin"] == "explicit",
            "explicit persistent identities required",
        )
        if n["kind"] == "function":
            require(n["effects"] == [], "effects unsupported")
            require(n["id"] in (root, graph["entrypoint"]), "extra function")
        elif n["kind"] == "variant":
            variants.append(n)
        else:
            require(
                n["kind"] in ("variant_case", "case_field"), "unsupported declaration"
            )
    require(len(variants) == 1, "one owned variant required")
    variant = variants[0]
    cases = layout(nodes, variant)
    lower = Lower(variant, cases)
    node = nodes[root]
    require(
        node["kind"] == "function"
        and node["identity_origin"] == "explicit"
        and set(node["calls"]) <= LENGTHS.keys(),
        "unsupported root or call",
    )
    t = node["return_type_id"]
    require(t in SCALARS and len(node["params"]) <= MAX_PARAMS, "unsupported signature")
    env = {}
    for p in node["params"]:
        require(
            p["type_id"] == "bool"
            and p["ownership_mode"] == "value"
            and p["id"] not in env,
            "expected bool inputs",
        )
        env[p["id"]] = "bool"
    require(
        node["requires_graph"] == [] and len(node["ensures_graph"]) == 1,
        "expected no requires and one ensures",
    )
    body = node["body"]
    require(
        body["kind"] == "block"
        and body["type_id"] == t
        and body["ownership_mode"] == "value"
        and len(body["statements"]) == 1,
        "expected a single local",
    )
    statement = body["statements"][0]
    binding = statement["binding"]
    require(
        statement["kind"] == "let"
        and binding["type_id"] == lower.nominal
        and binding["ownership_mode"] == "own",
        "expected owned let",
    )
    check_cleanup(node["cleanup"], binding["id"], lower.owner, cases)
    select = lower.term(statement["value"], env, lower.nominal)
    arms = lower.arms(body["tail"], binding["id"], env, t)
    result_id = node["result_id"]
    post = lower.term(node["ensures_graph"][0], {**env, result_id: t}, "bool")
    rows = []
    for args in product((False, True), repeat=len(env)):
        values = dict(zip(env, args, strict=True))
        case, fields = select(values)
        bindings, arm = arms[case]
        result = arm({**values, **{k: fields[v] for k, v in bindings.items()}})
        passed = post({**values, result_id: result})
        rows.append(
            dict(
                args=list(args), case=case, fields=fields, result=result, passed=passed
            )
        )
    return node, lower.owner, rows


def replay(compiler, work, data, revision, node, row):
    cmd = [compiler, "interpret-strings", "probe.spx", "--function", node["id"]]
    arguments = []
    for i, (p, arg) in enumerate(zip(node["params"], row["args"], strict=True)):
        literal = str(arg).lower()
        cmd.extend(["--arg", literal])
        arguments.append(dict(index=i, name=p["name"], type="bool", value=literal))
    code, raw = regression.run(work, cmd)
    envelope = review.decode(raw)
    _, sep, payload = raw[:-2].partition(b'"payload":')
    require(
        sep
        and raw.endswith(b"}\n")
        and envelope["schema"] == INTERPRETER
        and envelope["bytes"] == len(payload)
        and envelope["digest"]
        == regression.framed(
            b"semaprax.interpret.internal-strings.payload.v1", payload
        ),
        "interpreter envelope drift",
    )
    body = envelope["payload"]
    require(
        body["schema"] == INTERPRETER
        and body["source"]["revision"] == revision
        and body["source"]["sha256"]
        == regression.framed(b"semaprax.interpret.source.v1", data)
        and body["function"] == dict(stable_id=node["id"], name=node["name"])
        and review.encode(body["arguments"]) == review.encode(arguments)
        and (work / "probe.spx").read_bytes() == data,
        "interpreter binding drift",
    )
    expected = regression.POST
    if row["passed"]:
        expected = dict(
            kind="returned",
            type=node["return_type_id"],
            value=str(row["result"]).lower(),
        )
    require(
        code == (0 if row["passed"] else 1)
        and review.encode(body["outcome"]) == review.encode(expected),
        "graph and interpreter disagree",
    )
    return dict(interpreter=review.digest(raw), outcome=expected)


def tools():
    paths = [
        Path(m.__file__).resolve() for m in (sys.modules[__name__], regression, review)
    ]
    return {p.name: regression.file_digest(p) for p in paths}


def generate(compiler, source, root):
    trusted = tools()
    data = review.read(source, review.MAX_SOURCE)
    raw, binary = review.compile_snapshot(compiler, data)
    graph = review.decode(raw)
    node, owner, rows = profile(graph, root)
    with tempfile.TemporaryDirectory(prefix="owned-replay-") as directory:
        work = Path(directory)
        (work / "probe.spx").write_bytes(data)
        for row in rows:
            row["replay"] = replay(compiler, work, data, graph["revision"], node, row)
    require(
        tools() == trusted and regression.file_digest(compiler) == binary, "tool drift"
    )
    require(review.read(source, review.MAX_SOURCE) == data, "source drift")
    return dict(
        schema="semaprax.owned-variant-contract-check.v1",
        authority="none",
        status="proved" if all(r["passed"] for r in rows) else "refuted",
        engine="exhaustive_bool",
        interpreter=INTERPRETER,
        runtime_limits_proved=False,
        cleanup_verified_independently=False,
        tools=trusted,
        input=dict(
            source=review.digest(data),
            graph=review.digest(raw),
            compiler=binary,
            revision=graph["revision"],
            schema=graph["schema"],
        ),
        root=root,
        variant=owner,
        parameters=[p["id"] for p in node["params"]],
        ensures=node["ensures_graph"][0]["id"],
        rows=rows,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--root", required=True)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private absolute scratch required",
        )
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        report = generate(args.compiler, args.source, args.root)
        wire = review.encode(report)
        require(len(wire) <= review.MAX_REPORT, "report too large")
        if args.verify:
            require(
                prior == wire == review.read(args.verify, review.MAX_REPORT),
                "stale receipt",
            )
        sys.stdout.buffer.write(wire)
        return 0 if report["status"] == "proved" else 3
    except (
        OSError,
        ValueError,
        TypeError,
        LookupError,
        AttributeError,
        RecursionError,
        subprocess.SubprocessError,
    ) as err:
        print(f"Owned variant verification refused. {err}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
