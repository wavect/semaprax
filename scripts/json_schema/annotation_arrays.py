"""Lower successful array annotations to an unevaluated-items scan."""

from admission import pointer
from objects import assign


def emit_items(gen, node, path, sources):
    """Apply this node's fallback to elements uncovered by successful sources.

    Sources include the current node first and successful same-instance subschemas
    thereafter. Conditions must be safe to evaluate after the branch gates.
    """
    if node.get("unevaluatedItems") is True:
        return
    covered = []
    for index, (success, source, source_path) in enumerate(sources):
        if not isinstance(source, dict):
            continue
        # A successful inner fallback covers every remaining element. The
        # current fallback must not count itself as an existing annotation.
        if "items" in source or (index != 0 and "unevaluatedItems" in source):
            covered.append(f"({success})")
            continue
        prefix = len(source.get("prefixItems", ()))
        tests = []
        if prefix:
            tests.append(f"item_index < {prefix}usize")
        if "contains" in source:
            call = gen.call(pointer(source_path, "contains"), "cursor")
            tests.append(f"{call} == 0")
        if tests:
            covered.append(f"({success} && ({' || '.join(tests)}))")
    fallback = gen.call(pointer(path, "unevaluatedItems"), "cursor")
    yield "err = if err == 0 && tag == 2 {"
    yield "let mut item_index = 0usize;"
    yield f"let mut cursor = {gen.use('first_element')}(input, pos);"
    yield "while cursor < byte_len(input) && err == 0 {"
    yield assign("!(" + (" || ".join(covered) or "false") + ")", fallback)
    yield "item_index = item_index + 1usize;"
    yield f"cursor = {gen.use('next_element')}(input, cursor, 32usize);"
    yield "cursor < byte_len(input) && err == 0\n}"
    yield "err } else { err };"
