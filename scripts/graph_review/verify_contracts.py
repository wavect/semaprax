"""Check a complete pure module using bounded Z3 call expansion or induction."""

import argparse
from contextlib import contextmanager
from pathlib import Path
import os
import stat
import subprocess
import sys
import tempfile

if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import call_inventory
import contract_explain
import induction_replay
import prove_body
import prove_calls
import prove_induction
import regression
import review
from regression import require


def tool_ids(*, variant_induction=False, uniqueness=False):
    tools = prove_induction.tool_ids()
    import variant_calls
    import fold_contracts
    import fold_math
    import fold_replay
    import fold_shape

    if variant_induction:
        import induct_variants

        path = Path(induct_variants.__file__).resolve()
        tools["review"][path.name] = regression.file_digest(path)
    if uniqueness:
        import scalar_unique
        import variant_unique
        import variant_unique_replay

        for module in (scalar_unique, variant_unique, variant_unique_replay):
            path = Path(module.__file__).resolve()
            tools["review"][path.name] = regression.file_digest(path)
    for module in (
        variant_calls,
        contract_explain,
        fold_contracts,
        fold_math,
        fold_replay,
        fold_shape,
        sys.modules[__name__],
    ):
        path = Path(module.__file__).resolve()
        tools["review"][path.name] = regression.file_digest(path)
    return tools


def recursive(nodes, *, builtins=frozenset()):
    # Removing leaves also removes diamonds. Only cycles and their callers
    # survive. Do not retry on a different engine after an unknown result.
    edges = {
        key: set(
            prove_calls.dependencies(
                [n["requires_graph"], n["body"], n["ensures_graph"]]
            )
        )
        - builtins
        for key, n in nodes.items()
    }
    while edges:
        leaves = {k for k, v in edges.items() if not v}
        if not leaves:
            return True
        edges = {k: v - leaves for k, v in edges.items() if k not in leaves}
    return False


def generate(
    compiler,
    source,
    *,
    variant_induction=False,
    unique_result=None,
    rank_prefix=None,
    variant_rank_prefix=None,
    explain_nodes=None,
):
    options = dict(
        variant_induction=variant_induction, uniqueness=unique_result is not None
    )
    tools = tool_ids(**options)
    data = review.read(source, review.MAX_SOURCE)
    raw, binary = review.compile_snapshot(compiler, data)
    result = _analyze(
        compiler,
        data,
        raw,
        binary,
        variant_induction,
        unique_result=unique_result,
        rank_prefix=rank_prefix,
        variant_rank_prefix=variant_rank_prefix,
        explain_nodes=explain_nodes,
    )
    require(
        tool_ids(**options) == tools and regression.file_digest(compiler) == binary,
        "tool drift",
    )
    require(review.read(source, review.MAX_SOURCE) == data, "source drift")
    return dict(result, tools=tools)


MAX_RUST_HOST = 17 << 20


def _inline_preview(host, inline, builder, module=None, expected_export=None):
    # The helper only parses Rust tokens. It sends its exact lowering to
    # the specified SDK for admission before writing anything on stdout.
    with (
        tempfile.TemporaryDirectory(prefix="spx-inline-") as work,
        tempfile.TemporaryFile() as output,
        tempfile.TemporaryFile() as error,
    ):
        command = [inline, "preview", "--source"]
        if module is not None:
            snapshot = Path(work).resolve() / "module.spx"
            snapshot.write_bytes(module)
            command.extend(["--module", str(snapshot)])
        if expected_export is not None:
            require(module is not None, "export comparison needs a shared module")
            command.extend(["--expect-export", expected_export])
        preview = subprocess.run(
            command,
            cwd=work,
            input=host,
            env={"LC_ALL": "C", "SEMAPRAX_INLINE_BUILDER": str(builder)},
            stdout=output,
            stderr=error,
            timeout=60,
        )
        error.seek(0)
        require(
            preview.returncode == 0 and not error.read(1),
            "inline preview refused; check semaprax-inline preview --source",
        )
        output.seek(0)
        source = output.read(review.MAX_SOURCE + 1)
        require(0 < len(source) <= review.MAX_SOURCE, "inline source limit")
        return source


