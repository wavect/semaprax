"""One traversal for all bounded structured source and sink leaves."""

import linked_matrix as matrix
import linked_structures as structures
from linked_flow import require


def axes(doc, root, sink):
    return _axes(doc, root, sink, 16)


def _axes(doc, root, sink, source_limit):
    analysis = structures.Analysis(doc)
    fn = analysis.function(root)
    require(type(sink) is dict, "invalid sink")
    if sink == {"kind": "return"}:
        typ = fn["result"]
    else:
        require(
            set(sink) == {"kind", "function", "index"} and sink["kind"] == "argument",
            "invalid sink",
        )
        typ = structures.param(sink, analysis.function(sink["function"]))
    sources = []
    for index, name in enumerate(fn["param_types"]):
        for selector in matrix.leaves(analysis.types, name):
            sources.append({"index": index, **selector})
            require(len(sources) <= source_limit, "source limit")
    require(sources, "no source leaves")
    sinks = []
    for selector in matrix.leaves(analysis.types, typ):
        sinks.append({**sink, **selector})
        require(len(sinks) <= 64, "question limit")
    require(sinks, "no sink leaves")
    return sources, sinks


class Analysis(structures.Analysis):
    def configure(self, sinks):
        self.leaves = [
            self.selector(
                self.target_type,
                {
                    k: v
                    for k, v in sink.items()
                    if k not in ("kind", "function", "index")
                },
            )
            for sink in sinks
        ]
        self.rows = [dict(boundaries=0, findings=[]) for _ in sinks]
        self.output_size = 0

    def boundary(self, value, call, guard, site):
        for leaf, row in zip(self.leaves, self.rows, strict=True):
            self.charge(1 + len(leaf))
            self.leaf = leaf
            self.boundaries = row["boundaries"]
            self.findings = row["findings"]
            before = len(self.findings)
            super().boundary(value, call, guard, site)
            row["boundaries"] = self.boundaries
            for finding in self.findings[before:]:
                self.output_size += len(matrix.review.encode(finding)) + 1
                require(
                    self.output_size <= matrix.review.MAX_REPORT, "aggregate size limit"
                )


def sweep(doc, root, sink, require_visit=True):
    require(type(require_visit) is bool, "invalid visit requirement")
    sources, sinks = axes(doc, root, sink)
    return _partition(doc, root, sources, sinks, require_visit)


def _partition(doc, root, sources, sinks, require_visit):
    analysis = Analysis(doc)
    policy = dict(
        schema="semaprax.linked-policy.v2",
        root=root,
        sources=sources,
        sink={**sinks[0], "require_visit": False},
    )
    root_fn, args = analysis.prepare(policy)
    analysis.configure(sinks)
    result = analysis.enter(root_fn, args, structures.Value({}), 0)
    if analysis.sink == "return":
        analysis.boundary(result, None, None, None)
    require(
        not require_visit or all(row["boundaries"] for row in analysis.rows),
        "required sink was not visited",
    )
    used = {root_fn["id"]} | analysis.referenced | {c["target"] for c in analysis.calls}
    output = dict(
        sources=sources,
        sinks=sinks,
        rows=analysis.rows,
        calls=analysis.calls,
        referenced=sorted(analysis.referenced),
        modules={k: v for k, v in analysis.modules.items() if k in used},
        work=analysis.work,
        steps=analysis.steps,
        shape_work=analysis.shape_work,
    )
    require(
        len(matrix.review.encode(output)) <= matrix.review.MAX_REPORT,
        "aggregate size limit",
    )
    return output
