"""Admit bounded object schemas and emit a single decoded-key scan per rule."""

from admission import expect, pointer


def tracked_names(node):
    """Names whose presence can affect a post-scan rule."""
    names = set(node.get("required", []))
    names.update(node.get("dependentSchemas", {}))
    for trigger, targets in node.get("dependentRequired", {}).items():
        names.add(trigger)
        names.update(targets)
    return names


def check_object(node, path, add):
    def name(key, loc):
        expect(type(key) is str and len(key.encode()) <= 64, "name", loc)

    def names(keys, keyword, loc):
        expect(type(keys) is list and len(keys) <= 16, keyword, loc)
        for index, key in enumerate(keys):
            name(key, pointer(loc, index))
        expect(len(set(keys)) == len(keys), keyword, loc)

    def mapping(keyword):
        values = node.get(keyword, {})
        loc = pointer(path, keyword)
        expect(type(values) is dict and len(values) <= 16, keyword, loc)
        return values

    properties = mapping("properties")
    names(node.get("required", []), "required", pointer(path, "required"))
    expect(
        type(node.get("additionalProperties", True)) is bool,
        "additional",
        pointer(path, "additionalProperties"),
    )
    for trigger, targets in sorted(mapping("dependentRequired").items()):
        loc = pointer(pointer(path, "dependentRequired"), trigger)
        name(trigger, loc)
        names(targets, "dependentRequired", loc)

    schemas = mapping("dependentSchemas")
    for keyword, children in (
        ("properties", properties),
        ("dependentSchemas", schemas),
    ):
        for key, child in sorted(children.items()):
            loc = pointer(pointer(path, keyword), key)
            name(key, loc)
            add(loc, child)
    expect(len(set(properties) | tracked_names(node)) <= 32, "object-names", path)


def assign(test, code):
    return f"err = if err == 0 && ({test}) {{ {code} }} else {{ err }};"


def emit_object(gen, node, path):
    properties = node.get("properties", {})
    tracked = tracked_names(node)
    names = sorted(set(properties) | tracked)
    seen = {key: f"seen{i}" for i, key in enumerate(names) if key in tracked}
    yield "let mut size = 0usize;"
    for i, key in enumerate(names):
        # Encode user keys only as byte literals, including the empty name.
        literal = ", ".join(f"{n}u8" for n in key.encode()) or "0u8; 0"
        yield f"let key{i} = [{literal}];"
        yield f"let view{i} = array_as_slice(key{i});"
        if key in tracked:
            yield f"let mut {seen[key]} = false;"
    yield f"let mut cursor = {gen.use('first_member')}(input, pos);"
    yield "while cursor < byte_len(input) && err == 0 {"
    yield "size = size + 1usize;"
    if len(names) > 1:
        gen.use("emit_at", "std.data.json.query")
        # A closing quote signals the empty name. An escaped quote instead
        # starts with a backslash and must compare as a decoded byte of 34.
        yield "let prefix = match byte_get(input, cursor + 1usize) { Option::Some { value: byte } => if byte == 34u8 { -1 } else { emit_at(input, cursor + 1usize, 0usize) }, Option::None {} => -1, };"
    for i, key in enumerate(names):
        first = key.encode()[0] if key else -1
        guard = f"prefix == {first} && " if len(names) > 1 else ""
        yield f"let hit{i} = {guard}{gen.use('key_eq')}(input, cursor, view{i});"
        if key in tracked:
            yield f"{seen[key]} = {seen[key]} || hit{i};"
        if key in properties:
            value = gen.use("member_value") + "(input, cursor)"
            child = pointer(pointer(path, "properties"), key)
            yield assign(f"hit{i}", gen.call(child, value))
    if not node.get("additionalProperties", True):
        # Presence checks do not declare a property.
        unknown = " && ".join(
            f"!hit{i}" for i, key in enumerate(names) if key in properties
        )
        yield assign(
            unknown or "true",
            gen.error("additionalProperties", pointer(path, "additionalProperties")),
        )
    yield f"cursor = {gen.use('next_member')}(input, cursor, 32usize);"
    yield "cursor < byte_len(input) && err == 0\n}"

    for i, key in enumerate(node.get("required", [])):
        yield assign(
            f"!{seen[key]}",
            gen.error("required", pointer(pointer(path, "required"), i)),
        )
    yield from gen.count(node, path, "Properties")
    for trigger, targets in sorted(node.get("dependentRequired", {}).items()):
        loc = pointer(pointer(path, "dependentRequired"), trigger)
        for i, key in enumerate(targets):
            yield assign(
                f"{seen[trigger]} && !{seen[key]}",
                gen.error("dependentRequired", pointer(loc, i)),
            )
    for trigger in sorted(node.get("dependentSchemas", {})):
        # Evaluate the child on the original object, preserving its own error.
        child = pointer(pointer(path, "dependentSchemas"), trigger)
        yield assign(seen[trigger], gen.call(child, "pos"))