def _read_module(path):
    # Explicit caller-selected files only. Pin the opened descriptor as well
    # as the pathname, using no-follow and nonblocking opens where available.
    before = path.lstat()
    require(
        path.suffix == ".spx" and stat.S_ISREG(before.st_mode),
        "expected a regular non-symlink .spx module",
    )

    def open_module(name, flags):
        return os.open(
            name, flags | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
        )

    with open(path, "rb", opener=open_module) as stream:
        actual = os.fstat(stream.fileno())
        require(
            stat.S_ISREG(actual.st_mode) and os.path.samestat(before, actual),
            "module changed before reading",
        )
        data = stream.read(review.MAX_SOURCE + 1)
    require(0 < len(data) <= review.MAX_SOURCE, "inline module size limit")
    return data


@contextmanager
def inline_inputs(
    compiler, hosts, inline, builder, *, module=None, expected_export=None
):
    """Keep host and tool identities stable through preview and proof."""
    require(inline and builder, "supply --inline and --builder for a Rust source")
    paths = dict(inline=inline, builder=builder)
    for path in (compiler, inline, builder):
        require(path.is_absolute() and path.is_file(), "absolute tool path required")

    def stamp(path):
        st = path.stat()
        return st.st_dev, st.st_ino, st.st_size, st.st_ctime_ns, st.st_mtime_ns

    def tools():
        return {key: regression.file_digest(path) for key, path in paths.items()}

    require(all(p.is_file() for p in hosts), "expected a regular Rust source file")
    watched = (*hosts, compiler, inline, builder)
    if module is not None:
        watched += (module,)
    before = list(map(stamp, watched))
    inventory = tools()
    data = [review.read(p, MAX_RUST_HOST) for p in hosts]
    module_data = _read_module(module) if module is not None else None
    projections = [
        (
            _inline_preview(host, inline, builder, module_data, expected_export),
            review.digest(host),
        )
        for host in data
    ]
    if module_data is not None:
        require(
            all(source == module_data for source, _ in projections),
            "inline module projection mismatch",
        )
    yield projections, inventory
    require(
        inventory == tools()
        and (module is None or _read_module(module) == module_data)
        and all(
            review.read(p, MAX_RUST_HOST) == host
            for p, host in zip(hosts, data, strict=True)
        )
        and list(map(stamp, watched)) == before,
        "inline input or tool changed during verification",
    )


def generate_inline(
    compiler,
    rust_source,
    inline,
    builder,
    *,
    unique_result=None,
    module=None,
    expected_export=None,
    explain_nodes=None,
):
    """Prove the SDK-admitted module, with a receipt bound to its Rust host."""
    inventory = tool_ids(uniqueness=unique_result is not None)
    with inline_inputs(
        compiler,
        [rust_source],
        inline,
        builder,
        module=module,
        expected_export=expected_export,
    ) as (
        projections,
        tools,
    ):
        ((source, host_digest),) = projections
        raw, binary = review.compile_snapshot(compiler, source)
        result = _analyze(
            compiler,
            source,
            raw,
            binary,
            False,
            inline=True,
            explain_nodes=explain_nodes,
            unique_result=unique_result,
        )
        require(
            inventory == tool_ids(uniqueness=unique_result is not None)
            and regression.file_digest(compiler) == binary,
            "tool drift",
        )
    result["input"]["rust_source"] = host_digest
    if module is not None:
        result["input"]["source_kind"] = "file"
    if expected_export is not None:
        result["input"]["selected_export"] = expected_export
    return dict(result, tools={**inventory, **tools}, scope="inline_semaprax_only")


def _isolated_item(compiler, source, graph, binary, variant_induction, tools):
    # A previous solver query can change Z3's choice of a valid witness.
    # Run subsequent modules in fresh interpreters. Only this process holds
    # the live compiler inventory. There is no CLI for loading saved graphs.
    command = [
        sys.executable,
        "-I",
        "-B",
        "-c",
        "import sys; sys.path.insert(0, sys.argv[1]); "
        "import verify_contracts; verify_contracts._child()",
        str(Path(__file__).resolve().parent),
        str(compiler),
        binary,
        str(len(source)),
        str(int(variant_induction)),
        tempfile.gettempdir(),
    ]
    completed = subprocess.run(
        command, input=source + graph, capture_output=True, timeout=240
    )
    require(
        completed.returncode == 0 and not completed.stderr,
        "batch module verification failed",
    )
    item = review.decode(completed.stdout, review.MAX_REPORT)
    require(
        item.pop("tools") == tools
        and item["input"]["compiler"] == binary
        and item["input"]["source"] == review.digest(source)
        and item["input"]["graph"] == review.digest(graph),
        "batch module drift",
    )
    return item


