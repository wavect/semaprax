"""Bounded checked-contract comparison with explicit trusted local Z3."""

import argparse
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import impact  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

LO, HI = -(1 << 63), (1 << 63) - 1
MAX_NODES = 256
MAX_QUERY_BYTES = 1 << 20
TIMEOUT = 8


def require(value, message):
    if not value:
        raise ValueError(message)


def atom(value):
    return str(value) if value >= 0 else f"(- {abs(value)})"


def conjunction(parts):
    return "true" if not parts else "(and " + " ".join(parts) + ")"


def disjunction(parts):
    return "false" if not parts else "(or " + " ".join(parts) + ")"


def bounded(expr):
    return f"(and (<= {atom(LO)} {expr}) (<= {expr} {HI}))"


class Fragment:
    def __init__(self, node):
        params = node["params"]
        require(
            node.get("persistent") is True
            and node.get("effects") == []
            and 1 <= len(params) <= 4
            and node.get("return_type_id") == "i64"
            and node.get("result", {}).get("type_id") == "i64"
            and node.get("result", {}).get("ownership_mode") == "value"
            and all(
                p.get("type_id") == "i64" and p.get("ownership_mode") == "value"
                for p in params
            ),
            "expected persistent pure i64 signature",
        )
        self.slots = {p["id"]: f"x{i}" for i, p in enumerate(params)}
        require(
            len(self.slots) == len(params) and node["result_id"] not in self.slots,
            "ambiguous slots",
        )
        self.count = 0
        self.pre = self.sequence(node["requires_graph"])
        self.slots[node["result_id"]] = "r"
        self.post = self.sequence(node["ensures_graph"])
        require(bool(node["ensures_graph"]), "postcondition required")
        self.parameters = len(params)

    def sequence(self, clauses):
        require(type(clauses) is list and len(clauses) <= 32, "clause limit")
        items = [self.parse(e, "bool") for e in clauses]
        return ("seq", items)

    def parse(self, e, expected):
        self.count += 1
        require(
            self.count <= MAX_NODES
            and type(e) is dict
            and e.get("type_id") == expected
            and e.get("ownership_mode") == "value",
            "invalid or excessive expression",
        )
        kind = e.get("kind")
        if kind == "int":
            v = e.get("value")
            require(
                expected == "i64" and type(v) is str and len(v) <= 20, "bad integer"
            )
            n = int(v)
            require(str(n) == v and LO <= n <= HI, "integer out of range")
            return ("int", n)
        if kind == "bool":
            require(expected == "bool" and type(e.get("value")) is bool, "bad bool")
            return ("bool", e["value"])
        if kind == "place":
            p = e.get("place")
            require(
                expected == "i64"
                and type(p) is dict
                and p.get("projections") == []
                and p.get("root") in self.slots,
                "unsupported place",
            )
            return ("var", self.slots[p["root"]])
        if kind == "unary":
            op = e.get("op")
            require(
                (op == "-" and expected == "i64") or (op == "!" and expected == "bool"),
                "unsupported unary",
            )
            return ("unary", op, self.parse(e["value"], expected))
        require(kind == "binary", "unsupported expression")
        op = e.get("op")
        if op in ("+", "-", "*", "%"):
            require(expected == "i64", "arithmetic type")
            left, right = self.parse(e["left"], "i64"), self.parse(e["right"], "i64")
            if op == "%":
                require(
                    right[0] == "int" and 0 < right[1] <= 2**31 - 1,
                    "remainder needs positive constant",
                )
            return ("binary", op, left, right)
        if op in ("<", "<=", ">", ">=", "==", "!="):
            require(expected == "bool", "comparison type")
            return (
                "binary",
                op,
                self.parse(e["left"], "i64"),
                self.parse(e["right"], "i64"),
            )
        if op in ("&&", "||"):
            require(expected == "bool", "logical type")
            return (
                "binary",
                op,
                self.parse(e["left"], "bool"),
                self.parse(e["right"], "bool"),
            )
        raise ValueError("unsupported binary operator")


