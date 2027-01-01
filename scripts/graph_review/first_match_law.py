"""Prove that one checked Vec<i64> search returns the first match, or replay a wrong one."""

import argparse
import importlib.metadata
from itertools import product
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib
from typing import NamedTuple

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
import z3  # noqa: E402
import body_proof  # noqa: E402
import body_terms  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402
from regression import require  # noqa: E402
from vector_reverse_law import (  # noqa: E402
    EXIT,
    MAX_LENGTH,
    RESOURCE_LIMIT,
    TIMEOUT_MS,
    USIZE_MAX,
    Z3_PIN,
    checker_files,
    expressions,
)

VEC = "nominal:8:core.vec:1:3:i64"
OPTION = "nominal:11:core.option:1:5:usize"
PREDICATE = "function:v1:1:3:i644:bool"
BUILTINS = {"core.vec.len", "core.vec.get"}
MAX_PREDICATES = 8
PROBE_MODULE = "proof.first.replay"
PROBE_PATH = "src/proof_first_replay.spx"
PROBE_MAIN = PROBE_MODULE + ".main"
SCOPE = dict(
    success_path=[
        "present_index_in_bounds",
        "predicate_holds_at_index",
        "every_earlier_element_failed_the_predicate",
        "absence_means_every_element_failed_the_predicate",
        "no_predicate_call_after_a_match",
    ],
    applies_when="every_predicate_call_that_the_loop_makes_returns",
    resource_assumptions=["input_allocation_succeeded", "sufficient_execution_fuel"],
    trusted=[
        "checked_graph_and_backends_implement_vec_len_get_and_predicate_calls",
        "compiler_ownership_and_cleanup_checks",
    ],
    max_length=MAX_LENGTH,
    whole_program_verified=False,
)


class Loop(NamedTuple):
    """The two facts read from the graph that decide which match is returned."""

    start: int
    stops: bool


FIRST = Loop(0, True)
LOOPS = (FIRST, Loop(0, False), Loop(1, True), Loop(1, False))


# Shape of the checked loop


FIELDS = {
    "place": {"place"},
    "int": {"value"},
    "usize": {"value"},
    "bool": {"value"},
    "call": {"callee", "args"},
    "invoke": {"callable", "args", "candidate_targets"},
    "unary": {"op", "value"},
    "binary": {"op", "left", "right"},
    "if": {"condition", "then", "else"},
    "block": {"statements", "tail"},
    "construct_variant": {"variant", "case", "fields"},
}


def term(e):
    """Reduce one checked expression to a tuple. Refuse any unknown field."""
    kind = e["kind"]
    require(
        kind in FIELDS
        and set(e) == {"id", "kind", "type_id", "ownership_mode"} | FIELDS[kind],
        "unsupported search loop",
    )
    if kind == "place":
        require(e["place"]["projections"] == [], "unsupported search loop")
        return ("place", e["place"]["root"])
    if kind in ("int", "usize", "bool"):
        return (kind, e["value"])
    if kind == "call":
        return ("call", e["callee"], *map(term, e["args"]))
    if kind == "invoke":
        return ("invoke", term(e["callable"]), *map(term, e["args"]))
    if kind == "unary":
        return (e["op"], term(e["value"]))
    if kind == "binary":
        return (e["op"], term(e["left"]), term(e["right"]))
    if kind == "if":
        return ("if", term(e["condition"]), term(e["then"]), term(e["else"]))
    if kind == "block":
        return ("block", *map(statement, e["statements"]), term(e["tail"]))
    fields = [(f["field"], term(f["value"])) for f in e["fields"]]
    return ("variant", e["type_id"], e["case"], *fields)


def statement(s):
    kind = s["kind"]
    if kind == "let":
        require(
            set(s) - {"mutable"} == {"kind", "binding", "value"},
            "unsupported search loop",
        )
        item = s["binding"]
        return ("let", item["id"], item["type_id"], "mutable" in s, term(s["value"]))
    if kind == "assign":
        require(set(s) == {"kind", "target", "value"}, "unsupported search loop")
        return ("assign", s["target"]["id"], term(s["value"]))
    require(
        kind == "while" and set(s) == {"kind", "condition", "body"},
        "unsupported search loop",
    )
    return ("while", term(s["condition"]), term(s["body"]))