def _child():
    _, _, compiler, binary, length, mode, scratch = sys.argv
    tempfile.tempdir = scratch
    length = int(length)
    require(0 <= length <= review.MAX_SOURCE, "source limit")
    data = sys.stdin.buffer.read(length)
    graph = sys.stdin.buffer.read(review.MAX_GRAPH + 1)
    require(len(data) == length and len(graph) <= review.MAX_GRAPH, "graph frame")
    variant_induction = mode == "1"
    tools = tool_ids(variant_induction=variant_induction)
    result = _analyze(Path(compiler), data, graph, binary, variant_induction)
    require(tool_ids(variant_induction=variant_induction) == tools, "tool drift")
    sys.stdout.buffer.write(render(dict(result, tools=tools), False, review.MAX_REPORT))


def generate_batch(compiler, sources, *, variant_induction=False):
    require(review._bundle is None, "batch verification requires loose modules")
    import graph_batch

    require(2 <= len(sources) <= 16, "expected 2 to 16 contract modules")
    data = [review.read(path, review.MAX_SOURCE) for path in sources]
    driver = Path(graph_batch.__file__).resolve()
    driver_id = regression.file_digest(driver)
    tools = tool_ids(variant_induction=variant_induction)
    original = graph_batch.stamp(compiler)
    binary = regression.file_digest(compiler)
    # Only the compiler's live, request-bound graph inventory is shared.
    # Each call creates a new profile, call graph and set of obligations.
    graphs = graph_batch.CompiledGraphs(compiler, data, binary)
    items = []
    remaining = review.MAX_REPORT
    for source in data:
        raw, _ = graphs.take(compiler, binary, source)
        if items:
            item = _isolated_item(
                compiler, source, raw, binary, variant_induction, tools
            )
        else:
            item = _analyze(compiler, source, raw, binary, variant_induction)
        remaining -= len(review.encode(item))
        require(remaining >= 0, "full report too large")
        items.append(item)
    require(
        regression.file_digest(driver) == driver_id
        and tool_ids(variant_induction=variant_induction) == tools
        and regression.file_digest(compiler) == binary
        and graph_batch.stamp(compiler) == original,
        "tool drift",
    )
    for path, snapshot in zip(sources, data, strict=True):
        require(review.read(path, review.MAX_SOURCE) == snapshot, "source drift")
    return dict(
        schema="semaprax.graph-contract-batch.v1",
        authority="none",
        runtime_limits_proved=False,
        graph_batch=driver_id,
        tools=tools,
        items=items,
        status=prove_calls.worst(item["status"] for item in items),
    )


def _has_variants(graph):
    return any(
        n.get("kind") == "variant" and n.get("identity_origin") != "compiler_owned"
        for n in graph["nodes"]
    )


def require_inline_graph(graph):
    require(
        not _has_variants(graph)
        and graph["permits"] == []
        and graph["schema"]
        in ("semaprax.graph.v10", "semaprax.graph.v15", "semaprax.graph.v16")
        and all(
            n["kind"] != "import"
            and (
                n["kind"] != "function"
                or (
                    n["effects"] == []
                    and n["return_type_id"] in ("bool", "i64")
                    and all(p["type_id"] in ("i64", "bool") for p in n["params"])
                )
            )
            for n in graph["nodes"]
        ),
        "expected pure inline scalar module",
    )


