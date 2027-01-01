"""Compare each scalar contract encoding with execution on concrete checked source.

See OPERATION_COVERAGE.md. Agreement covers the listed inputs only. It is not a
soundness result.
"""

import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import subprocess
import sys
import tempfile

if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3  # noqa: E402

import call_eval  # noqa: E402
import call_inventory  # noqa: E402
import call_terms  # noqa: E402
import operation_backends as backends  # noqa: E402
import operation_inventory as ops  # noqa: E402
import prove_calls  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

SCHEMA = "semaprax.operation-coverage.v1"
SOLVER_TIMEOUT_MS = 5000
BATCH = 12
STATUSES = (
    "agreed",
    "disagreement",
    "unknown",
    "timeout",
    "rejected",
    "unsupported",
    "malformed",
)


class Unsupported(ValueError):
    """The contract encoder or its graph admission refused checked source."""


class Inconclusive(Exception):
    def __init__(self, status, detail):
        super().__init__(detail)
        self.status, self.detail = status, detail


class Branches:
    """Record which lines of the scalar lowerers ran during prediction."""

    def __init__(self):
        self.lines = set()

    def _trace(self, frame, event, _argument):
        name = frame.f_globals.get("__name__")
        if name not in ops.COVERED:
            return None
        self.lines.add((name, frame.f_lineno))
        return self._trace

    @contextmanager
    def watch(self):
        previous = sys.gettrace()
        sys.settrace(self._trace)
        try:
            yield
        finally:
            sys.settrace(previous)

    def missing(self, modules):
        return sorted(
            site
            for site, (module, start, end) in ops.branch_sites(modules).items()
            if not any((module, line) in self.lines for line in range(start, end + 1))
        )


def _word(term, value):
    return z3.BoolVal(value) if z3.is_bool(term) else z3.BitVecVal(value, term.size())


def predict(nodes, target, args, lowerer=call_terms.Lowerer, branches=None):
    """Solve the ground terms and select the first failing obligation in order."""
    node = nodes[target]
    try:
        worker = lowerer(nodes, allow_bitwise=prove_calls.uses_bitwise(nodes))
        if branches is None:
            terms = worker.function(target)
        else:
            with branches.watch():
                terms = worker.function(target)
    except (
        KeyError,
        TypeError,
        ValueError,
        IndexError,
        RecursionError,
        z3.Z3Exception,
    ) as error:
        raise Unsupported(str(error) or type(error).__name__) from error
    solver = z3.Solver()
    solver.set(timeout=SOLVER_TIMEOUT_MS, random_seed=0)
    for term, value in zip(terms.args, args, strict=True):
        solver.add(term == _word(term, value))
    observed = []
    for value, safe in (*terms.pre, terms.body, *terms.post):
        # Name every result so the solver itself must compute it.
        pair = z3.FreshConst(value.sort()), z3.FreshConst(safe.sort())
        solver.add(pair[0] == value, pair[1] == safe)
        observed.append(pair)
    state = solver.check()
    if state == z3.unknown:
        reason = solver.reason_unknown()
        late = any(word in reason for word in ("timeout", "canceled", "resource"))
        raise Inconclusive("timeout" if late else "unknown", reason)
    if state != z3.sat:
        raise Inconclusive("malformed", "ground encoding has no value")
    model = solver.model()

    def read(pair):
        value, safe = (model.eval(term, model_completion=True) for term in pair)
        return value, z3.is_true(safe)

    events = []
    split = len(terms.pre)

    def clauses(phase, pairs):
        for index, pair in enumerate(pairs):
            value, safe = read(pair)
            outcome = (
                "aborted" if not safe else "passed" if z3.is_true(value) else "failed"
            )
            events.append([phase, node[phase + "_graph"][index]["id"], outcome])
            if outcome != "passed":
                return dict(
                    kind="failed",
                    site=[phase, index],
                    reason="undefined" if not safe else "clause",
                    events=events,
                )
        return None

    failure = clauses("requires", observed[:split])
    if failure:
        return failure
    value, safe = read(observed[split])
    if not safe:
        return dict(kind="failed", site=["body", 0], reason="undefined", events=events)
    failure = clauses("ensures", observed[split + 1 :])
    if failure:
        return failure
    kind = node["return_type_id"]
    if kind == "bool":
        number = z3.is_true(value)
    else:
        number = (
            value.as_signed_long() if kind in ("i64", "i32") else value.as_long()
        )
    return dict(kind="returned", value=ops.encoded(kind, number), events=events)