def expected_body(loop, ids):
    values, matches, length, index, found, at, hit = (("place", i) for i in ids)
    guard = ("<", index, length)
    if loop.stops:
        guard = ("&&", guard, ("!", found))
    some = ("variant", OPTION, "core.option.some", ("core.option.some.value", at))
    return (
        "block",
        ("let", length[1], "usize", False, ("call", "core.vec.len", values)),
        ("let", index[1], "usize", True, ("usize", str(loop.start))),
        ("let", found[1], "bool", True, ("bool", False)),
        ("let", at[1], "usize", True, ("usize", "0")),
        (
            "while",
            guard,
            (
                "block",
                (
                    "let",
                    hit[1],
                    "bool",
                    False,
                    ("invoke", matches, ("call", "core.vec.get", values, index)),
                ),
                ("assign", at[1], ("if", hit, ("block", index), ("block", at))),
                ("assign", found[1], ("||", found, hit)),
                ("assign", index[1], ("+", index, ("usize", "1"))),
                ("int", "0"),
            ),
        ),
        (
            "if",
            found,
            ("block", some),
            ("block", ("variant", OPTION, "core.option.none")),
        ),
    )


def inspect(node):
    """Names are ignored. Only the checked body and signature decide."""
    try:
        params = node["params"]
        require(
            node["kind"] == "function"
            and node["persistent"] is True
            and node["effects"] == []
            and node["requires_graph"] == []
            and node["ensures_graph"] == []
            and node["return_type_id"] == OPTION
            and [(p["type_id"], p["ownership_mode"]) for p in params]
            == [(VEC, "borrow"), (PREDICATE, "value")],
            "unsupported search signature",
        )
        body = term(node["body"])
        ids = [p["id"] for p in params]
        ids += [body[i][1] for i in (1, 2, 3, 4)] + [body[5][2][1][1]]
        require(len(set(ids)) == 7, "unsupported search loop")
        for loop in LOOPS:
            if body == expected_body(loop, ids):
                return loop
    except (KeyError, IndexError, TypeError, AttributeError) as error:
        raise ValueError("unsupported search loop") from error
    raise ValueError("unsupported search loop")


# Induction for an arbitrary predicate


def obligations(loop):
    """State each fact as premises and a claim over an arbitrary index `k`."""
    n, index, at, k = z3.Ints("n index at k")
    found = z3.Bool("found")
    word = z3.BitVecSort(64)
    values = z3.Array("values", z3.IntSort(), word)
    holds = z3.Function("holds", word, z3.BoolSort())

    def failed_before(end):
        return z3.Implies(z3.And(k >= 0, k < end), z3.Not(holds(values[k])))

    def first(position, end):
        return z3.And(
            position >= 0,
            position < end,
            holds(values[position]),
            failed_before(position),
        )

    def invariant(i, f, a):
        return z3.And(i >= 0, i <= n, z3.If(f, first(a, i), failed_before(i)))

    domain = z3.And(n >= 0, n <= MAX_LENGTH)
    guard = z3.And(index < n, z3.Not(found)) if loop.stops else index < n
    hit = holds(values[index])
    running = [domain, invariant(index, found, at), guard]
    done = [domain, invariant(index, found, at), z3.Not(guard)]
    after = invariant(index + 1, z3.Or(found, hit), z3.If(hit, index, at))
    return [
        ("init", [domain], invariant(z3.IntVal(loop.start), z3.BoolVal(False), at)),
        ("index", running, z3.And(index >= 0, index < n)),
        ("usize", running, index + 1 <= USIZE_MAX),
        ("short_circuit", running, z3.And(z3.Not(found), failed_before(index))),
        ("step", running, after),
        ("decrease", running, z3.And(n - index - 1 >= 0, n - index - 1 < n - index)),
        ("present", [*done, found], first(at, n)),
        ("absent", [*done, z3.Not(found)], failed_before(n)),
    ]


def prove(loop):
    rows = []
    for name, premises, claim in obligations(loop):
        solver = z3.Solver()
        solver.set(timeout=TIMEOUT_MS, rlimit=RESOURCE_LIMIT, random_seed=0)
        solver.add(*premises, z3.Not(claim))
        state = solver.check()
        status = (
            "proved"
            if state == z3.unsat
            else "failed"
            if state == z3.sat
            else "unknown"
        )
        rows.append(dict(name=name, status=status))
    return rows


# Concrete predicate and concrete runs


