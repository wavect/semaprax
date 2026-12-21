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


def check_object(node, path, add, pattern=None):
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
    extra = node.get("additionalProperties", True)
    if type(extra) is not bool:
        loc = pointer(path, "additionalProperties")
        expect(pattern is not None and type(extra) is dict, "additional", loc)
        add(loc, extra)
    if pattern is not None:
        if "propertyNames" in node:
            add(pointer(path, "propertyNames"), node["propertyNames"])
        for text, child in sorted(mapping("patternProperties").items()):
            loc = pointer(pointer(path, "patternProperties"), text)
            pattern(text, loc)
            add(loc, child)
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
    count = (
        not gen.schema.extended or "minProperties" in node or "maxProperties" in node
    )
    if count:
        yield "let mut size = 0usize;"
    for i, key in enumerate(names):
        # Encode user keys only as byte literals, including the empty name.
        literal = ", ".join(f"{n}u8" for n in key.encode()) or "0u8; 0"
        if not gen.schema.extended:
            yield f"let key{i} = [{literal}];"
            yield f"let view{i} = array_as_slice(key{i});"
        if key in tracked:
            yield f"let mut {seen[key]} = false;"
    yield f"let mut cursor = {gen.use('first_member')}(input, pos);"
    yield f"while cursor < byte_len(input) && {gen.active} {{"
    if count:
        yield "size = size + 1usize;"
    if "propertyNames" in node:
        yield gen.assign("true", gen.call(pointer(path, "propertyNames"), "cursor"))
    dispatch = len(names) >= (5 if gen.schema.extended else 2)
    if dispatch:
        gen.use("emit_at", "std.data.json.query")
        # A closing quote signals the empty name. An escaped quote instead
        # starts with a backslash and must compare as a decoded byte of 34.
        yield "let prefix = match byte_get(input, cursor + 1usize) { Option::Some { value: byte } => if byte == 34u8 { -1 } else { emit_at(input, cursor + 1usize, 0usize) }, Option::None {} => -1, };"
    for i, key in enumerate(names):
        first = key.encode()[0] if key else -1
        guard = f"prefix == {first} && " if dispatch else ""
        test = (
            gen.literal(key, "cursor")
            if gen.schema.extended
            else f"{gen.use('key_eq')}(input, cursor, view{i})"
        )
        yield f"let hit{i} = {guard}{test};"
        if key in tracked:
            yield f"{seen[key]} = {seen[key]} || hit{i};"
        if key in properties:
            value = gen.use("member_value") + "(input, cursor)"
            child = pointer(pointer(path, "properties"), key)
            yield gen.assign(f"hit{i}", gen.call(child, value))
    uncovered = [f"!hit{i}" for i, key in enumerate(names) if key in properties]
    for i, text in enumerate(sorted(node.get("patternProperties", {}))):
        child = pointer(pointer(path, "patternProperties"), text)
        value = gen.use("member_value") + "(input, cursor)"
        match = gen.pattern(text, "cursor")
        yield f"let match{i} = {gen.active} && {match};"
        yield gen.assign(f"match{i}", gen.call(child, value))
        uncovered.append(f"!match{i}")
    extra = node.get("additionalProperties", True)
    if extra is not True:
        loc = pointer(path, "additionalProperties")
        fallback = (
            gen.error(
                "additionalProperties",
                loc,
                gen.use("member_value") + "(input, cursor)"
                if gen.diagnostics
                else "pos",
            )
            if extra is False
            else gen.call(loc, gen.use("member_value") + "(input, cursor)")
        )
        yield gen.assign(" && ".join(uncovered) or "true", fallback)
    yield f"cursor = {gen.use('next_member')}(input, cursor, 32usize);"
    yield f"cursor < byte_len(input) && {gen.active}\n}}"

    for i, key in enumerate(node.get("required", [])):
        yield gen.assign(
            f"!{seen[key]}",
            gen.error("required", pointer(pointer(path, "required"), i)),
        )
    yield from gen.count(node, path, "Properties")
    for trigger, targets in sorted(node.get("dependentRequired", {}).items()):
        loc = pointer(pointer(path, "dependentRequired"), trigger)
        for i, key in enumerate(targets):
            yield gen.assign(
                f"{seen[trigger]} && !{seen[key]}",
                gen.error("dependentRequired", pointer(loc, i)),
            )
    for trigger in sorted(node.get("dependentSchemas", {})):
        # Evaluate the child on the original object, preserving its own error.
        child = pointer(pointer(path, "dependentSchemas"), trigger)
        yield gen.assign(seen[trigger], gen.call(child, "pos"))