def evaluate(nodes, target, args):
    """Run the verifier's own replay evaluator, which uses no solver."""
    spelled = [
        ("true" if v else "false") if type(v) is bool else str(v) for v in args
    ]
    worker = call_eval.BitwiseEvaluator(nodes)
    try:
        outcome = call_eval.evaluate(nodes, target, spelled, worker=worker)["outcome"]
    except ValueError as error:
        raise Unsupported(str(error)) from error
    events = [[e["phase"], e["clause"], e["outcome"]] for e in worker.root_events]
    if outcome["kind"] == "returned":
        value = ops.encoded(nodes[target]["return_type_id"], outcome["value"])
        return dict(kind="returned", value=value, events=events)
    return dict(kind="failed", status=outcome["status"], events=events)


def differences(solver, evaluator, interpreter):
    """List exact differences. The interpreter is the reference execution."""
    found = []
    for name, row in (("solver", solver), ("evaluator", evaluator)):
        for field in ("kind", "value", "events"):
            if row.get(field) != interpreter.get(field):
                found.append(f"{name}.{field}")
    if interpreter["kind"] == "failed":
        status = interpreter["status"]
        if evaluator["kind"] == "failed" and review.encode(
            evaluator["status"]
        ) != review.encode(status):
            found.append("evaluator.status")
        if solver["kind"] == "failed" and solver["reason"] == "clause":
            code = 1 if solver["site"][0] == "requires" else 2
            if (status["domain_id"], status["code"]) != ("semaprax.contract.v1", code):
                found.append("solver.status")
    return found