def decider(node):
    """Lower the checked predicate. None stands for a failed evaluation."""
    require(
        node["kind"] == "function"
        and node["persistent"] is True
        and [p["type_id"] for p in node["params"]] == ["i64"]
        and node["return_type_id"] == "bool"
        and node["requires_graph"] == []
        and node["ensures_graph"] == [],
        "unsupported predicate",
    )
    try:
        terms = body_terms.lower(node)
    except ValueError as error:
        raise ValueError("unsupported predicate") from error

    def decide(x):
        pair = (terms.args[0], z3.BitVecVal(x, 64))
        result, safe = (z3.simplify(z3.substitute(t, pair)) for t in terms.body)
        require(z3.is_true(safe) or z3.is_false(safe), "unsupported predicate")
        if z3.is_false(safe):
            return None
        require(z3.is_true(result) or z3.is_false(result), "unsupported predicate")
        return z3.is_true(result)

    return terms, decide


def examples(terms, decide):
    """One input each that matches, misses and fails. Small values come first."""
    result, safe = terms.body
    small = [0, *(x for n in range(1, 9) for x in (n, -n))]
    found = {}
    for want, condition in (
        (True, z3.And(safe, result)),
        (False, z3.And(safe, z3.Not(result))),
        (None, z3.Not(safe)),
    ):
        x = next((x for x in small if decide(x) is want), None)
        state = "sat"
        if x is None:
            state, model = body_proof._check([condition], terms.args)
            if state == "sat":
                x = int(model[0])
                require(decide(x) is want, "predicate model mismatch")
        found[want] = (state, x)
    return found


def execute(loop, values, decide):
    index, found, at = loop.start, False, 0
    while index < len(values) and not (loop.stops and found):
        hit = decide(values[index])
        if hit is None:
            return dict(outcome="failed")
        if hit:
            at = index
        found = found or hit
        index += 1
    return dict(outcome="found", position=at) if found else dict(outcome="absent")


def specified(values, decide):
    for position, x in enumerate(values):
        hit = decide(x)
        if hit is None:
            return dict(outcome="failed")
        if hit:
            return dict(outcome="found", position=position)
    return dict(outcome="absent")


def find_witness(loop, decide, known):
    """Prefer a run that returns a wrong answer over one that fails late."""
    total = [x for x in (known[True][1], known[False][1]) if x is not None]
    every = total + [x for x in (known[None][1],) if x is not None]
    for pool in (total, every):
        for size in range(1, 4):
            for values in product(pool, repeat=size):
                if execute(loop, values, decide) != specified(values, decide):
                    return list(values)
    return None


# Project snapshot and replay


def run(compiler, work, *args):
    with tempfile.TemporaryFile() as output:
        code = review.run_child([compiler, *args], cwd=work, output=output, timeout=120)
        output.seek(0)
        data = output.read(review.MAX_GRAPH + 1)
    require(len(data) <= review.MAX_GRAPH, "oversized tool response")
    return code, data


class Project(NamedTuple):
    manifest: bytes
    sources: dict

    def digests(self):
        return dict(
            manifest=review.digest(self.manifest),
            sources={p: review.digest(d) for p, d in self.sources.items()},
        )


def load(root):
    manifest = review.read(root / "semaprax.toml", review.MAX_SOURCE)
    table = tomllib.loads(manifest.decode())
    require(
        table.get("schema") == "semaprax.manifest.v1"
        and {k: set(v) for k, v in table.items() if k != "schema"}
        == {
            "package": {"name", "version"},
            "modules": {"entry", "sources", "tests"},
            "exports": {"web"},
        },
        "unsupported Project manifest",
    )
    paths = table["modules"]["sources"]
    require(
        2 <= len(paths) <= 15
        and len(set(paths)) == len(paths)
        and all(re.fullmatch(r"src/[a-z0-9_-]+\.spx", p) for p in paths)
        and PROBE_PATH not in paths,
        "unsupported Project sources",
    )
    return Project(
        manifest, {p: review.read(root / p, review.MAX_SOURCE) for p in paths}
    )


def write(project, root):
    (root / "src").mkdir(parents=True)
    (root / "semaprax.toml").write_bytes(project.manifest)
    for path, data in project.sources.items():
        (root / path).write_bytes(data)


def joined(compiler, work):
    code, raw = run(compiler, work, "graph", "--joined", "app")
    require(code == 0, "graph refused Project; run semaprax check for diagnostics")
    document = review.decode(raw)
    require(
        document["schema"] == "semaprax.joined-project-graph.v1"
        and document["scope"] == "all_joined_modules",
        "expected a joined Project graph",
    )
    nodes = {n["id"]: n for n in document["graph"]["nodes"]}
    require(len(nodes) == len(document["graph"]["nodes"]), "duplicate graph identity")
    require(not BUILTINS & set(nodes), "ambiguous builtin identity")
    return raw, document["revision"], nodes


