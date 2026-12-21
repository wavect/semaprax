"""Property annotations from successful, flat alternatives in the v2 profile."""

from admission import GROUPS, expect, pointer
from objects import assign


def check_coverage(node, path):
    loc = pointer(path, "unevaluatedProperties")
    opaque = {"if", "dependentSchemas"}
    expect(
        node["unevaluatedProperties"] is False
        and not opaque.intersection(node)
        and node.get("$ref") != "#",
        "coverage",
        loc,
    )
    nested = opaque | set(GROUPS) | {"unevaluatedProperties"}
    for keyword in GROUPS:
        for branch in node.get(keyword, []):
            expect(
                type(branch) is bool
                or (not nested.intersection(branch) and branch.get("$ref") != "#"),
                "coverage",
                loc,
            )


def reference_nodes(schema, path):
    """Follow an already cycle-checked chain, preserving each sibling schema."""
    while path in schema.refs:
        path = schema.refs[path]
        node = schema.nodes[path]
        if isinstance(node, dict):
            yield node


def check_reference_coverage(schema, node, path):
    loc = pointer(path, "unevaluatedProperties")
    opaque = {"if", "dependentSchemas", "unevaluatedProperties"} | set(GROUPS)
    paths = [path]
    for keyword in GROUPS:
        paths.extend(
            pointer(pointer(path, keyword), i)
            for i in range(len(node.get(keyword, [])))
        )
    for start in paths:
        for target in reference_nodes(schema, start):
            expect(not opaque.intersection(target), "coverage", loc)


def emit_coverage(gen, node, path):
    code = gen.error("unevaluatedProperties", pointer(path, "unevaluatedProperties"))
    sources = [("true", node)]
    # A failed direct reference has already returned from extended_body.
    sources.extend(("true", target) for target in reference_nodes(gen.schema, path))
    for keyword in GROUPS:
        for i, branch in enumerate(node.get(keyword, [])):
            if isinstance(branch, dict):
                success = f"result_{keyword}{i} == 0"
                sources.append((success, branch))
                branch_path = pointer(pointer(path, keyword), i)
                sources.extend(
                    (success, target)
                    for target in reference_nodes(gen.schema, branch_path)
                )
    covered = []
    yield "err = if err == 0 && tag == 1 {"
    for success, branch in sources:
        if "additionalProperties" in branch:
            # At a successful branch, properties + patterns + fallback
            # account for every member, including a false fallback.
            covered.append(success)
            continue
        tests = []
        for key in sorted(branch.get("properties", {})):
            tests.append(gen.literal(key, "cursor"))
        for text in sorted(branch.get("patternProperties", {})):
            tests.append(gen.pattern(text, "cursor"))
        if tests:
            covered.append(f"({success} && ({' || '.join(tests)}))")
    yield f"let mut cursor = {gen.use('first_member')}(input, pos);"
    yield "while cursor < byte_len(input) && err == 0 {"
    yield assign("!(" + (" || ".join(covered) or "false") + ")", code)
    yield f"cursor = {gen.use('next_member')}(input, cursor, 32usize);"
    yield "cursor < byte_len(input) && err == 0\n}"
    yield "err } else { err };"
