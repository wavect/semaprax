"""Private entry point for the embedded semaprax verify --contracts command."""

import contextvars
import importlib.metadata
import threading
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(ROOT))
# Load the bundled modules from this isolated directory before any other path.
import verify_contracts as verifier  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402
import compiler_reads  # noqa: E402
from regression import require  # noqa: E402


def _inventory_beside(name, work):
    """Inventory the tools while one other thread does work, then join both."""
    # The thread must inherit CompilerReads. Opening a separate scope or
    # hashing outside the context would miss comparison with the snapshot.
    result = []
    errors = []

    def run():
        try:
            result.append(work())
        except BaseException as error:
            errors.append(error)

    thread = threading.Thread(
        target=contextvars.copy_context().run, args=(run,), name=name
    )
    thread.start()
    try:
        current = tools()
    finally:
        thread.join()
    if errors:
        raise errors[0]
    return current, result[0]


def checked_identities(compiler):
    """Join independent inventory and live executable reads before use."""
    return _inventory_beside("live-compiler", lambda: regression.file_digest(compiler))


def tools():
    require(
        importlib.metadata.version("z3-solver") == "5.5.0.0",
        "expected z3-solver==5.5.0.0",
    )
    result = verifier.tool_ids()
    # Include the dispatcher and every bundled module, even when a branch
    # (such as counterexample replay) is unused in this particular proof.
    # An archive is reread in full here. Loose files support the profiler.
    bundle = review._bundle
    for path in sorted(ROOT.glob("*.py")) if bundle is None else bundle.paths():
        result["review"][path.name] = regression.file_digest(path)
    return result


def check(
    compiler, data, raw, binary, before, record_ranks=None, *, variant_induction=False
):
    graph = review.decode(raw)
    nodes = graph["nodes"]
    declarations = [n for n in nodes if n["kind"] in ("function", "function_template")]
    require(len(declarations) <= review.MAX_FUNCTIONS, "function inventory too large")
    records = any(n["kind"] == "record" for n in nodes) or any(
        n["id"].startswith("quantifier:") for n in declarations
    )
    require(not variant_induction or not records, "expected Copy variant induction")
    if (
        not record_ranks
        and not variant_induction
        and any(
            any(p.get("type_id") in ("f32", "f64") for p in n.get("params", []))
            or "core.num.f64_from_i64" in n.get("calls", [])
            or "core.num.i64_from_f64" in n.get("calls", [])
            for n in declarations
        )
    ):
        import float_contracts

        return float_contracts.analyze(compiler, data, binary, graph, declarations)
    if (
        not record_ranks
        and not variant_induction
        and any(
            n.get("return_type_id") == "bool"
            and [p.get("type_id") for p in n.get("params", [])]
            == ["nominal:8:core.vec:1:6:string"]
            for n in declarations
        )
    ):
        import text_list_contracts

        return text_list_contracts.analyze(compiler, data, binary, graph, declarations)
    if (
        not record_ranks
        and not variant_induction
        and any(
            n.get("return_type_id") == "i64"
            and n.get("ensures_graph")
            and [p.get("type_id") for p in n.get("params", [])]
            == ["nominal:8:core.vec:1:3:i64", "usize", "i64"]
            for n in declarations
        )
    ):
        import list_lookup

        return list_lookup.analyze(compiler, data, binary, graph, declarations)
    if not record_ranks and any(
        op.startswith(("core.collection.map.", "core.map."))
        for node in declarations
        for op in node.get("calls", [])
    ):
        import map_contracts

        return map_contracts.analyze(compiler, data, binary, graph, declarations)
    if (
        records
        and not record_ranks
        and any(
            n.get("return_type_id") == "nominal:8:core.vec:1:3:i64"
            and n.get("ensures_graph")
            for n in declarations
        )
    ):
        import list_contracts

        return list_contracts.analyze(compiler, data, binary, graph, declarations)
    if records:
        import record_contracts

        index = {n["id"]: n for n in nodes}
    unsupported = {}
    for node in declarations:
        key = node["id"]
        if key.startswith("quantifier:"):
            continue
        if node["effects"]:
            unsupported[key] = "effects"
        elif not node["ensures_graph"]:
            if not (records and not node["requires_graph"]):
                unsupported[key] = "missing_postcondition"
        elif node["identity_origin"] != "explicit" or not node["persistent"]:
            unsupported[key] = "missing_explicit_id"
        elif records and not record_contracts.supported_signature(index, node):
            unsupported[key] = "unsupported_record_signature"
    require(
        not record_ranks
        or (any(n["kind"] == "record" for n in nodes) and not unsupported),
        "record rank requires an admitted record profile",
    )
    if not any(n.get("ensures_graph") for n in declarations):
        unsupported.update({n["id"]: "missing_postcondition" for n in declarations})
    reason = "unsupported_declarations"
    if not unsupported and declarations:
        try:
            if records:
                if record_ranks:
                    return record_contracts.analyze(
                        compiler, data, raw, binary, before, record_ranks=record_ranks
                    )
                return record_contracts.analyze(compiler, data, raw, binary, before)
            return verifier._analyze(compiler, data, raw, binary, variant_induction)
        except ValueError as error:
            # Admission failures yield an inventory. Never retry a failed
            # analysis through a weaker checker or mask a bad replay.
            if not str(error).startswith(
                (
                    "unsupported ",
                    "expected module graph",
                    "range width",
                    "expected a direct quantified",
                    "pure record module required",
                    "record expression budget",
                    "quantified contract event budget",
                )
            ):
                raise
            reason = str(error)
    return dict(
        engine="record_contracts" if records else "graph_contracts",
        status="incomplete",
        reason=reason,
        functions=[
            dict(
                id=n["id"],
                status="incomplete",
                reason=unsupported.get(n["id"], "unverified_module"),
            )
            for n in declarations
        ],
        templates=[],
    )