def smt(tree):
    kind = tree[0]
    if kind == "int":
        return atom(tree[1]), "true"
    if kind == "bool":
        return ("true" if tree[1] else "false"), "true"
    if kind == "var":
        return tree[1], "true"
    if kind == "seq":
        value, valid = "true", "true"
        for item in tree[1]:
            x, ok = smt(item)
            valid = f"(and {valid} (=> {value} {ok}))"
            value = f"(and {value} {x})"
        return value, valid
    if kind == "unary":
        value, valid = smt(tree[2])
        result = f"({'-' if tree[1] == '-' else 'not'} {value})"
        return result, f"(and {valid} {bounded(result)})" if tree[1] == "-" else valid
    _, op, left, right = tree
    a, da = smt(left)
    b, db = smt(right)
    if op == "%":
        # A compound dividend must occur only once. The trusted slot names
        # are x0..x3 and r. SMT-LIB evaluates a let RHS in the outer scope.
        simple = left[0] in ("int", "var")
        term = a if simple else "dividend"
        body = f"(ite (< {term} 0) (- (mod (- {term}) {b})) (mod {term} {b}))"
        result = body if simple else f"(let ((dividend {a})) {body})"
    else:
        name = {"==": "=", "!=": "distinct", "&&": "and", "||": "or"}.get(op, op)
        result = f"({name} {a} {b})"
    if op == "&&":
        valid = f"(and {da} (=> {a} {db}))"
    elif op == "||":
        valid = f"(and {da} (=> (not {a}) {db}))"
    elif op in ("+", "-", "*"):
        valid = f"(and {da} {db} {bounded(result)})"
    else:
        valid = f"(and {da} {db})"
    return result, valid


def evaluate(tree, env):
    kind = tree[0]
    if kind in ("int", "bool"):
        return tree[1]
    if kind == "var":
        return env[tree[1]]
    if kind == "seq":
        for item in tree[1]:
            if not evaluate(item, env):
                return False
        return True
    if kind == "unary":
        value = evaluate(tree[2], env)
        out = -value if tree[1] == "-" else not value
        if type(out) is int and not LO <= out <= HI:
            raise ArithmeticError("overflow")
        return out
    _, op, left, right = tree
    a = evaluate(left, env)
    if op == "&&" and not a:
        return False
    if op == "||" and a:
        return True
    b = evaluate(right, env)
    if op == "+":
        out = a + b
    elif op == "-":
        out = a - b
    elif op == "*":
        out = a * b
    elif op == "%":
        out = (abs(a) % b) * (-1 if a < 0 else 1)
    elif op == "==":
        return a == b
    elif op == "!=":
        return a != b
    elif op == "<":
        return a < b
    elif op == "<=":
        return a <= b
    elif op == ">":
        return a > b
    elif op == ">=":
        return a >= b
    elif op == "&&":
        return bool(a and b)
    elif op == "||":
        return bool(a or b)
    else:
        raise ValueError("unsupported evaluator operator")
    if not LO <= out <= HI:
        raise ArithmeticError("overflow")
    return out


def parse_values(data, names):
    tokens = re.findall(r"\(|\)|[^\s()]+", data.decode("ascii"))
    i = 0

    def parse():
        nonlocal i
        require(i < len(tokens), "truncated model")
        tok = tokens[i]
        i += 1
        if tok != "(":
            return tok
        out = []
        while i < len(tokens) and tokens[i] != ")":
            out.append(parse())
        require(i < len(tokens), "unterminated model")
        i += 1
        return out

    result = parse()
    require(
        i == len(tokens) and type(result) is list and len(result) == len(names),
        "invalid model",
    )
    values = {}
    for row in result:
        require(
            type(row) is list
            and len(row) == 2
            and row[0] in names
            and row[0] not in values,
            "invalid binding",
        )
        value = row[1]
        if type(value) is list:
            require(
                len(value) == 2 and value[0] == "-" and str(value[1]).isdigit(),
                "invalid negative value",
            )
            number = -int(value[1])
        else:
            require(type(value) is str and value.isdigit(), "invalid model value")
            number = int(value)
        require(LO <= number <= HI, "model out of range")
        values[row[0]] = number
    require(set(values) == set(names), "missing binding")
    return values


def solve(solver, scratch, decls, assertion, names):
    prefix = (
        "(set-option :timeout 5000)\n"
        + decls
        + "\n(assert "
        + assertion
        + ")\n(check-sat)\n"
    )

    def call(script):
        require(len(script.encode()) <= MAX_QUERY_BYTES, "solver request exceeds limit")
        with (
            tempfile.TemporaryFile(dir=scratch) as out,
            tempfile.TemporaryFile(dir=scratch) as err,
        ):
            result = subprocess.run(
                [solver, "-in", "-smt2", "-memory:256"],
                cwd=scratch,
                env={"LC_ALL": "C", "HOME": str(scratch), "TMPDIR": str(scratch)},
                input=script.encode(),
                stdout=out,
                stderr=err,
                timeout=TIMEOUT,
            )
            out.seek(0)
            err.seek(0)
            stdout, stderr = out.read(65537), err.read(65537)
        require(
            len(stdout) <= 65536
            and len(stderr) <= 65536
            and result.returncode == 0
            and not stderr,
            "solver failure",
        )
        return stdout

    try:
        first = call(prefix)
    except subprocess.TimeoutExpired:
        return "unknown", None
    require(first in (b"sat\n", b"unsat\n", b"unknown\n"), "invalid solver response")
    status = first.strip().decode()
    if status != "sat":
        return status, None
    try:
        second = call(prefix + "(get-value (" + " ".join(names) + "))\n")
    except subprocess.TimeoutExpired:
        return "unknown", None
    require(second.startswith(b"sat\n"), "solver model status drift")
    return status, parse_values(second[4:], names)


