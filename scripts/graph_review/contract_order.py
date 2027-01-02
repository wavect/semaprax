"""Exact positional contract comparison for a closed scalar order fragment."""

import argparse
import hashlib
from itertools import product
import operator
from pathlib import Path
import sys
import subprocess

if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import api_diff  # noqa: E402
import impact  # noqa: E402
import review  # noqa: E402

LO, HI = -(1 << 63), (1 << 63) - 1
PROFILE = "semaprax.integer-order.v1"
OPS = {
    "==": operator.eq,
    "!=": operator.ne,
    "<": operator.lt,
    ">": operator.gt,
    "<=": operator.le,
    ">=": operator.ge,
    "&&": operator.and_,
    "||": operator.or_,
}
MAX_STEPS = 8_000_000


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


class Contract:
    """Parse both sides of every expression before any valuation is tried."""

    def __init__(self, node):
        self.signature = api_diff.signature(node)
        params = node["params"]
        self.types = tuple(p["type_id"] for p in params)
        self.result = node["return_type_id"]
        require(
            len(params) <= 4
            and node["effects"] == []
            and all(
                p["type_id"] in ("bool", "i64") and p["ownership_mode"] == "value"
                for p in [*params, node["result"]]
            ),
            "expected pure scalar signature",
        )
        self.constants = {LO, HI}
        self.size = 0
        self.folded = False
        self.slots = {p["id"]: (i, p["type_id"]) for i, p in enumerate(params)}
        require(
            len(self.slots) == len(params)
            and node["result_id"] == node["result"]["id"]
            and node["result_id"] not in self.slots,
            "ambiguous slots",
        )
        self.pre = self.clauses(node["requires_graph"])
        self.slots[node["result_id"]] = (len(params), self.result)
        self.post = self.clauses(node["ensures_graph"])

    def clauses(self, trees):
        require(type(trees) is list and len(trees) <= 32, "contract count")
        predicates = [self.parse(t, "bool") for t in trees]
        return lambda env: all(test(env) for test in predicates)

    def constant(self, e, charge=True):
        """Evaluate only checked i64 literal arithmetic, never variables or calls."""
        if charge:
            self.size += 1
        require(
            self.size <= 256
            and e.get("type_id") == "i64"
            and e.get("ownership_mode") == "value",
            "constant node budget or type",
        )
        kind = e.get("kind")
        if kind == "int":
            value = e.get("value")
            require(type(value) is str and len(value) <= 20, "signed literal")
            n = int(value)
            require(str(n) == value and LO <= n <= HI, "signed literal")
            self.constants.add(n)
            return n
        if kind == "unary" and e.get("op") == "-":
            n = -self.constant(e["value"])
        else:
            require(
                kind == "binary" and e.get("op") in ("+", "-", "*", "/", "%"),
                "outside comparison fragment",
            )
            left = self.constant(e["left"])
            right = self.constant(e["right"])
            op = e["op"]
            if op == "+":
                n = left + right
            elif op == "-":
                n = left - right
            elif op == "*":
                n = left * right
            else:
                require(
                    right != 0 and not (left == LO and right == -1),
                    "constant division failure",
                )
                q = (abs(left) // abs(right)) * (-1 if (left < 0) != (right < 0) else 1)
                n = q if op == "/" else left - q * right
        require(LO <= n <= HI, "constant overflow")
        self.constants.add(n)
        return n

    def parse(self, e, t):
        self.size += 1
        require(
            self.size <= 256
            and t in ("i64", "bool")
            and e["type_id"] == t
            and e["ownership_mode"] == "value",
            "contract node budget or type",
        )
        kind = e["kind"]
        if kind == "place":
            require(e["place"]["projections"] == [], "projected place")
            index, actual = self.slots[e["place"]["root"]]
            require(t == actual, "slot type")
            return operator.itemgetter(index)
        if kind == "bool":
            v = e["value"]
            require(type(v) is bool and t == "bool", "boolean literal")
            return lambda env: v
        if kind == "int":
            v = int(e["value"])
            require(
                t == "i64" and str(v) == e["value"] and LO <= v <= HI, "signed literal"
            )
            self.constants.add(v)
            return lambda env: v
        if kind == "unary":
            if e["op"] == "-" and t == "i64":
                if e["value"]["kind"] == "int":
                    v = -self.parse(e["value"], "i64")(())
                else:
                    self.folded = True
                    v = -self.constant(e["value"])
                require(LO <= v <= HI, "negation overflow")
                self.constants.add(v)
                return lambda env: v
            require(e["op"] == "!" and t == "bool", "unsupported unary")
            inner = self.parse(e["value"], "bool")
            return lambda env: not inner(env)
        if kind == "binary" and t == "i64" and e.get("op") in ("+", "-", "*", "/", "%"):
            self.folded = True
            value = self.constant(e, charge=False)
            return lambda env: value
        require(
            kind == "binary" and t == "bool" and e["op"] in OPS,
            "outside comparison fragment",
        )
        op = e["op"]
        arg_type = e["left"]["type_id"]
        if op not in ("==", "!="):
            require(
                arg_type == ("bool" if op in ("&&", "||") else "i64"), "operand type"
            )
        left, right = self.parse(e["left"], arg_type), self.parse(e["right"], arg_type)
        operation = OPS[op]
        # All admitted comparisons are total. Neither operand can fail or perform I/O.
        return lambda env: operation(left(env), right(env))


def representatives(constants, k):
    """Preserve both order and whether adjacent input values leave room for a result."""
    if not k:
        return ()
    points = set(constants)
    for a, b in zip(constants, constants[1:]):
        for d in range(1, min(2 * k + 1, b - a)):
            points.update((a + d, b - d))
    return sorted(points)


def results(constants, args):
    anchors = sorted({*constants, *(x for x in args if type(x) is int)})
    for a, b in zip(anchors, anchors[1:]):
        yield a
        if b > a + 1:
            yield a + 1
    yield anchors[-1]


def relation(removed, added):
    if removed:
        return "incomparable" if added else "narrower"
    return "wider" if added else "equal"


def compare(old, new):
    require(
        (old.types, old.result) == (new.types, new.result), "changed positional types"
    )
    constants = sorted(old.constants | new.constants)
    k = old.types.count("i64")
    integers = representatives(constants, k)
    domains = [integers if t == "i64" else (False, True) for t in old.types]
    count = len(integers) ** k * 2 ** (len(domains) - k)
    result_cap = 2 if old.result == "bool" else 2 * (len(constants) + k) - 1
    cost = count * (result_cap + 1) * (old.size + new.size + 1)
    require(cost <= MAX_STEPS, "comparison exceeds valuation budget")
    witnesses = {}
    counts = dict(inputs=count, old=0, new=0, shared=0, result_checks=0)

    def remember(key, *value):
        if key not in witnesses:
            witnesses[key] = dict(args=list(args))
            if value:
                witnesses[key]["result"] = value[0]

    for args in product(*domains):
        a, b = old.pre(args), new.pre(args)
        counts["old"] += a
        counts["new"] += b
        counts["shared"] += a and b
        if a != b:
            remember("removed_input" if a else "added_input")
        if not (a or b):
            continue
        left = right = False
        for y in (False, True) if old.result == "bool" else results(constants, args):
            counts["result_checks"] += 1
            env = (*args, y)
            p, q = a and old.post(env), b and new.post(env)
            left |= p
            right |= q
            if a and b and p != q:
                remember("removed_result" if p else "added_result", y)
        if a and not left:
            remember("old_empty_result")
        if b and not right:
            remember("new_empty_result")
    problems = [
        key for key in ("old_empty_result", "new_empty_result") if key in witnesses
    ]
    problems.extend(
        "empty_" + k + "_domain" for k in ("old", "new", "shared") if not counts[k]
    )
    breaking = [key for key in ("removed_input", "added_result") if key in witnesses]
    return dict(
        status="inconclusive" if problems else "breaking" if breaking else "compatible",
        problems=problems,
        breaks=breaking,
        inputs=relation("removed_input" in witnesses, "added_input" in witnesses),
        permitted_results_on_shared=relation(
            "removed_result" in witnesses, "added_result" in witnesses
        )
        if counts["shared"]
        else "no_overlap",
        witnesses=witnesses,
        representative_counts=counts,
        work_upper=cost,
        work_limit=MAX_STEPS,
        constants=constants,
    )


def review_module_digest(path):
    if review._bundle is not None:
        identity = review._bundle.digest(path)
        if identity is None or len(review._bundle.modules[path.name]) > 1 << 20:
            raise ValueError("unrecognized or oversized review module")
        return identity
    return review.digest(review.read(path, 1 << 20))


def tool_ids():
    paths = [
        Path(p).resolve()
        for p in (
            __file__,
            api_diff.__file__,
            impact.__file__,
            impact.policy.__file__,
            review.__file__,
            review.review_clauses.__code__.co_filename,
            review.review_divisors.__code__.co_filename,
        )
    ]
    return {p.name: review_module_digest(p) for p in paths}


def generate(compiler, before, after, target):
    paths = (before, after)
    sources = [review.read(p, review.MAX_SOURCE) for p in paths]
    tools = tool_ids()
    models = []
    sides = []
    binaries = []
    for source in sources:
        graph, binary = review.compile_snapshot(compiler, source)
        binaries.append(binary)
        snap, nodes, _ = impact.checked(graph, source, binary)
        require(target in nodes, "missing stable target")
        model = Contract(nodes[target])
        models.append(model)
        sides.append(
            dict(
                source=review.digest(source),
                graph=review.digest(graph),
                revision=snap["revision"],
                signature=model.signature,
            )
        )
    result = compare(*models)
    with compiler.open("rb") as f:
        digest = "sha256:" + hashlib.file_digest(f, "sha256").hexdigest()
    require(
        binaries == [digest, digest]
        and tools == tool_ids()
        and sources == [review.read(p, review.MAX_SOURCE) for p in paths],
        "input or tool drift",
    )
    return dict(
        schema="semaprax.contract-order.v1",
        profile="semaprax.integer-order-constant.v1"
        if any(model.folded for model in models)
        else PROFILE,
        authority="none",
        scope="declared_positional_contracts_only",
        target=target,
        compiler=digest,
        tools=tools,
        before=sides[0],
        after=sides[1],
        **result,
    )


def render(doc, brief, prior=None):
    wire = review.encode(doc)
    require(len(wire) <= review.MAX_REPORT, "report exceeds cap")
    require(prior is None or wire == prior, "stale full contract comparison")
    if brief:
        summary = {
            k: doc[k]
            for k in (
                "authority",
                "scope",
                "target",
                "profile",
                "status",
                "problems",
                "breaks",
                "inputs",
                "permitted_results_on_shared",
                "witnesses",
            )
        }
        wire = review.encode(
            dict(
                schema="semaprax.contract-order-brief.v1",
                full_sha256=review.digest(wire),
                **summary,
            )
        )
    return wire, {"compatible": 0, "breaking": 3, "inconclusive": 4}[doc["status"]]


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "before", "after"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--target", required=True)
    parser.add_argument("--brief", action="store_true")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        doc = generate(args.compiler, args.before, args.after, args.target)
        out, code = render(doc, args.brief, prior)
        sys.stdout.buffer.write(out)
        return code
    except (
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        OSError,
        subprocess.SubprocessError,
    ) as error:
        print(f"contract comparison refused ({error})", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