def module_name(data):
    found = re.search(r"^module ([a-z0-9_.]+);$", data.decode(), re.M)
    require(found is not None, "expected a module header")
    return found[1]


def owner(sources, identity):
    """The module whose source declares this stable ID."""
    line = f'@id("{identity}")'
    modules = [
        module_name(data)
        for data in sources.values()
        if line in data.decode().splitlines()
    ]
    require(len(modules) == 1, "cannot import the function outside the entry module")
    return modules[0]


def probed(project, search, predicate, values):
    """Replace the entry module by one that imports the same two functions.

    Only the entry and the test module may declare `main`, so the original
    entry cannot stay beside the new one.
    """
    table = tomllib.loads(project.manifest.decode())
    entry = table["modules"]["entry"]
    kept = {p: d for p, d in project.sources.items() if module_name(d) != entry}
    items = ", ".join(map(str, values))
    vector = f"vec_of<i64>({items})" if values else "vec_with_capacity<i64>(0usize)"
    source = f"""module {PROBE_MODULE};
use function @id("{search}") from {owner(kept, search)} as search;
use function @id("{predicate}") from {owner(kept, predicate)} as accepts;

@id("{PROBE_MAIN}")
fn main() -> i64
{{
    let values = {vector};
    let found = search(values, accepts);
    let position = match found {{ Option::Some {{ value: at }} => i64_from_usize(at), Option::None {{}} => -1, }};
    position * 10 + i64_from_usize(vec_len<i64>(values))
}}
"""
    sources = {**kept, PROBE_PATH: source.encode()}
    package, modules = table["package"], table["modules"]
    manifest = f"""schema = "semaprax.manifest.v1"

[package]
name = {json.dumps(package["name"])}
version = {json.dumps(package["version"])}

[modules]
entry = {json.dumps(PROBE_MODULE)}
sources = {json.dumps(sorted(sources))}
tests = {json.dumps(modules["tests"])}

[exports]
web = {json.dumps([PROBE_MAIN])}
"""
    return Project(manifest.encode(), sources)


def meaning(node):
    """The node without its joined name and the program-wide callback candidates."""

    def strip(value):
        if type(value) is dict:
            return {k: strip(v) for k, v in value.items() if k != "candidate_targets"}
        return [strip(v) for v in value] if type(value) is list else value

    return review.encode({k: v for k, v in strip(node).items() if k != "name"})


def replay(compiler, project, nodes, search, predicate, values, expected):
    """Run the imported search on `values` and compare the whole outcome."""
    require(PROBE_MAIN not in nodes, "replay identity collision")
    probe = probed(project, search, predicate, values)
    with tempfile.TemporaryDirectory(prefix="first-match-") as directory:
        work = Path(directory)
        write(probe, work / "app")
        _, _, found = joined(compiler, work)
        require(
            all(meaning(found[key]) == meaning(nodes[key]) for key in (search, predicate)),
            "replay changed the checked functions",
        )
        call = found[PROBE_MAIN]["body"]["statements"][1]["value"]
        require(
            call["kind"] == "call"
            and call["callee"] == search
            and call["args"][1]["kind"] == "function_reference"
            and call["args"][1]["target"] == predicate,
            "replay selected another call",
        )
        code, raw = run(compiler, work, "run", "app")
    if expected["outcome"] == "failed":
        # The probe passed the checker above, so this is a failed execution.
        require(code != 0 and raw == b"", "interpreter disagrees with the loop")
    else:
        position = expected.get("position", -1)
        wanted = str(position * 10 + len(values)).encode()
        require(
            code == 0 and raw.strip() == wanted, "interpreter disagrees with the loop"
        )
    return dict(
        mode="project_interpreter",
        input=values,
        observed=expected,
        probe=review.digest(review.encode(probe.digests())),
    )


# Report


def call_sites(nodes, search):
    """Every direct call, grouped by the function passed as predicate."""
    sites = {}
    for node in nodes.values():
        if node["kind"] not in ("function", "function_instance"):
            continue
        parts = [node["requires_graph"], node["body"], node["ensures_graph"]]
        for item in expressions(parts):
            if item["kind"] != "call" or item["callee"] != search:
                continue
            passed = item["args"][1]
            require(
                passed["kind"] == "function_reference", "unsupported computed predicate"
            )
            sites.setdefault(passed["target"], []).append(
                dict(caller=node["id"], site=item["id"])
            )
    require(0 < len(sites) <= MAX_PREDICATES, "unsupported predicate count")
    return sites