class Checker:
    def __init__(self, compiler, lowerer=call_terms.Lowerer, hosts=None):
        self.compiler = Path(compiler)
        self.binary = regression.file_digest(self.compiler)
        self.lowerer = lowerer
        self.hosts = hosts or {}
        self.branches = Branches()

    def _trace(self, work, source, revision, entry):
        code, wire = regression.run(
            work,
            [
                self.compiler,
                "interpret",
                "probe.spx",
                "--function",
                entry.case,
                "--contract-trace",
            ],
        )
        if code not in (0, 1) or not wire:
            raise Inconclusive("rejected", f"interpreter exit {code}")
        trace = json.loads(wire)
        regression.require(
            trace["schema"] == "semaprax.contract-trace.v1"
            and trace["source"]
            == regression.framed(b"semaprax.interpret.source.v1", source)
            and trace["revision"] == revision
            and trace["function"] == entry.case
            and trace["dropped"] == 0,
            "interpreter trace binding drift",
        )
        events = [
            [e["phase"], e["clause"], e["outcome"]]
            for e in trace["events"]
            if e["function"] == entry.target
        ]
        outcome = trace["outcome"]
        if outcome["kind"] not in ("returned", "failed"):
            raise Inconclusive("timeout", outcome["kind"])
        if code != int(outcome["kind"] == "failed"):
            raise Inconclusive("malformed", "interpreter exit disagrees with trace")
        return dict(outcome, events=events)

    def form(self, form, cases=None):
        """Check one form through a single checked module."""
        cases = form.cases if cases is None else cases
        source, entries = ops.module([(form, values) for values in cases])

        def record(entry, status, **extra):
            return dict(
                form=form.id,
                key=form.key,
                target="interpreter",
                values=list(entry.values),
                status=status,
                **extra,
            )

        def every(status, detail):
            return [record(entry, status, detail=detail) for entry in entries]

        try:
            raw, _ = review.compile_snapshot(self.compiler, source, self.binary)
        except subprocess.TimeoutExpired:
            return every("timeout", "compiler graph")
        except ValueError as error:
            if "refused input" not in str(error):
                raise
            return every("rejected", str(error))
        graph = review.decode(raw)
        try:
            nodes, _ = call_inventory.inventory(
                graph,
                allow_bitwise=graph["schema"]
                in ("semaprax.graph.v10", "semaprax.graph.v15"),
            )
        except ValueError as error:
            return every("unsupported", f"{graph['schema']}: {error}")
        records = []
        with tempfile.TemporaryDirectory(prefix="operation-coverage-") as directory:
            work = Path(directory)
            (work / "probe.spx").write_bytes(source)
            for entry in entries:
                try:
                    solver = predict(
                        nodes, entry.target, entry.args, self.lowerer, self.branches
                    )
                    evaluator = evaluate(nodes, entry.target, entry.args)
                    actual = self._trace(work, source, graph["revision"], entry)
                except subprocess.TimeoutExpired:
                    records.append(record(entry, "timeout", detail="interpreter"))
                    continue
                except Inconclusive as error:
                    records.append(record(entry, error.status, detail=error.detail))
                    continue
                except Unsupported as error:
                    records.append(record(entry, "unsupported", detail=str(error)))
                    continue
                found = differences(solver, evaluator, actual)
                records.append(
                    record(
                        entry,
                        "disagreement" if found else "agreed",
                        differences=found,
                        solver=solver,
                        evaluator=evaluator,
                        interpreter=actual,
                    )
                )
        return records

    def single(self, lane, form, values, expected):
        """Run one case as the program entry and compare value or exact status."""
        source, _ = ops.module([(form, values)], lambda entries: entries[0].call)
        actual = backends.execute(lane, self.compiler, self.hosts[lane], source)
        if expected["kind"] == "returned":
            wanted = dict(kind="returned", value=expected["value"])
        else:
            status = expected["status"]
            wanted = backends.failed(status["domain_id"], status["code"])
        kind = actual["kind"]
        return dict(
            form=form.id,
            key=form.key,
            target=lane,
            values=list(values),
            status=kind
            if kind not in ("returned", "failed")
            else "agreed"
            if actual == wanted
            else "disagreement",
            expected=wanted,
            actual=actual,
        )

    def batch(self, lane, rows):
        """Check returning cases together. Anything else falls back to singles."""

        def first_difference(entries):
            text = "0"
            for index in range(len(entries), 0, -1):
                value = rows[index - 1][2]["value"]
                call = entries[index - 1].call
                text = f"if {call} != {value} {{ {index} }} else {{ {text} }}"
            return text

        source, _ = ops.module([row[:2] for row in rows], first_difference)
        actual = backends.execute(lane, self.compiler, self.hosts[lane], source)
        if actual == {"kind": "returned", "value": 0}:
            return [
                dict(
                    form=form.id,
                    key=form.key,
                    target=lane,
                    values=list(values),
                    status="agreed",
                )
                for form, values, _ in rows
            ]
        return [self.single(lane, *row) for row in rows]

    def lane(self, lane, records):
        """Run one returning and one failing agreed case for each operation."""
        chosen = {}
        for row in records:
            if row["target"] == "interpreter" and row["status"] == "agreed":
                key = row["key"], row["interpreter"]["kind"]
                chosen.setdefault(
                    key, (FORMS[row["form"]], tuple(row["values"]), row["interpreter"])
                )
        returning = [row for (_, kind), row in chosen.items() if kind == "returned"]
        result = []
        for start in range(0, len(returning), BATCH):
            result += self.batch(lane, returning[start : start + BATCH])
        for (_, kind), row in chosen.items():
            if kind == "failed":
                result.append(self.single(lane, *row))
        return result

    def probe(self, target, form, values):
        """Recheck one case on its original target."""
        row = self.form(form, (values,))[0]
        if target == "interpreter" or row["status"] != "agreed":
            return row
        return self.single(target, form, values, row["interpreter"])


FORMS = {form.id: form for form in ops.FORMS}


def simpler(value):
    """Propose strictly simpler scalars, simplest first."""
    if type(value) is bool:
        return [False] if value else []

    def size(number):
        return abs(number), number < 0

    half = abs(value) // 2 * (-1 if value < 0 else 1)
    step = value + (1 if value < 0 else -1)
    return sorted(
        {n for n in (0, 1, -1, 2, half, step, -value) if size(n) < size(value)},
        key=size,
    )