def _analyze(
    compiler,
    data,
    raw,
    binary,
    variant_induction,
    *,
    inline=False,
    unique_result=None,
    rank_prefix=None,
    variant_rank_prefix=None,
    explain_nodes=None,
):
    import induction
    import body_proof
    import body_terms
    import variant_calls

    graph = review.decode(raw)
    if inline:
        require_inline_graph(graph)
    variants = _has_variants(graph)
    profile = variant_calls.profile(graph) if variants else None
    import call_eval

    scalar_patterns = not variants and graph["schema"] == "semaprax.graph.v16"
    scalar_words = not variants and graph["schema"] in (
        "semaprax.graph.v10",
        "semaprax.graph.v15",
        "semaprax.graph.v16",
    )
    word_profile = scalar_words or (
        variants and graph["schema"] in call_inventory.VARIANT_WORD_SCHEMAS
    )
    nodes, templates = call_inventory.inventory(
        graph,
        variants=variants,
        variant_calls=profile is not None,
        allow_bitwise=word_profile,
        scalar_matches=scalar_patterns,
    )
    require(
        nodes and len(nodes) + len(templates) <= prove_body.MAX_FUNCTIONS,
        "invalid callable count",
    )
    require(
        sum(
            2 + len(n["requires_graph"]) + len(n["ensures_graph"])
            for n in nodes.values()
        )
        <= prove_body.MAX_OBLIGATIONS,
        "too many obligations",
    )
    info = dict(
        schema=graph["schema"],
        compiler=binary,
        revision=graph["revision"],
        graph=review.digest(raw),
        source=review.digest(data),
    )
    limits = dict(timeout_ms=body_proof.TIMEOUT_MS, rlimit=body_proof.RESOURCE_LIMIT)
    builtins = (call_eval.BITWISE if word_profile else frozenset()) | frozenset(
        body_terms.INTEGER_CASTS
    )
    bitwise = word_profile and prove_calls.uses_bitwise(nodes)
    cycles = recursive(nodes, builtins=builtins)
    extended = any(
        item.get("type_id") in ("i32", "u8", "usize")
        for node in nodes.values()
        for item in [*node["params"], node["result"]]
    ) or any(
        key in body_terms.INTEGER_CASTS
        for node in nodes.values()
        for key in node.get("calls", [])
    )
    if extended:
        require(
            not (cycles or variants or inline or unique_result is not None),
            "integer widths require acyclic scalar contracts",
        )
    if rank_prefix is not None:
        require(
            type(rank_prefix) is int
            and 1 <= rank_prefix <= 4
            and cycles
            and not (variants or templates or inline or variant_induction),
            "rank prefix requires ordinary recursive scalar functions",
        )
    if variant_rank_prefix is not None:
        require(
            type(variant_rank_prefix) is int
            and 1 <= variant_rank_prefix <= 4
            and variant_induction
            and not inline
            and rank_prefix is None,
            "variant rank prefix requires explicit variant induction",
        )
    if variants and bitwise:
        require(
            not templates
            and (not cycles or (variant_induction and profile is not None)),
            "expected acyclic monomorphic variant word module or explicit variant induction",
        )
        if profile is not None:
            profile.allow_bitwise = True
    if unique_result is not None:
        require(
            type(unique_result) is str
            and unique_result in nodes
            and not templates
            and (
                (
                    not variants
                    and nodes[unique_result]["return_type_id"] in ("bool", "i64")
                )
                or (
                    profile is not None
                    and (not cycles or variant_induction)
                    and nodes[unique_result]["return_type_id"] in profile.types
                )
            ),
            "expected a monomorphic scalar module or a flat Copy variant result",
        )
    if variant_induction:
        import induct_variants

        require(
            cycles and profile is not None and not templates,
            "recursive Copy variant module required",
        )
        engine = "variant_induction"
        limits.update(
            replay_frames_per_function=variant_calls.MAX_ACTIVE, symbolic_slots=64
        )
        rows = induct_variants.solve(
            compiler, data, info, nodes, profile, rank_prefix=variant_rank_prefix
        )
    elif cycles and profile is None:
        require(
            not templates
            and graph["schema"]
            in ("semaprax.graph.v10", "semaprax.graph.v15", "semaprax.graph.v16"),
            "ordinary recursive module required",
        )

        def replay(root, args):
            return induction_replay.replay(
                compiler,
                data,
                info,
                nodes,
                root,
                args,
                variants=variants,
                allow_bitwise=bitwise,
            )

        engine = "induction"
        limits.update(
            frames=induction_replay.MAX_DEPTH,
            events=induction_replay.MAX_EVENTS,
            steps=induction_replay.MAX_STEPS,
        )
        rows = induction.solve(
            nodes, replay, allow_bitwise=bitwise, rank_prefix=rank_prefix
        )
    else:
        engine = "variant_calls" if profile is not None else "calls"
        if cycles:
            profile.admit_recursion(nodes)
            engine = "variant_recursion"
            limits.update(frames_per_function=profile.max_active)
        folds = {}
        if scalar_words and not cycles and not templates:
            import fold_contracts

            folds = fold_contracts.summaries(graph, nodes)
            if folds:
                engine = "affine_calls"
                limits.update(fold_steps=1 << 24, replay_steps=10000)
        rows = prove_calls.solve_calls(
            compiler,
            data,
            info,
            nodes,
            variants=variants,
            profile=profile,
            allow_bitwise=bitwise,
            folds=folds,
        )
    if explain_nodes is not None:
        explain_nodes.update(nodes)
    groups, status = prove_calls.summarize(rows, templates)
    extra = {}
    if rank_prefix is not None:
        extra["rank_prefix"] = rank_prefix
    if variant_rank_prefix is not None:
        extra["variant_rank_prefix"] = variant_rank_prefix
    if unique_result is not None:
        if not variants:
            import scalar_unique

            decision = scalar_unique.check(
                nodes, unique_result, status, bitwise=bitwise
            )
        else:
            import variant_unique

            limits.update(symbolic_slots=64)
            decision = variant_unique.check(
                profile, nodes, unique_result, status, inductive=variant_induction
            )
        extra["uniqueness"] = decision
        if status == "proved":
            status = {
                "ambiguous": "refuted",
                "unique": "proved",
                "unknown": "incomplete",
            }[decision["status"]]
    return dict(
        **extra,
        schema="semaprax.graph-contract-check.v1",
        authority="none",
        engine=engine,
        variants=variants,
        status=status,
        functions=rows,
        templates=groups,
        input=info,
        runtime_limits_proved=False,
        limits=limits,
    )