def check_predicate(loop, proved, node, observe):
    terms, decide = decider(node)
    known = examples(terms, decide)
    state, fault = known[None]
    row = dict(
        predicate=node["id"],
        predicate_digest=review.digest(review.encode(node)),
        totality={"sat": "can_fail", "unsat": "total"}.get(state, "unknown"),
    )
    if fault is not None:
        row["fault_input"] = fault

    def sample(values):
        return observe(node["id"], values, execute(loop, values, decide))

    if proved:
        hit, miss = known[True][1], known[False][1]
        wanted = ([], [hit], [miss, miss], [miss, hit, hit], [hit, fault], [fault])
        row["samples"] = [sample(v) for v in wanted if None not in v]
        require(
            all(s["observed"] == specified(s["input"], decide) for s in row["samples"]),
            "proof disagrees with execution",
        )
        if any(s == "unknown" for s, _ in known.values()):
            return dict(row, status="incomplete", reason="solver_unknown")
        return dict(row, status="proved")
    # A failed invariant alone refutes nothing. Only an observed run does.
    values = find_witness(loop, decide, known)
    if values is None:
        return dict(row, status="incomplete", reason="failed_induction")
    witness = dict(sample(values), expected=specified(values, decide))
    reason = {"absent": "false_absence", "found": "not_first", "failed": "late_call"}
    return dict(
        row,
        status="refuted",
        reason=reason[witness["observed"]["outcome"]],
        witness=witness,
    )


def analyze(compiler, project, search):
    with tempfile.TemporaryDirectory(prefix="first-match-") as directory:
        write(project, Path(directory) / "app")
        raw, revision, nodes = joined(compiler, Path(directory))
    require(search in nodes, "expected the stable ID of a search function")
    report = dict(
        graph=review.digest(raw),
        revision=revision,
        search=search,
        search_digest=review.digest(review.encode(nodes[search])),
        scope=SCOPE,
    )

    def observe(predicate, values, expected):
        return replay(compiler, project, nodes, search, predicate, values, expected)

    try:
        loop = inspect(nodes[search])
        sites = call_sites(nodes, search)
        obligation_rows = prove(loop)
        report.update(loop=loop._asdict(), obligations=obligation_rows)
        proved = all(r["status"] == "proved" for r in obligation_rows)
        rows = [
            dict(check_predicate(loop, proved, nodes[key], observe), sites=sites[key])
            for key in sorted(sites)
        ]
    except ValueError as error:
        if not str(error).startswith("unsupported "):
            raise
        return dict(report, status="incomplete", reason=str(error))
    states = {row["status"] for row in rows}
    status = next(s for s in ("refuted", "incomplete", "proved") if s in states)
    return dict(report, status=status, predicates=rows)


def generate(compiler, root, search):
    require(
        importlib.metadata.version("z3-solver") == Z3_PIN,
        "expected z3-solver==" + Z3_PIN,
    )
    require(re.fullmatch(r"[a-z0-9_.-]+", search) is not None, "unsupported stable ID")
    tools, binary = checker_files(), regression.file_digest(compiler)
    project = load(root)
    result = dict(
        schema="semaprax.first-match-law.v1",
        authority="none",
        project=project.digests(),
        tools=dict(
            compiler=binary,
            python=sys.version,
            z3=Z3_PIN,
            z3_library=z3.get_version_string(),
            checker=tools,
        ),
        **analyze(compiler, project, search),
    )
    require(
        load(root) == project
        and regression.file_digest(compiler) == binary
        and checker_files() == tools,
        "source or tool changed during the check",
    )
    return review.encode(result), EXIT[result["status"]]


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("project", type=Path, help="Project directory")
    parser.add_argument("--search", required=True, help="stable ID to inspect")
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--replay", type=Path, help="require this exact prior report")
    args = parser.parse_args()
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "supply an existing absolute scratch directory",
        )
        tempfile.tempdir = str(args.scratch)
        # The receipt is compared as bytes and never parsed or trusted.
        prior = review.read(args.replay, review.MAX_REPORT) if args.replay else None
        output, status = generate(args.compiler, args.project, args.search)
        require(prior is None or prior == output, "stale receipt")
    except (
        ValueError,
        OSError,
        KeyError,
        IndexError,
        TypeError,
        AttributeError,
        RecursionError,
        subprocess.TimeoutExpired,
        importlib.metadata.PackageNotFoundError,
        z3.Z3Exception,
    ) as error:
        print(f"first match law refused: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(output)
    return status


if __name__ == "__main__":
    sys.exit(main())
