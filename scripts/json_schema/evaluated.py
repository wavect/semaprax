"""Property annotations from successful, flat alternatives in the v2 profile."""

from admission import GROUPS, expect, pointer
from objects import assign


def check_coverage(node, path):
    loc = pointer(path, "unevaluatedProperties")
    opaque = {"if", "$ref", "dependentSchemas"}
    expect(
        node["unevaluatedProperties"] is False and not opaque.intersection(node),
        "coverage",
        loc,
    )
    nested = opaque | set(GROUPS) | {"unevaluatedProperties"}
    for keyword in GROUPS:
        for branch in node.get(keyword, []):
            expect(
                type(branch) is bool or not nested.intersection(branch), "coverage", loc
            )


def emit_coverage(gen, node, path):
    code = gen.error("unevaluatedProperties", pointer(path, "unevaluatedProperties"))
    sources = [("true", node)]
    for keyword in GROUPS:
        for i, branch in enumerate(node.get(keyword, [])):
            if isinstance(branch, dict):
                sources.append((f"result_{keyword}{i} == 0", branch))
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
