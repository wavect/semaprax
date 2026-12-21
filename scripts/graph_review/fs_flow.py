"""Review bounded, caller-selected filesystem data and control dependencies."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import capability_paths as cap  # noqa: E402
import impact  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

MAX_WORK = 20000
MAX_DEPTH = 128
MAX_PATH_STEPS = 250000
READ = "core.host.file-read"
WRITE = "core.host.file-write-new"
ROLES = ("path", "path_length", "payload", "payload_length")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def parse_inventory(raw):
    require(len(raw) <= impact.MAX_INVENTORY, "inventory exceeds limit")
    doc = cap.decode(raw)
    require(
        type(doc) is dict
        and set(doc) == {"schema", "source", "revision", "function", "sources", "sinks"}
        and doc["schema"] == "semaprax.fs-flow-selection.v1"
        and all(
            type(doc[k]) is str and doc[k] for k in ("source", "revision", "function")
        ),
        "invalid selection",
    )
    for key in ("sources", "sinks"):
        entries = doc[key]
        require(
            type(entries) is dict
            and len(entries) <= 64
            and all(
                type(k) is str
                and k
                and len(k.encode()) <= 256
                and (
                    type(v) is str
                    and v
                    and len(v.encode()) <= 4096
                    or key == "sinks"
                    and v is None
                )
                for k, v in entries.items()
            ),
            "invalid selection entries",
        )
        ids = [v for v in entries.values() if v is not None]
        require(len(ids) == len(set(ids)), "duplicate expression selection")
    require(doc["sources"], "at least one source required")
    return doc


def graph_function(data, source, function, *, expected_revision=None):
    require(len(data) <= review.MAX_GRAPH, "graph exceeds limit")
    graph = cap.decode(data)
    require(
        type(graph) is dict
        and graph.get("schema") == "semaprax.graph.v41"
        and graph.get("view") == {"kind": "module"}
        and type(graph.get("nodes")) is list
        and type(graph.get("revision")) is str
        and __import__("re").fullmatch(r"sha256:[0-9a-f]{64}", graph["revision"]),
        "unsupported graph",
    )
    require(
        expected_revision is None or expected_revision == graph["revision"],
        "stale source selection",
    )
    nodes = [
        n
        for n in graph["nodes"]
        if type(n) is dict and n.get("kind") == "function" and n.get("id") == function
    ]
    require(
        len(nodes) == 1 and nodes[0].get("persistent") is True,
        "unknown persistent function",
    )
    node = nodes[0]
    require(
        type(node.get("params")) is list and type(node.get("body")) is dict,
        "incomplete function projection",
    )
    require(
        node.get("requires_graph") == [] and node.get("ensures_graph") == [],
        "contracts outside admitted profile",
    )
    review.names(node, "calls")
    require(
        not any(
            type(n) is dict and n.get("id") == "core.bytes.len" for n in graph["nodes"]
        ),
        "builtin collision",
    )
    fs = graph.get("filesystem")
    require(
        type(fs) is dict
        and fs.get("schema") == "semaprax.filesystem.v1"
        and type(fs.get("calls")) is list,
        "missing filesystem facts",
    )
    # Traverse the declared call slice; expression traversal below independently
    # checks each declaration's direct calls and host sites against these facts.
    by_id = {}
    for item in graph["nodes"]:
        if type(item) is dict and type(item.get("id")) is str:
            by_id.setdefault(item["id"], []).append(item)
    reachable, pending = set(), [function]
    while pending:
        current = pending.pop()
        if current in reachable:
            continue
        reachable.add(current)
        require(len(reachable) <= MAX_WORK, "analysis limit")
        matches = by_id.get(current, [])
        require(
            len(matches) == 1 and matches[0].get("kind") == "function",
            "ambiguous helper",
        )
        pending.extend(
            name
            for name in review.names(matches[0], "calls")
            if name != "core.bytes.len"
        )
    facts = {}
    for row in fs["calls"]:
        require(
            type(row) is dict and type(row.get("function")) is str,
            "invalid filesystem fact",
        )
        if row["function"] not in reachable:
            continue
        op, expr, effect = (
            row.get("operation"),
            row.get("expression"),
            row.get("effect"),
        )
        require(
            op in (READ, WRITE)
            and type(expr) is str
            and expr
            and expr not in facts
            and effect == ("fs.read" if op == READ else "fs.write"),
            "invalid filesystem fact",
        )
        facts[expr] = (op, row["function"])
    return graph, node, facts


def merge(*values):
    out = {}
    for value in values:
        for key, path in value.items():
            if key not in out or (len(path), path) < (len(out[key]), out[key]):
                out[key] = path
    return out


def append(value, expression):
    return {key: path + (expression,) for key, path in value.items()}


def control_values(value):
    return merge(
        *({(source, "control_value"): path} for (source, _), path in value.items())
    )


class Analyzer:
    def __init__(self, selection, facts, graph):
        self.graph = graph
        self.nodes = {}
        for node in graph["nodes"]:
            if type(node) is dict and type(node.get("id")) is str:
                self.nodes.setdefault(node["id"], []).append(node)
        self.stack = []
        self.invocations = []
        self.call_sets = []
        self.site_sets = []
        self.selection = selection
        self.facts = facts
        self.selected = {v: k for k, v in selection["sources"].items()}
        self.sinks = {v: k for k, v in selection["sinks"].items() if v is not None}
        self.seen_sites = {}
        self.findings = []
        self.steps = 0
        self.path_steps = 0
        self.read_visits = 0
        self.finding_bytes = 0

    def emit(self, source, sink, kind, role, path, branch=None):
        if sink not in self.sinks:
            return
        label, source_calls = source
        row = dict(
            source=label,
            sink=self.sinks[sink],
            kind=kind,
            role=role,
            source_expression=self.selection["sources"][label],
            sink_expression=sink,
            witness=list(path),
            branch=branch,
        )
        if source_calls or self.invocations:
            row["source_calls"] = list(source_calls)
            row["sink_calls"] = list(self.invocations)
        self.finding_bytes += len(review.encode(row))
        require(self.finding_bytes <= review.MAX_REPORT, "finding size limit")
        self.findings.append(row)
        require(len(self.findings) <= 4096, "too many findings")

    def expression(self, node, env, control, depth=0):
        # A repeated helper now yields distinct invocation paths. Bound
        # accumulated path storage independently of expression count.
        result = self._expression(node, env, control, depth)
        self.path_steps += sum(
            1 + len(path) + len(source[1]) for (source, _), path in result.items()
        )
        require(self.path_steps <= MAX_PATH_STEPS, "dependency path limit")
        return result

    def _expression(self, node, env, control, depth):
        self.steps += 1
        require(self.steps <= MAX_WORK and depth <= MAX_DEPTH, "analysis limit")
        require(
            type(node) is dict
            and type(node.get("kind")) is str
            and type(node.get("id")) is str
            and node["id"],
            "invalid expression",
        )
        kind, ident = node["kind"], node["id"]
        if kind in ("int", "bool", "usize", "array_u8"):
            return {}
        if kind in ("place", "byte_view"):
            place = node.get("place")
            require(
                type(place) is dict
                and type(place.get("root")) is str
                and place.get("projections") == [],
                "unsupported place",
            )
            require(place["root"] in env, "unbound place")
            return append(env[place["root"]], ident)
        if kind == "block":
            require(
                type(node.get("statements")) is list and type(node.get("tail")) is dict,
                "invalid block",
            )
            local = dict(env)
            for stmt in node["statements"]:
                require(
                    type(stmt) is dict
                    and stmt.get("kind") == "let"
                    and type(stmt.get("binding")) is dict
                    and type(stmt["binding"].get("id")) is str,
                    "unsupported statement",
                )
                binding = stmt["binding"]["id"]
                require(binding and binding not in local, "duplicate binding")
                local[binding] = self.expression(
                    stmt.get("value"), local, control, depth + 1
                )
            return self.expression(node["tail"], local, control, depth + 1)
        if kind == "binary":
            op = node.get("op")
            require(
                op in ("==", "!=", "<", "<=", ">", ">=", "&&", "||"),
                "unsupported binary operation",
            )
            left = self.expression(node.get("left"), env, control, depth + 1)
            rhs_control = list(control)
            if op in ("&&", "||"):
                branch = "rhs_true" if op == "&&" else "rhs_false"
                rhs_control.extend(
                    (source, ident, branch, path)
                    for (source, _), path in sorted(control_values(left).items())
                )
            right = self.expression(node.get("right"), env, rhs_control, depth + 1)
            implicit = control_values(left) if op in ("&&", "||") else {}
            return append(merge(left, right, implicit), ident)
        if kind == "call":
            callee, args = node.get("callee"), node.get("args")
            require(type(callee) is str and type(args) is list, "unsupported call")
            self.call_sets[-1].add(callee)
            if callee == "core.bytes.len":
                require(len(args) == 1, "unsupported call")
                return append(self.expression(args[0], env, control, depth + 1), ident)
            # A call site identifies one invocation inside the current frame.
            # Its children can be expanded again from a different parent.
            require(ident not in self.site_sets[-1], "duplicate call expression")
            self.site_sets[-1].add(ident)
            matches = self.nodes.get(callee, [])
            require(
                len(matches) == 1 and matches[0].get("kind") == "function",
                "ambiguous helper",
            )
            helper = matches[0]
            scalar = ("bool", "i64", "usize", "u8")
            params = helper.get("params")
            require(
                helper.get("effects")
                in (
                    [],
                    ["fs.read"],
                    ["fs.write"],
                    ["fs.read", "fs.write"],
                    ["fs.write", "fs.read"],
                )
                and helper.get("requires_graph") == []
                and helper.get("ensures_graph") == []
                and helper.get("return_type_id") in scalar
                and type(params) is list
                and len(params) == len(args)
                and all(
                    type(p) is dict
                    and type(p.get("id")) is str
                    and p["id"]
                    and p.get("type_id") in scalar
                    and p.get("ownership_mode") == "value"
                    for p in params
                )
                and len({p["id"] for p in params}) == len(params),
                "unsupported helper",
            )
            require(
                all(
                    type(arg) is dict
                    and arg.get("type_id") == param["type_id"]
                    and arg.get("ownership_mode") == "value"
                    for arg, param in zip(args, params)
                )
                and type(helper.get("body")) is dict
                and helper["body"].get("type_id") == helper["return_type_id"]
                and helper["body"].get("ownership_mode") == "value"
                and node.get("type_id") == helper["return_type_id"]
                and node.get("ownership_mode") == "value",
                "helper type mismatch",
            )
            require(callee not in self.stack, "recursive helper")
            values = [
                append(self.expression(arg, env, control, depth + 1), ident)
                for arg in args
            ]
            self.stack.append(callee)
            # Charging starts after the caller has evaluated the arguments.
            # A read in an argument cannot validate the helper's declaration.
            reads_before = self.read_visits
            self.invocations.append(ident)
            self.call_sets.append(set())
            self.site_sets.append(set())
            result = self.expression(
                helper.get("body"),
                dict(zip((p["id"] for p in params), values)),
                [
                    (source, branch_id, branch, path + (ident,))
                    for source, branch_id, branch, path in control
                ],
                depth + 1,
            )
            require(
                self.call_sets.pop() == set(review.names(helper, "calls")),
                "direct call inventory mismatch",
            )
            self.site_sets.pop()
            require(
                (self.read_visits > reads_before) == ("fs.read" in helper["effects"]),
                "helper read effect mismatch",
            )
            self.invocations.pop()
            self.stack.pop()
            return append(result, ident)
        if kind == "if":
            condition = self.expression(node.get("condition"), env, control, depth + 1)
            branches = []
            for field in ("then", "else"):
                path_control = list(control)
                for (source, _), path in sorted(control_values(condition).items()):
                    path_control.append((source, ident, field, path))
                branches.append(
                    self.expression(node.get(field), dict(env), path_control, depth + 1)
                )
            implicit = control_values(condition)
            return append(merge(*branches, implicit), ident)
        if kind == "host_command_call":
            op, args = node.get("operation"), node.get("args")
            require(
                op in (READ, WRITE)
                and type(args) is list
                and len(args) == (3 if op == READ else 4),
                "unsupported host call",
            )
            require(ident not in self.site_sets[-1], "duplicate host expression")
            self.site_sets[-1].add(ident)
            effect = "fs.read" if op == READ else "fs.write"
            root_effects = self.nodes[self.stack[0]][0].get("effects")
            if root_effects is not None or (op == READ and self.invocations):
                require(
                    type(root_effects) is list and effect in root_effects,
                    "caller effect mismatch",
                )
            if len(self.stack) > 1:
                require(
                    all(
                        effect in self.nodes[name][0].get("effects", [])
                        for name in self.stack[1:]
                    ),
                    "helper effect mismatch",
                )
            require(
                self.facts.get(ident) == (op, self.stack[-1]),
                "filesystem expression facts mismatch",
            )
            require(
                ident not in self.seen_sites or self.seen_sites[ident] == op,
                "duplicate host expression",
            )
            self.seen_sites[ident] = op
            values = [self.expression(arg, env, control, depth + 1) for arg in args]
            if op == READ:
                self.read_visits += 1
                selected = (
                    {((self.selected[ident], tuple(self.invocations)), "data"): ()}
                    if ident in self.selected
                    else {}
                )
                via_path = control_values(merge(*values))
                return append(merge(selected, via_path), ident)
            for role, value in zip(ROLES, values, strict=True):
                for (source, kind), path in sorted(value.items()):
                    self.emit(source, ident, kind, role, path + (ident,))
            for source, branch_id, branch, path in control:
                self.emit(
                    source,
                    ident,
                    "control_site",
                    "execution",
                    path + (branch_id, ident),
                    branch,
                )
            status = control_values(merge(*values))
            return append(status, ident)
        raise ValueError("unsupported expression: " + kind)


def inspect(graph_bytes, source, binary, inventory_raw, *, deny_flow=None):
    selection = parse_inventory(inventory_raw)
    require(selection["source"] == review.digest(source), "stale source selection")
    graph, node, facts = graph_function(
        graph_bytes,
        source,
        selection["function"],
        expected_revision=selection["revision"],
    )
    if deny_flow is not None:
        require(selection["function"] == deny_flow, "policy function mismatch")
        # No caller-defined subset or null placeholders in policy mode. Compare
        # against live facts before evaluating even an apparently empty report.
        for key, op in (("sources", READ), ("sinks", WRITE)):
            selected = set(selection[key].values())
            actual = {expr for expr, (operation, _) in facts.items() if operation == op}
            require(selected == actual, "incomplete policy inventory")
    analyzer = Analyzer(selection, facts, graph)
    analyzer.stack.append(selection["function"])
    analyzer.call_sets.append(set())
    analyzer.site_sets.append(set())
    env = {}
    for param in node.get("params", []):
        require(
            type(param) is dict
            and type(param.get("id")) is str
            and param["id"] not in env,
            "invalid parameter",
        )
        env[param["id"]] = {}
    analyzer.expression(node.get("body"), env, [])
    require(
        analyzer.seen_sites == {key: value[0] for key, value in facts.items()},
        "filesystem expression facts mismatch",
    )
    require(
        analyzer.call_sets.pop() == set(review.names(node, "calls")),
        "direct call inventory mismatch",
    )
    require(
        all(analyzer.seen_sites.get(v) == READ for v in selection["sources"].values()),
        "unknown source expression",
    )
    require(
        all(
            v is None or analyzer.seen_sites.get(v) == WRITE
            for v in selection["sinks"].values()
        ),
        "unknown sink expression",
    )
    findings = sorted(
        analyzer.findings,
        key=lambda x: (
            x["source"],
            x["sink"],
            x["kind"],
            x["role"],
            x.get("source_calls", []),
            x.get("sink_calls", []),
            x["witness"],
            x["branch"] or "",
        ),
    )
    report = dict(
        schema="semaprax.fs-flow.v1",
        authority="none",
        compiler=binary,
        source=review.digest(source),
        graph=review.digest(graph_bytes),
        revision=graph["revision"],
        inventory=review.digest(inventory_raw),
        function=selection["function"],
        sources=selection["sources"],
        sinks=selection["sinks"],
        findings=findings,
        unselected_sinks=sum(
            op == WRITE and ident not in analyzer.sinks
            for ident, op in analyzer.seen_sites.items()
        ),
        nonclaims=[
            "structural_dependencies_in_admitted_fragment",
            "no_noninterference_or_safety_proof",
            "no_grant_or_enforcement",
        ],
    )

    if deny_flow is None:
        return report
    return dict(
        schema="semaprax.fs-flow-policy.v1",
        policy="deny-read-to-write",
        decision="deny" if findings else "no_witness",
        report=report,
    )


def snapshot(compiler, source, scratch):
    old = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        graph, binary = review.compile_snapshot(compiler, source)
        repeat, binary2 = review.compile_snapshot(compiler, source)
        require(graph == repeat and binary == binary2, "graph drift")
        return graph, binary
    finally:
        tempfile.tempdir = old


def generate(compiler, source_path, selection_path, scratch, *, deny_flow=None):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    source = review.read(source_path, review.MAX_SOURCE)
    inventory = review.read(selection_path, impact.MAX_INVENTORY)
    require(
        parse_inventory(inventory)["source"] == review.digest(source),
        "stale source selection",
    )
    graph, binary = snapshot(compiler, source, scratch)
    report = inspect(graph, source, binary, inventory, deny_flow=deny_flow)
    require(
        source == review.read(source_path, review.MAX_SOURCE)
        and inventory == review.read(selection_path, impact.MAX_INVENTORY)
        and regression.file_digest(compiler) == binary,
        "input drift",
    )
    wire = review.encode(report)
    require(len(wire) <= review.MAX_REPORT, "report too large")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "source", "selection", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--deny-flow", metavar="FUNCTION_ID")
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = generate(
            args.compiler,
            args.source,
            args.selection,
            args.scratch,
            deny_flow=args.deny_flow,
        )
        require(prior is None or prior == result, "stale receipt")
        denied = args.deny_flow is not None and cap.decode(result)["decision"] == "deny"
        sys.stdout.buffer.write(result)
        return int(denied)
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"filesystem flow refused: {error}", file=sys.stderr)
        return 2 if args.deny_flow is not None else 1


if __name__ == "__main__":
    raise SystemExit(main())