def check_project_coverage(project, analysis):
    """Match the solver's concrete roots to the independently linked entry."""
    if analysis["status"] == "incomplete":
        return
    declarations = [row["id"] for row in project["declarations"]]
    groups = {}
    for instance in project["instances"]:
        groups.setdefault(instance["template"], []).append(instance["id"])
    functions = analysis["functions"]
    observed = [
        {key: row[key] for key in ("id", "template", "instance", "type_arguments")}
        for row in functions
        if "template" in row
    ]
    ordinary = [row["id"] for row in functions if "template" not in row]

    def by_id(row):
        return row["id"]

    require(
        sorted(observed, key=by_id) == sorted(project["instances"], key=by_id)
        and sorted(ordinary + list(groups)) == sorted(declarations)
        and [(row["id"], row["instances"]) for row in analysis["templates"]]
        == [(name, sorted(ids)) for name, ids in sorted(groups.items())],
        "locked entry proof inventory mismatch",
    )
    if analysis["status"] == "proved":
        require(
            all(row["status"] == "proved" for row in functions + analysis["templates"]),
            "partial locked entry proof",
        )


def failures(analysis):
    result = []
    omitted = 0

    def append(identity, evidence, argument_key, argument, fallback):
        nonlocal omitted
        if type(evidence) is not dict:
            return
        mode = evidence.get("mode")
        if mode not in ("interpreter_trace", "interpreter_wrapper") and not (
            mode is None and evidence.get("interpreter") and evidence.get("trace")
        ):
            return
        if len(result) == 8:
            omitted += 1
            return
        site = evidence.get("failure", {})
        phase = site.get("phase", evidence.get("phase", fallback.get("phase")))
        index = site.get("index", evidence.get("index", fallback.get("index")))
        entry = dict(
            id=identity,
            phase=phase,
            clause=evidence.get("clause"),
            status=evidence.get("status"),
        )
        if index is not None:
            entry["index"] = index
        if argument is not None:
            parts = (
                argument
                if argument_key == "arguments" and type(argument) is list
                else [argument]
            )
            sizes = [
                len(value.encode("utf-8"))
                if type(value) is str
                else len(review.encode(value).rstrip(b"\n"))
                for value in parts
            ]
            if all(size <= 256 for size in sizes) and sum(sizes) <= 2048:
                entry[argument_key] = argument
            else:
                entry[argument_key + "_omitted"] = True
        result.append(entry)

    for row in analysis["functions"] + analysis["templates"]:
        if row.get("status") != "refuted":
            continue
        witness = row.get("witness")
        if type(witness) is dict:
            append(
                row["id"],
                witness.get("replay"),
                "argument",
                witness.get("argument"),
                {},
            )
        if type(row.get("replay")) is dict:
            replay = row["replay"]
            append(row["id"], replay, "arguments", replay.get("args"), row)
        for item in row.get("obligations", []):
            if item.get("status") == "refuted":
                replay = item.get("replay")
                args = (
                    replay.get("args", item.get("args"))
                    if type(replay) is dict
                    else None
                )
                append(row["id"], replay, "arguments", args, item)
    return result, omitted