def minimize(form, values, probe, budget):
    """Shrink one disagreement greedily. The result is not globally minimal."""
    best, used, changed = tuple(values), 0, True
    seen = {best}
    while changed and used < budget:
        changed = False
        for index, t in enumerate(form.types):
            for candidate in simpler(best[index]):
                trial = (*best[:index], candidate, *best[index + 1 :])
                if not ops.typed(t, candidate) or trial in seen:
                    continue
                if used == budget:
                    return best, used
                seen.add(trial)
                used += 1
                if probe(trial)["status"] == "disagreement":
                    best, changed = trial, True
                    break
            if changed:
                break
    return best, used


def reproduction(checker, row):
    """Attach reduced values and the exact checked source for replay."""
    form = FORMS[row["form"]]
    target = row["target"]
    values, used = minimize(
        form,
        row["values"],
        lambda trial: checker.probe(target, form, trial),
        32 if target == "interpreter" else 6,
    )
    source, entries = ops.module([(form, values)], lambda items: items[0].call)
    return dict(
        row,
        original_values=row["values"],
        values=list(values),
        probes=used,
        source=source.decode(),
        function=entries[0].case,
    )


def coverage(records):
    counts = {}
    for row in records:
        cell = counts.setdefault(row["key"], {}).setdefault(row["target"], {})
        cell[row["status"]] = cell.get(row["status"], 0) + 1
    return counts


def outcome_gaps(keys, records):
    """Require a defined result everywhere and a fault where one is possible."""
    seen = {
        (row["key"], row["interpreter"]["kind"])
        for row in records
        if row["target"] == "interpreter" and row["status"] == "agreed"
    }
    wanted = [(key, "returned") for key in keys]
    wanted += [(key, "failed") for key in keys if key in ops.FAULTING]
    return [f"{key} {kind}" for key, kind in wanted if (key, kind) not in seen]


def run(checker, selected=()):
    inventory = ops.check()
    forms = [f for f in ops.FORMS if not selected or any(s in f.id for s in selected)]
    regression.require(forms, "no form matches --only")
    records = []
    for form in forms:
        records += checker.form(form)
    for lane in checker.hosts:
        records += checker.lane(lane, records)
    totals = dict.fromkeys(STATUSES, 0)
    for row in records:
        totals[row["status"]] += 1
    # A selection cannot be expected to reach every branch or outcome.
    gaps = [] if selected else outcome_gaps(inventory["supported"], records)
    unreached = [] if selected else checker.branches.missing(ops.sources())
    complete = (
        inventory["status"] == "complete"
        and totals["agreed"] == len(records)
        and not gaps
        and not unreached
    )
    return dict(
        schema=SCHEMA,
        status="disagreement"
        if totals["disagreement"]
        else "incomplete"
        if not complete
        else "selection_agreed"
        if selected
        else "agreed",
        compiler=checker.binary,
        solver=z3.get_version_string(),
        inventory=inventory,
        selection=list(selected),
        targets=["interpreter", *checker.hosts],
        totals=totals,
        coverage=coverage(records),
        outcome_gaps=gaps,
        unreached_branches=unreached,
        disagreements=[
            reproduction(checker, row)
            for row in records
            if row["status"] == "disagreement"
        ],
        incomplete=[
            row for row in records if row["status"] not in ("agreed", "disagreement")
        ],
    )


def replay(checker, report):
    """Rerun every recorded disagreement from its form and reduced values."""
    regression.require(
        type(report) is dict
        and report.get("schema") == SCHEMA
        and report.get("disagreements"),
        "report has no disagreement to replay",
    )
    rows = []
    for item in report["disagreements"]:
        form = FORMS.get(item["form"])
        regression.require(form is not None, "recorded form no longer exists")
        values = tuple(item["values"])
        regression.require(
            len(values) == len(form.types) and all(map(ops.typed, form.types, values)),
            "invalid recorded values",
        )
        source, _ = ops.module([(form, values)], lambda items: items[0].call)
        regression.require(source.decode() == item["source"], "recorded source drift")
        target = item["target"]
        regression.require(
            target == "interpreter" or target in checker.hosts,
            f"replay needs the {target} host",
        )
        rows.append(checker.probe(target, form, values))
    states = {row["status"] for row in rows}
    return dict(
        schema="semaprax.operation-replay.v1",
        status="disagreement"
        if "disagreement" in states
        else "agreed"
        if states == {"agreed"}
        else "incomplete",
        cases=rows,
    )


