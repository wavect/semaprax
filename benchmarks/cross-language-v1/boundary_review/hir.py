"""Index one compiler-emitted Graph document and derive call edges and operations.

Every fact here is read from the exact Graph bytes the compiler emitted. Nothing
is sorted that the compiler emits in canonical runtime order: expression walks
follow emitted (left-to-right) order and cleanup plans are carried verbatim.
"""
from __future__ import annotations

from collections import deque

from .core import digest_of, expect_keys, require, sha256

MAX_NODES = 65_536
MAX_PATH = 1024
# The fields read here have the same place and meaning in all of these: a later
# version only appends members and changes the nonclaims.
PROJECT_GRAPH_SCHEMAS = tuple(f"semaprax.project-semantic-graph.v{n}" for n in range(1, 9))
_EXPRESSION_ROOTS = ("requires_graph", "body", "ensures_graph")


class ProjectGraph:
    """The Project semantic graph: declarations and cross-file call edges only.

    It carries no bodies, effects, operations or cleanup plans, so callers must
    report those facts as not projected rather than infer them.
    """

    def __init__(self, document: dict, data: bytes) -> None:
        expect_keys(document, ("schema", "project_revision", "declarations", "edges"),
                    "project_graph")
        require(document["schema"] in PROJECT_GRAPH_SCHEMAS,
                "unknown_project_graph_schema", str(document["schema"]))
        self.schema = document["schema"]
        self.revision = document["project_revision"]
        self.digest = sha256(data)
        self.bytes = len(data)
        self.declarations = {d["id"]: d for d in document["declarations"]}
        self.edges = document["edges"]

    @property
    def identity(self) -> dict:
        return {"schema": self.schema, "revision": self.revision,
                "digest": self.digest, "bytes": self.bytes}

    def reachable_functions(self, entry: str) -> list[list[str]]:
        require(self.declarations.get(entry, {}).get("kind") == "function",
                "missing_link", f"function {entry}")
        parents: dict[str, str | None] = {entry: None}
        queue = deque([entry])
        while queue:
            caller = queue.popleft()
            for edge in self.edges:
                if edge["caller"] == caller and edge["target"] not in parents:
                    parents[edge["target"]] = caller
                    queue.append(edge["target"])
        return [Graph.path_to(parents, fid) for fid in parents]