def verify(
    compiler,
    source,
    projection,
    receipt=None,
    *,
    record_ranks=None,
    project_binding=None,
    list_laws=False,
    exercise_limit=None,
    strict_coverage=False,
    fault_path=None,
    variant_induction=False,
    exercise_seed=None,
):
    with compiler_reads.checking(compiler):
        return _verify(
            compiler,
            source,
            projection,
            receipt,
            record_ranks,
            project_binding,
            list_laws,
            exercise_limit,
            strict_coverage,
            fault_path,
            variant_induction,
            exercise_seed,
        )


def _verify(
    compiler,
    source,
    projection,
    receipt,
    record_ranks,
    project_binding,
    list_laws=False,
    exercise_limit=None,
    strict_coverage=False,
    fault_path=None,
    variant_induction=False,
    exercise_seed=None,
    *,
    pinned_tools=None,
):
    require(
        exercise_seed is None
        or (
            exercise_limit is not None
            and type(exercise_seed) is int
            and 0 <= exercise_seed < 1 << 64
        ),
        "invalid exercise seed",
    )
    require(projection in ("full", "summary", "explain"), "unknown projection")
    require(
        not strict_coverage or exercise_limit is not None or fault_path is not None,
        "strict coverage requires exercise or faults",
    )
    require(
        not list_laws or exercise_limit is None,
        "list laws cannot exercise scalar bodies",
    )
    require(
        not variant_induction
        or (
            not record_ranks
            and not list_laws
            and project_binding is None
            and fault_path is None
        ),
        "invalid variant induction options",
    )
    fault_bytes = None
    if fault_path is not None:
        require(
            not list_laws and exercise_limit is None and not record_ranks,
            "faults require ordinary scalar verification",
        )
        import fault_manifest

        fault_bytes = review.read(fault_path, fault_manifest.MAX_MANIFEST)
        fault_manifest.parse(fault_bytes)
    prior = review.read(receipt, review.MAX_REPORT) if receipt else None
    binding_bytes = None
    project = None
    if project_binding is not None:
        binding = Path(project_binding)
        require(
            not binding.is_symlink() and binding.resolve().parent == ROOT,
            "project binding must be a direct private workspace file",
        )
        binding_bytes = review.read(binding, review.MAX_REPORT)
        project = review.decode(binding_bytes, review.MAX_REPORT)
        require(
            type(project) is dict and review.encode(project) == binding_bytes,
            "expected canonical project binding",
        )
    data = review.read(source, review.MAX_SOURCE)
    if project is not None:
        require(
            project.get("projection") == review.digest(data), "wrong project source"
        )
    # The compiler child needs neither Z3 nor the analysis modules. It still
    # runs right after its own live byte check. Join before using the graph.
    before, (raw, binary) = _inventory_beside(
        "graph-snapshot", lambda: review.compile_snapshot(compiler, data)
    )
    require(pinned_tools is None or before == pinned_tools, "session tool drift")
    if list_laws:
        require(not record_ranks, "list laws cannot take a record rank")
        from list_laws import analyze

        analysis = analyze(compiler, data, raw, binary, project)
    else:
        analysis = check(
            compiler,
            data,
            raw,
            binary,
            before,
            record_ranks,
            variant_induction=variant_induction,
        )
    faults = None
    if fault_bytes is not None:
        import contract_faults

        if project is not None:
            check_project_coverage(project, analysis)
        faults = contract_faults.analyze(
            compiler,
            data,
            raw,
            binary,
            analysis,
            fault_bytes,
            strict_coverage,
            check,
            before,
        )
    runtime = None
    if exercise_limit is not None:
        import contract_exercise

        import exercise_sampling

        table = exercise_sampling.read(ROOT) if exercise_seed is not None else None
        runtime = contract_exercise.exercise(
            compiler,
            data,
            raw,
            binary,
            analysis,
            exercise_limit,
            strict_coverage,
            seed=exercise_seed,
            table=table,
        )
        if table is not None:
            require(exercise_sampling.read(ROOT) == table, "property draw drift")
    after, live = checked_identities(compiler)
    require(
        before == after
        and live == binary
        and review.read(source, review.MAX_SOURCE) == data,
        "source or tool drift",
    )
    if binding_bytes is not None:
        require(
            not binding.is_symlink()
            and binding.resolve().parent == ROOT
            and review.read(binding, review.MAX_REPORT) == binding_bytes,
            "project binding drift",
        )
    common = dict(
        status=analysis["status"],
        authority="none",
        runtime_limits_proved=False,
        engine=analysis["engine"],
    )
    if faults is not None:
        common.update(
            faults=faults,
            status="proved" if faults["status"] == "passed" else "incomplete",
        )
    if runtime is not None:
        common.update(status=contract_exercise.verdict(runtime), exercise=runtime)
    if project is not None:
        if not list_laws:
            check_project_coverage(project, analysis)
        common["project"] = project
    full = review.encode(
        dict(
            **common,
            schema="semaprax.contract-fault-report.v1"
            if faults is not None
            else "semaprax.contract-exercise.v1"
            if runtime is not None
            else "semaprax.list-law-verification.v1"
            if list_laws
            else (
                "semaprax.project-contract-verification.v1"
                if project is not None
                else "semaprax.contract-verification.v1"
            ),
            source=review.digest(data),
            graph=review.digest(raw),
            compiler=binary,
            tools=before,
            analysis={k: v for k, v in analysis.items() if k != "tools"},
        )
    )
    require(len(full) <= review.MAX_REPORT, "receipt too large")
    if receipt:
        require(
            prior == full == review.read(receipt, review.MAX_REPORT),
            "stale or changed receipt",
        )
    if projection in ("summary", "explain"):
        inventory = [
            [row["id"], row["status"], *([row["reason"]] if row.get("reason") else [])]
            for row in analysis["functions"] + analysis["templates"]
        ]
        summary = dict(
            **common,
            schema="semaprax.contract-fault-summary.v1"
            if faults is not None
            else "semaprax.contract-exercise-summary.v1"
            if runtime is not None
            else "semaprax.list-law-summary.v1"
            if list_laws
            else (
                "semaprax.project-contract-summary.v1"
                if project is not None
                else "semaprax.contract-summary.v1"
            ),
            receipt=review.digest(full),
            functions=inventory,
        )
        if faults is not None:
            summary["faults"] = contract_faults.summary(faults)
        if runtime is not None:
            summary["exercise"] = contract_exercise.summary(runtime)
        for key in ("scope", "reason"):
            if key in analysis:
                summary[key] = analysis[key]
        if projection == "explain":
            summary["failures"], summary["failures_omitted"] = failures(analysis)
        full = review.encode(summary)
    require(len(full) <= review.MAX_REPORT, "response too large")
    if binding_bytes is not None:
        require(
            not binding.is_symlink()
            and binding.resolve().parent == ROOT
            and review.read(binding, review.MAX_REPORT) == binding_bytes,
            "project binding drift",
        )
    if fault_bytes is not None:
        require(
            review.read(fault_path, fault_manifest.MAX_MANIFEST) == fault_bytes,
            "fault manifest drift",
        )
    return verifier.prove_body.EXIT[common["status"]], full