def all_inventories(*, runner_directory=ops.HERE):
    """Check all registered row sets offline. Never infer execution from counts."""
    import encoder_inventory
    import operation_data as data
    import operation_floats as floats
    import operation_folds as folds
    import operation_induction as induction
    import operation_joins as joins
    import operation_lists as lists
    import operation_map_scalars as map_scalars
    import operation_tuples as tuples
    import operation_variants as variants

    families = {}
    problems = []
    scalar = ops.check(ops.FORMS)
    families["scalar"] = dict(
        inventory=scalar,
        rows=sum(len(form.cases) for form in ops.FORMS),
    )
    for problem in scalar["problems"]:
        problems.append(dict(family="scalar", **problem))

    runners = {
        "data": (data, data.inventory),
        "floats": (floats, encoder_inventory.check),
        "folds": (folds, folds.check),
        "induction": (induction, induction.check),
        "joins": (joins, joins.check),
        "lists": (lists, lists.check),
        "map_scalars": (map_scalars, map_scalars.check),
        "tuples": (tuples, tuples.check),
        "variants": (variants, variants.check),
    }
    # Keep newly added runners visible even when their modules introduce no
    # new encoder imports. Never execute an unregistered module on discovery.
    known = {"backends", "coverage", "inventory", *runners}
    for path in sorted(runner_directory.glob("operation_*.py")):
        if path.stem.removeprefix("operation_") not in known:
            problems.append(
                dict(family="registry", kind="unclassified", subject=path.name)
            )
    for family, (runner, inspect) in runners.items():
        rows = runner.CASES
        table = inspect(rows)
        representatives = sorted(runner.REPRESENTATIVES)
        families[family] = dict(
            inventory=table, rows=len(rows), representatives=representatives
        )
        for problem in table.get("problems", ()):
            if isinstance(problem, str):
                problem = dict(kind="inventory", subject=problem)
            problems.append(dict(family=family, **problem))
        for kind in ("missing", "stale"):
            for key in table.get(kind, ()):
                problems.append(dict(family=family, kind=kind + "_row", subject=key))
        if not representatives:
            problems.append(
                dict(family=family, kind="missing_representatives", subject=family)
            )
        for name in sorted(set(representatives) - {r.name for r in rows}):
            problems.append(
                dict(family=family, kind="missing_representative", subject=name)
            )
    return dict(
        schema="semaprax.operation-inventory.v1",
        status="incomplete" if problems else "complete",
        families=families,
        problems=problems,
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--inventory", action="store_true", help="check rows without a compiler"
    )
    parser.add_argument("--compiler", type=Path, help="absolute semaprax executable")
    parser.add_argument("--native", type=Path, metavar="CLANG", help="absolute Clang")
    parser.add_argument("--wasm", type=Path, metavar="NODE", help="absolute Node")
    parser.add_argument(
        "--only", action="append", default=[], metavar="TEXT", help="form ID substring"
    )
    parser.add_argument("--replay", type=Path, metavar="REPORT")
    args = parser.parse_args(argv)
    try:
        if args.inventory:
            regression.require(
                not (args.compiler or args.native or args.wasm or args.only)
                and args.replay is None,
                "--inventory takes no other option",
            )
            report = all_inventories()
        else:
            regression.require(args.compiler is not None, "--compiler is required")
            hosts = {
                lane: host
                for lane, host in (("native", args.native), ("wasm", args.wasm))
                if host is not None
            }
            for path in (args.compiler, *hosts.values()):
                regression.require(
                    path.is_absolute() and path.is_file(), "absolute tools required"
                )
            checker = Checker(args.compiler, hosts=hosts)
            if args.replay:
                regression.require(not args.only, "--replay selects its own cases")
                wire = review.read(args.replay, review.MAX_GRAPH)
                report = replay(checker, review.decode(wire))
            else:
                report = run(checker, args.only)
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError) as error:
        print(f"operation coverage: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(review.encode(report))
    return {"disagreement": 1, "incomplete": 3}.get(report["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
