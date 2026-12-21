"""Emit object fallback validation using successful annotation sources."""

from admission import pointer
from objects import assign


def emit_properties(gen, node, path, sources):
    """Apply this node's fallback to members uncovered by successful sources.

    Each source is (success condition, schema object, schema path). The caller
    supplies the current node first and gates every other source on success.
    """
    if node["unevaluatedProperties"] is True:
        return
    covered = []
    for success, source, source_path in sources:
        # A successful explicit fallback accounts for every member. The
        # current fallback must not count itself before it has run.
        if "additionalProperties" in source or (
            source_path != path and "unevaluatedProperties" in source
        ):
            covered.append(f"({success})")
            continue
        tests = [
            gen.literal(key, "cursor") for key in sorted(source.get("properties", {}))
        ]
        tests.extend(
            gen.pattern(text, "cursor")
            for text in sorted(source.get("patternProperties", {}))
        )
        if tests:
            covered.append(f"({success} && ({' || '.join(tests)}))")
    yield "err = if err == 0 && tag == 1 {"
    yield f"let mut cursor = {gen.use('first_member')}(input, pos);"
    yield "while cursor < byte_len(input) && err == 0 {"
    value = f"{gen.use('member_value')}(input, cursor)"
    fallback = gen.call(pointer(path, "unevaluatedProperties"), value)
    yield assign("!(" + (" || ".join(covered) or "false") + ")", fallback)
    yield f"cursor = {gen.use('next_member')}(input, cursor, 32usize);"
    yield "cursor < byte_len(input) && err == 0\n}"
    yield "err } else { err };"