class Graph:
    def __init__(self, document: dict, data: bytes) -> None:
        expect_keys(document, ("schema", "revision", "nodes"), "graph")
        nodes = document["nodes"]
        require(isinstance(nodes, list) and len(nodes) <= MAX_NODES, "graph_nodes_invalid")
        self.schema = document["schema"]
        self.revision = document["revision"]
        self.digest = sha256(data)
        self.bytes = len(data)
        self.module = document.get("module")
        self.permits = list(document.get("permits") or [])
        self.transcript = document.get("bounded_stdout_transcript")
        self.nodes: dict[str, dict] = {}
        for node in nodes:
            expect_keys(node, ("id", "kind"), "graph.node")
            require(node["id"] not in self.nodes, "duplicate_graph_node", node["id"])
            self.nodes[node["id"]] = node
        self.functions = {k: v for k, v in self.nodes.items() if v["kind"] == "function"}
        self.imports = {k: v for k, v in self.nodes.items() if v["kind"] == "import"}

    @property
    def identity(self) -> dict:
        return {"schema": self.schema, "revision": self.revision,
                "digest": self.digest, "bytes": self.bytes}

    def function(self, fid: str) -> dict:
        node = self.functions.get(fid)
        require(node is not None, "missing_link", f"function {fid}")
        return node  # type: ignore[return-value]

    def classify_callee(self, callee: str) -> str:
        if callee in self.functions:
            return "call"
        if callee in self.imports:
            return "foreign" if self.imports[callee].get("native_rust") else "import"
        if callee.startswith("core.host."):
            return "host"
        if callee.startswith("core."):
            return "intrinsic"
        return "unresolved"

    def operations(self, fid: str) -> list[dict]:
        """Every call-like site of one function, in emitted left-to-right order."""
        node = self.function(fid)
        out: list[dict] = []

        def visit(value: object) -> None:
            if isinstance(value, list):
                for item in value:
                    visit(item)
                return
            if not isinstance(value, dict):
                return
            kind = value.get("kind")
            site = value.get("id")
            if kind == "call":
                callee = value["callee"]
                out.append({"op": self.classify_callee(callee), "target": callee, "site": site})
            elif kind == "call_instance":
                instance = value["instance"]
                op = "call" if instance in self.functions else "unresolved"
                out.append({"op": op, "target": instance, "site": site})
            elif kind == "native_rust_import_call":
                target = value["import"]
                op = "foreign" if target in self.imports else "unresolved"
                out.append({"op": op, "target": target, "site": site})
            elif kind == "host_command_call":
                out.append({"op": "host", "target": value["operation"], "site": site})
            for key, child in value.items():
                if key not in ("id", "type_id", "ownership_mode"):
                    visit(child)

        for root in _EXPRESSION_ROOTS:
            visit(node.get(root))
        return out

    def reachable(self, entry: str) -> dict:
        """Breadth-first shortest call paths from ``entry`` to every operation."""
        self.function(entry)
        parents: dict[str, str | None] = {entry: None}
        queue = deque([entry])
        found: dict[tuple[str, str], dict] = {}
        unresolved: list[dict] = []
        while queue:
            fid = queue.popleft()
            path = self.path_to(parents, fid)
            require(len(path) <= MAX_PATH, "call_path_too_long", fid)
            for op in self.operations(fid):
                if op["op"] == "call":
                    if op["target"] not in parents:
                        parents[op["target"]] = fid
                        queue.append(op["target"])
                    continue
                record = {"op": op["op"], "target": op["target"],
                          "path": path + [op["target"]], "site": op["site"]}
                if op["op"] == "unresolved":
                    unresolved.append(record)
                key = (op["op"], op["target"])
                if key not in found:
                    found[key] = record
        return {"functions": list(parents), "operations": list(found.values()),
                "unresolved": unresolved}

    @staticmethod
    def path_to(parents: dict[str, str | None], fid: str) -> list[str]:
        path = []
        cursor: str | None = fid
        while cursor is not None:
            path.append(cursor)
            cursor = parents[cursor]
        return list(reversed(path))

    def cycle_from(self, entry: str) -> list[str] | None:
        """Return one actual closed call chain reachable from ``entry``, if any."""
        state: dict[str, int] = {}
        stack: list[str] = []

        def dfs(fid: str) -> list[str] | None:
            state[fid] = 1
            stack.append(fid)
            for op in self.operations(fid):
                if op["op"] != "call":
                    continue
                callee = op["target"]
                if state.get(callee) == 1:
                    return stack[stack.index(callee):] + [callee]
                if callee not in state:
                    found = dfs(callee)
                    if found:
                        return found
            stack.pop()
            state[fid] = 2
            return None

        return dfs(entry)

    def failure_facts(self, fid: str) -> dict:
        """First-failure sources, cleanup obligations and publication exits, verbatim."""
        plan = self.function(fid).get("cleanup")
        require(isinstance(plan, dict), "missing_cleanup_plan", fid)
        sources = [{"lane": s["id"]["lane"], "producer": s["producer"].get("kind"),
                    "callee": s["producer"].get("callee"), "expression": s["id"]["expression"]}
                   for s in plan.get("status_sources", [])]
        exits = plan.get("exits", [])
        finalize = [{"exit": e["id"], "finalize_in_order": e.get("finalize_in_order", [])}
                    for e in exits]
        publication = [e["continuation"]["kind"] for e in exits]
        return {
            "cleanup_schema": plan.get("schema"),
            "status_sources": sources,
            "cleanup_obligations": {"slots": plan.get("slots", []), "exits": finalize,
                                    "digest": digest_of({"slots": plan.get("slots", []),
                                                         "exits": finalize})},
            "publication": {"commit_result_exits": publication.count("commit_result"),
                            "return_failure_exits": publication.count("return_failure")},
        }