def _compact(result, digest):
    pack = (
        prove_induction.packed
        if result["engine"] in ("induction", "variant_induction")
        else prove_calls.packed
    )
    brief = pack(result, digest)
    brief.update(
        schema="semaprax.compact-graph-contract-check.v1",
        engine=result["engine"],
        variants=result["variants"],
        authority="none",
        runtime_limits_proved=False,
    )
    for key in ("rank_prefix", "variant_rank_prefix", "scope", "uniqueness"):
        if key in result:
            brief[key] = result[key]
    return brief


def _verdict_item(item):
    extra = {}
    for key in ("rank_prefix", "variant_rank_prefix"):
        if key in item:
            extra[key] = item[key]
    if "uniqueness" in item:
        extra["uniqueness"] = {key: item["uniqueness"][key] for key in ("id", "status")}
    return dict(
        **extra,
        engine=item["engine"],
        status=item["status"],
        functions=len(item["functions"]),
        templates=len(item["templates"]),
        unproved=[
            [row["id"], row["status"]]
            for row in item["functions"] + item["templates"]
            if row["status"] != "proved"
        ],
    )


def render(result, compact, budget, prior=None, *, verdict=False, explain_nodes=None):
    raw = review.encode(result)
    require(len(raw) <= review.MAX_REPORT, "full report too large")
    require(prior is None or prior == raw, "stale receipt")
    require(
        sum((compact, verdict, explain_nodes is not None)) <= 1,
        "conflicting projections",
    )
    if explain_nodes is not None:
        raw = contract_explain.explain(result, explain_nodes)
    elif verdict:
        items = (
            result["items"]
            if result.get("schema") == "semaprax.graph-contract-batch.v1"
            else [result]
        )
        raw = review.encode(
            dict(
                schema="semaprax.graph-contract-verdict.v1",
                authority="none",
                runtime_limits_proved=False,
                status=result["status"],
                full=review.digest(raw),
                items=[_verdict_item(item) for item in items],
                **({"scope": result["scope"]} if "scope" in result else {}),
            )
        )
    elif compact:
        if result.get("schema") == "semaprax.graph-contract-batch.v1":
            brief = dict(
                schema="semaprax.compact-graph-contract-batch.v1",
                authority="none",
                runtime_limits_proved=False,
                status=result["status"],
                full=review.digest(raw),
                items=[
                    _compact(
                        item,
                        review.digest(review.encode(dict(item, tools=result["tools"]))),
                    )
                    for item in result["items"]
                ],
            )
        else:
            brief = _compact(result, review.digest(raw))
        raw = review.encode(brief)
    require(len(raw) <= budget <= review.MAX_REPORT, "response limit")
    return raw


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--source", type=Path)
    inputs.add_argument(
        "--rust-source",
        type=Path,
        help="check the inline SEMAPRAX module in this Rust host",
    )
    parser.add_argument(
        "--module", type=Path, action="append", help="external inline .spx module"
    )
    parser.add_argument(
        "--inline", type=Path, help="absolute semaprax-inline path for --rust-source"
    )
    parser.add_argument(
        "--builder",
        type=Path,
        help="absolute semaprax-native-rust-sdk path for --rust-source",
    )
    inputs.add_argument(
        "--batch", type=Path, nargs="+", action="append", metavar="FILE"
    )
    parser.add_argument(
        "--record-contracts",
        action="store_true",
        help="check the contracts on flat record inputs in one source",
    )
    parser.add_argument(
        "--record-rank",
        nargs=2,
        action="append",
        metavar=("FUNCTION_ID", "FIELD_ID"),
        help="select a record recursion rank field in priority order",
    )
    projection = parser.add_mutually_exclusive_group()
    projection.add_argument("--compact", action="store_true")
    projection.add_argument("--verdict", action="store_true")
    projection.add_argument(
        "--explain",
        action="store_true",
        help="show obligations and replayed failures for one source or Rust host",
    )
    parser.add_argument(
        "--variant-induction",
        action="store_true",
        help="prove Copy variant recursion with guarded summaries and payload descent",
    )
    parser.add_argument(
        "--unique-result",
        metavar="ID",
        action="append",
        help="require one permitted scalar or flat Copy variant result",
    )
    parser.add_argument(
        "--rank-prefix",
        action="append",
        choices=("1", "2", "3", "4"),
        metavar="N",
        help="use the first N signed parameters for scalar recursive descent",
    )
    parser.add_argument(
        "--variant-rank-prefix",
        action="append",
        choices=("1", "2", "3", "4"),
        metavar="N",
        help="use the first N padded rank columns with --variant-induction",
    )
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private absolute scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        require(
            args.record_rank is None or args.record_contracts,
            "--record-rank requires --record-contracts",
        )
        record_ranks = (
            [tuple(pair) for pair in args.record_rank] if args.record_rank else None
        )
        require(
            not record_ranks or len(set(record_ranks)) == len(record_ranks),
            "duplicate record rank",
        )
        require(
            args.rank_prefix is None
            or (
                args.source is not None
                and len(args.rank_prefix) == 1
                and not args.variant_induction
            ),
            "supply --rank-prefix once with --source only",
        )
        require(
            args.variant_rank_prefix is None
            or (
                args.source is not None
                and len(args.variant_rank_prefix) == 1
                and args.variant_induction
            ),
            "supply --variant-rank-prefix once with --source and --variant-induction",
        )
        require(
            args.unique_result is None
            or (args.batch is None and len(args.unique_result) == 1),
            "supply --unique-result once with --source or --rust-source",
        )
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        require(
            args.module is None
            or (args.rust_source is not None and len(args.module) == 1),
            "supply --module once with --rust-source only",
        )
        require(
            not (args.explain and args.batch),
            "--explain requires one source or Rust host",
        )
        explain_nodes = {} if args.explain else None
        if args.rust_source is None:
            require(
                not (args.inline or args.builder), "inline tools require --rust-source"
            )
        if args.record_contracts:
            require(
                args.source is not None
                and not any(
                    (
                        args.variant_induction,
                        args.rank_prefix,
                        args.variant_rank_prefix,
                        args.explain,
                        args.compact,
                    )
                ),
                "--record-contracts requires --source and supports full or --verdict output",
            )
            # Establish the trusted library path before any direct Z3 imports.
            tool_ids()
            import record_contracts

            result = record_contracts.generate(
                args.compiler,
                args.source,
                tool_ids,
                unique_result=args.unique_result[0] if args.unique_result else None,
                **({"record_ranks": record_ranks} if record_ranks else {}),
            )
        elif args.rust_source is not None:
            require(
                not args.variant_induction,
                "inline verification requires scalar functions",
            )
            result = generate_inline(
                args.compiler,
                args.rust_source,
                args.inline,
                args.builder,
                unique_result=args.unique_result[0] if args.unique_result else None,
                explain_nodes=explain_nodes,
                module=args.module[0] if args.module else None,
            )
        elif args.batch is None:
            result = generate(
                args.compiler,
                args.source,
                variant_induction=args.variant_induction,
                rank_prefix=int(args.rank_prefix[0]) if args.rank_prefix else None,
                variant_rank_prefix=int(args.variant_rank_prefix[0])
                if args.variant_rank_prefix
                else None,
                unique_result=args.unique_result[0] if args.unique_result else None,
                explain_nodes=explain_nodes,
            )
        else:
            require(len(args.batch) == 1, "supply --batch once")
            result = generate_batch(
                args.compiler, args.batch[0], variant_induction=args.variant_induction
            )
        wire = render(
            result,
            args.compact,
            args.max_bytes,
            prior,
            verdict=args.verdict,
            explain_nodes=explain_nodes,
        )
        require(
            not args.verify or review.read(args.verify, review.MAX_REPORT) == prior,
            "receipt drift",
        )
        sys.stdout.buffer.write(wire)
        return prove_body.EXIT[result["status"]]
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as err:
        print(f"Contract verification refused. {err}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