if __name__ == "__main__":
    try:
        # The CLI supplied this private directory. No ambient scratch search.
        tempfile.tempdir = str(ROOT)
        compiler, source, projection, *extra = sys.argv[1:]
        receipt = (
            Path(extra.pop(0)) if extra and not extra[0].startswith("--") else None
        )
        ranks = []
        binding = None
        list_laws = False
        variant_induction = False
        exercise_limit = None
        exercise_seed = None
        strict_coverage = False
        fault_path = None
        while extra:
            flag = extra.pop(0)
            if flag == "--faults" and fault_path is None and extra:
                fault_path = Path(extra.pop(0))
            elif flag == "--exercise" and exercise_limit is None and extra:
                exercise_limit = int(extra.pop(0))
            elif flag == "--exercise-seed" and exercise_seed is None and extra:
                exercise_seed = int(extra.pop(0))
            elif flag == "--strict-coverage" and not strict_coverage:
                strict_coverage = True
            elif flag == "--list-laws" and not list_laws:
                list_laws = True
            elif flag == "--variant-induction" and not variant_induction:
                variant_induction = True
            elif flag == "--record-rank":
                require(len(extra) >= 2, "missing rank identity")
                ranks.append((extra.pop(0), extra.pop(0)))
            elif flag == "--project-binding":
                require(
                    binding is None and extra, "missing or duplicate project binding"
                )
                binding = Path(extra.pop(0))
            else:
                raise ValueError("unexpected verifier option")
        require(len(set(ranks)) == len(ranks), "duplicate record rank")
        code, wire = verify(
            Path(compiler),
            Path(source),
            projection,
            receipt,
            record_ranks=ranks or None,
            project_binding=binding,
            list_laws=list_laws,
            exercise_limit=exercise_limit,
            exercise_seed=exercise_seed,
            strict_coverage=strict_coverage,
            fault_path=fault_path,
            variant_induction=variant_induction,
        )
    except (
        OSError,
        ImportError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(
            "Contract verification refused.", ascii(str(error))[:512], file=sys.stderr
        )
        sys.exit(2)
    sys.stdout.buffer.write(wire)
    sys.exit(code)
