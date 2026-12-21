"""Admit array subschemas and lower positional and match-count checks."""

from admission import expect, pointer


def check_array(node, path, add):
    if "prefixItems" in node:
        prefix = node["prefixItems"]
        loc = pointer(path, "prefixItems")
        expect(type(prefix) is list and 1 <= len(prefix) <= 8, "prefixItems", loc)
        for i, child in enumerate(prefix):
            add(pointer(loc, i), child)
    for key in ("items", "contains"):
        if key in node:
            add(pointer(path, key), node[key])
    # Numeric bounds use the same admission checks as minItems and maxItems.
    for key in ("minContains", "maxContains"):
        if key in node:
            expect("contains" in node, "contains-required", pointer(path, key))


def emit_array(gen, node, path):
    prefix = node.get("prefixItems", ())
    count = (
        not gen.schema.extended or prefix or "minItems" in node or "maxItems" in node
    )
    if count:
        yield "let mut size = 0usize;"
    if "contains" in node:
        yield "let mut hits = 0usize;"
    yield f"let mut cursor = {gen.use('first_element')}(input, pos);"
    yield f"while cursor < byte_len(input) && {gen.active} {{"
    if count:
        yield "size = size + 1usize;"

    # Size counts the current element. Short arrays never visit absent positions.
    for i in range(len(prefix)):
        call = gen.call(pointer(pointer(path, "prefixItems"), i), "cursor")
        yield f"err = if size == {i + 1}usize {{ {call} }} else {{ err }};"
    if "items" in node:
        call = gen.call(pointer(path, "items"), "cursor")
        if prefix:
            call = f"if size > {len(prefix)}usize {{ {call} }} else {{ err }}"
        yield f"err = {call};"

    # An unsuccessful contains predicate is a nonmatch, not a child error.
    if "contains" in node:
        call = gen.predicate(pointer(path, "contains"), "cursor")
        yield f"hits = if {gen.active} && {call} == 0 {{ hits + 1usize }} else {{ hits }};"
    yield f"cursor = {gen.use('next_element')}(input, cursor, 32usize);"
    yield f"cursor < byte_len(input) && {gen.active}\n}}"
    yield from gen.count(node, path, "Items")
    if "contains" in node:
        key = "minContains" if "minContains" in node else "contains"
        low = node.get("minContains", 1)
        code = gen.error(key, pointer(path, key))
        yield f"err = if {gen.active} && hits < {low}usize {{ {code} }} else {{ err }};"
        if "maxContains" in node:
            high = node["maxContains"]
            code = gen.error("maxContains", pointer(path, "maxContains"))
            yield f"err = if {gen.active} && hits > {high}usize {{ {code} }} else {{ err }};"
