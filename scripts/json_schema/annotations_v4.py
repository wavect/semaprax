"""Bound and lower Draft 2020-12 annotations at one instance location."""

from admission import GROUPS, expect, pointer
from annotation_arrays import emit_items
from annotation_objects import emit_properties

MEMBERS = "unevaluatedProperties"
ELEMENTS = "unevaluatedItems"


def bounded_descent(body, child, parameter=""):
    """Unroll only the root rule. Recursive calls cannot own inline arrays."""
    # The scanner admits at most 32 containers. One further rule checks a
    # possible terminal scalar. Guard the unreachable overflow with code 2.
    # Only generated names appear in source, and the child has no siblings.
    for level in range(34):
        name = f"descent{level}" if level else "rule0"
        rule = (
            body.replace(f"{child}(input,", f"descent{level + 1}(input,")
            if level < 33
            else "2"
        )
        yield (
            f'@id("schema.generated.{name}")\n'
            f"fn {name}(input: borrow Slice<u8>, pos: usize{parameter}) -> i64\n{{\n{rule}\n}}"
        )


def children(schema, path, node):
    # Only applicators evaluated against the same instance can contribute.
    if path in schema.refs:
        yield "$ref", None, schema.refs[path]
    for group in GROUPS:
        for i in range(len(node.get(group, ()))):
            yield group, i, pointer(pointer(path, group), i)
    for keyword in ("if", "then", "else"):
        if keyword in node:
            yield keyword, None, pointer(path, keyword)
    for key in sorted(node.get("dependentSchemas", {})):
        yield "dependentSchemas", key, pointer(pointer(path, "dependentSchemas"), key)


def plan(schema, root):
    """Keep distinct occurrences of a shared target under different guards."""
    node = schema.nodes[root]
    if not isinstance(node, dict) or all(
        node.get(k, True) is True for k in (MEMBERS, ELEMENTS)
    ):
        return []
    steps = [(None, None, None, root)]
    # Bounded breadth-first traversal. Admission already rejected cycles.
    for i, (_, _, _, path) in enumerate(steps):
        for kind, key, target in children(schema, path, schema.nodes[path]):
            if isinstance(schema.nodes[target], dict):
                expect(len(steps) < 64, "annotation-sources", root)
                steps.append((i, kind, key, target))
    return steps


def replay_work(schema, root):
    # Count extra calls, including any replays inside them. Ordinary cost()
    # has already visited every child before asking for this node's plan.
    work = 0
    for parent, kind, _, path in plan(schema, root):
        node = schema.nodes[path]
        if parent and kind in ("anyOf", "oneOf"):
            work += schema.costs[path][0]
        if parent is not None and "if" in node:
            work += schema.costs[pointer(path, "if")][0]
        if "contains" in node and ELEMENTS in schema.nodes[root]:
            work += schema.costs[pointer(path, "contains")][0]
        work += len(node.get("dependentSchemas", {}))
    return work


def presence(gen, key, gate, number):
    """Scan only when a successful object schema needs a dependency."""
    cursor = f"probe{number}"
    found = f"present{number}"
    yield f"let {found} = if tag == 1 && {gate} {{"
    yield f"let mut {cursor} = {gen.use('first_member')}(input, pos);"
    yield "let mut matched = false;"
    test = f"{cursor} < byte_len(input) && !matched"
    yield f"while {test} {{"
    yield f"matched = {gen.literal(key, cursor)};"
    yield f"{cursor} = {gen.use('next_member')}(input, {cursor}, 32usize);"
    yield test + "\n}"
    yield "matched } else { false };"


def emit_annotations(gen, node, path):
    steps = plan(gen.schema, path)
    if not steps:
        return
    sources = []
    clean = "err == skip" if gen.diagnostics else "err == 0"
    yield f"err = if {clean} && (tag == 1 || tag == 2) {{"
    for i, (parent, kind, key, here) in enumerate(steps):
        branch = gen.schema.nodes[here]
        gate = "true" if parent is None else sources[parent][0]
        if kind in ("anyOf", "oneOf"):
            # Direct group results are already available from the assertion.
            result = f"result_{kind}{key}" if parent == 0 else gen.predicate(here)
            yield f"let active{i} = {gate} && {result} == 0;"
            gate = f"active{i}"
        elif kind in ("if", "then", "else"):
            guard = "condition" if parent == 0 else f"condition{parent}"
            if kind == "else":
                guard = "!" + guard
            yield f"let active{i} = {gate} && {guard};"
            gate = f"active{i}"
        elif kind == "dependentSchemas":
            yield from presence(gen, key, gate, i)
            gate = f"present{i}"
        # A successful parent implies success of each allOf child, its
        # reference target and the selected conditional/dependency schema.
        sources.append((gate, branch, here))
        if i and "if" in branch:
            test = gen.predicate(pointer(here, "if"))
            yield f"let condition{i} = {gate} && {test} == 0;"
    if MEMBERS in node:
        yield from emit_properties(gen, node, path, sources)
    if ELEMENTS in node:
        yield from emit_items(gen, node, path, sources)
    yield "err } else { err };"