def run(compiler, solver, before, after, target, scratch, low, high):
    require(
        scratch.is_absolute()
        and scratch.is_dir()
        and solver.is_absolute()
        and solver.is_file(),
        "absolute solver and scratch required",
    )
    require(
        type(low) is int
        and type(high) is int
        and -1_000_000 <= low <= high <= 1_000_000
        and high - low <= 10000,
        "invalid bounded domain",
    )
    paths = [before, after]
    sources = [review.read(p, review.MAX_SOURCE) for p in paths]
    solver_hash = regression.file_digest(solver)
    binary = regression.file_digest(compiler)
    helper_paths = [
        Path(__file__).resolve(),
        Path(impact.__file__).resolve(),
        Path(regression.__file__).resolve(),
        Path(review.__file__).resolve(),
        Path(impact.policy.__file__).resolve(),
        Path(review.review_clauses.__code__.co_filename).resolve(),
        Path(review.review_divisors.__code__.co_filename).resolve(),
    ]
    tools = {p.name: regression.file_digest(p) for p in helper_paths}
    previous = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        snapshots = []
        models = []
        infos = []
        for source in sources:
            data, got = review.compile_snapshot(compiler, source)
            require(got == binary, "compiler drift")
            snap, nodes, _ = impact.checked(data, source, binary)
            require(target in nodes, "unknown target")
            model = Fragment(nodes[target])
            info, node = regression.checked(compiler, source, target, binary)
            require(
                info["graph"] == snap["graph"] and info["revision"] == snap["revision"],
                "checked graph drift",
            )
            snapshots.append(
                dict(
                    source=review.digest(source),
                    graph=review.digest(data),
                    revision=snap["revision"],
                )
            )
            models.append(model)
            infos.append((info, node))
        require(
            models[0].parameters == models[1].parameters, "changed positional signature"
        )
        names = [f"x{i}" for i in range(models[0].parameters)] + ["r"]
        decls = (
            "\n".join(f"(declare-const {name} Int)" for name in names)
            + "\n"
            + "\n".join(
                f"(assert (and (<= {atom(low)} {name}) (<= {name} {atom(high)})))"
                for name in names
            )
        )
        op, od = smt(models[0].pre)
        np, nd = smt(models[1].pre)
        oq, oqd = smt(models[0].post)
        nq, nqd = smt(models[1].post)
        tests = [
            (
                "unsafe",
                disjunction(
                    [
                        f"(not {od})",
                        f"(not {nd})",
                        f"(and {op} (not {oqd}))",
                        f"(and {np} (not {nqd}))",
                    ]
                ),
            ),
            ("old_domain", op),
            ("new_domain", np),
            ("shared_domain", f"(and {op} {np})"),
            (
                "old_empty_result",
                f"(and {op} (not (exists ((r Int)) (and (<= {atom(low)} r) (<= r {atom(high)}) {oq}))))",
            ),
            (
                "new_empty_result",
                f"(and {np} (not (exists ((r Int)) (and (<= {atom(low)} r) (<= r {atom(high)}) {nq}))))",
            ),
            ("removed_input", f"(and {op} (not {np}))"),
            ("added_result", f"(and {op} {np} {nq} (not {oq}))"),
        ]
        observations = []
        witnesses = {}
        inconclusive = []
        for label, formula in tests:
            state, values = solve(solver, scratch, decls, formula, names)
            observations.append(dict(query=label, status=state))
            if state == "unknown":
                inconclusive.append(label + "_unknown")
                break
            if state == "sat":
                require(
                    all(low <= v <= high for v in values.values()),
                    "solver value outside box",
                )
                if label == "unsafe":
                    try:
                        for model in models:
                            pre = evaluate(model.pre, values)
                            if pre:
                                evaluate(model.post, values)
                    except ArithmeticError:
                        inconclusive.append("arithmetic_not_total")
                        break
                    raise ValueError("solver unsafe witness did not replay")
                if label in (
                    "old_domain",
                    "new_domain",
                    "shared_domain",
                    "old_empty_result",
                    "new_empty_result",
                ):
                    oldpre = evaluate(models[0].pre, values)
                    newpre = evaluate(models[1].pre, values)
                    wanted = (
                        oldpre
                        if label in ("old_domain", "old_empty_result")
                        else newpre
                        if label in ("new_domain", "new_empty_result")
                        else oldpre and newpre
                    )
                    require(wanted, "solver domain witness did not replay")
                if label in ("removed_input", "added_result"):
                    oldpre = evaluate(models[0].pre, values)
                    newpre = evaluate(models[1].pre, values)
                    valid = (
                        (oldpre and not newpre)
                        if label == "removed_input"
                        else (
                            oldpre
                            and newpre
                            and evaluate(models[1].post, values)
                            and not evaluate(models[0].post, values)
                        )
                    )
                    require(valid, "solver counterexample did not replay")
                    witnesses[label] = values
                if label.endswith("_empty_result"):
                    fixed = (
                        "(and "
                        + " ".join(
                            f"(= x{i} {atom(values[f'x{i}'])})"
                            for i in range(models[0].parameters)
                        )
                        + " "
                        + (oq if label.startswith("old") else nq)
                        + ")"
                    )
                    state2, _ = solve(solver, scratch, decls, fixed, names)
                    require(state2 == "unsat", "empty-result witness did not replay")
                    inconclusive.append(label)
                    break
            elif label in ("old_domain", "new_domain", "shared_domain"):
                inconclusive.append(label + "_empty")
                break
        runtime = None
        if "removed_input" in witnesses:
            vals = witnesses["removed_input"]
            args = [str(vals[f"x{i}"]) for i in range(models[0].parameters)]
            outcomes = []
            with tempfile.TemporaryDirectory(prefix="smt-replay-", dir=scratch) as name:
                work = Path(name)
                for source, (info, node) in zip(sources, infos, strict=True):
                    (work / "probe.spx").write_bytes(source)
                    out = regression.evaluate(compiler, work, source, info, node, args)
                    outcomes.append(out)
            old = outcomes[0]["outcome"]
            new = outcomes[1]["outcome"]
            if not (
                old.get("kind") == "returned"
                and new.get("kind") == "failed"
                and new.get("status", {}).get("domain_id") == "semaprax.contract.v1"
                and new.get("status", {}).get("code") == 1
            ):
                inconclusive.append("runtime_replay_unconfirmed")
            runtime = [
                dict(outcome=x["outcome"], interpreter=x["interpreter"])
                for x in outcomes
            ]
        status = (
            "inconclusive"
            if inconclusive
            else "breaking"
            if witnesses
            else "bounded_compatible"
        )
        report = dict(
            schema="semaprax.smt-contract-comparison.v1",
            authority="none",
            solver=solver_hash,
            compiler=binary,
            tools=tools,
            target=target,
            domain=dict(min=low, max=high, includes_result=True),
            before=snapshots[0],
            after=snapshots[1],
            queries=observations,
            status=status,
            inconclusive=inconclusive,
            witnesses=witnesses,
            runtime_replay=runtime,
            nonclaims=[
                "bounded_box_only",
                "no_solver_certificate",
                "no_new_execution_authority",
            ],
        )
        require(
            [review.read(p, review.MAX_SOURCE) for p in paths] == sources
            and regression.file_digest(solver) == solver_hash
            and regression.file_digest(compiler) == binary
            and {p.name: regression.file_digest(p) for p in helper_paths} == tools,
            "source or tool drift",
        )
        wire = review.encode(report)
        require(len(wire) <= review.MAX_REPORT, "report exceeds bound")
        return wire, 4 if status == "inconclusive" else 3 if status == "breaking" else 0
    finally:
        tempfile.tempdir = previous


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "solver", "before", "after", "scratch"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--target", required=True)
    p.add_argument("--min", type=int, required=True)
    p.add_argument("--max", type=int, required=True)
    p.add_argument("--verify", type=Path)
    a = p.parse_args()
    try:
        prior = review.read(a.verify, review.MAX_REPORT) if a.verify else None
        wire, status = run(
            a.compiler, a.solver, a.before, a.after, a.target, a.scratch, a.min, a.max
        )
        require(prior is None or prior == wire, "stale receipt")
        sys.stdout.buffer.write(wire)
        return status
    except (
        ValueError,
        KeyError,
        TypeError,
        ArithmeticError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"SMT comparison refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
