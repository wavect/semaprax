"""Synthetic workload matching the counts in sunholo-data/ailang#1888."""

from collections import Counter

TARGET = {
    "type": 193,
    "required": 57,
    "properties": 48,
    "$ref": 40,
    "enum": 35,
    "items": 34,
    "additionalProperties": 33,
    "minLength": 19,
    "pattern": 17,
    "if": 12,
    "then": 12,
    "const": 11,
    "minItems": 8,
    "minimum": 8,
    "allOf": 6,
    "exclusiveMinimum": 3,
    "anyOf": 2,
    "not": 2,
    "maxLength": 2,
    "dependentRequired": 1,
    "oneOf": 1,
    "maximum": 1,
}


def histogram(node):
    counts = Counter()
    if isinstance(node, dict):
        for key, child in node.items():
            if key in TARGET:
                counts[key] += 1
            if key in ("properties", "$defs", "dependentRequired"):
                for value in child.values():
                    counts.update(histogram(value))
            else:
                counts.update(histogram(child))
    elif isinstance(node, list):
        for child in node:
            counts.update(histogram(child))
    return counts


def envelope():
    objects = []
    for i in range(48):
        ident = {"type": "string"}
        props = {"id": ident}
        obj = {"type": "object", "properties": props}
        objects.append(obj)
        if i < 40:
            ident["$ref"] = "#/$defs/name"
        if i < 35:
            ident["enum"] = ["ok", "go"]
        if i < 19:
            ident["minLength"] = 2
        if i < 17:
            ident["pattern"] = "^[a-z]+$"
        if i < 2:
            ident["maxLength"] = 2
        if i < 34:
            item = {"type": "integer"}
            props["values"] = {"type": "array", "items": item}
            if i < 8:
                props["values"]["minItems"] = 1
                item["minimum"] = 0
            elif i < 11:
                item["exclusiveMinimum"] = -1
            if i == 0:
                item["maximum"] = 10
        if i < 28:
            props["tag"] = {"type": "string"}
            if i < 10:
                props["tag"]["const"] = "X"
        if i < 12:
            obj.update({"if": {"required": ["values"]}, "then": {"required": ["id"]}})
        if i >= 15:
            obj["required"] = ["id"]
        if i < 33:
            obj["additionalProperties"] = False if i else {"const": "ok"}
        if i < 6:
            ident["allOf"] = [{"enum": ident.pop("enum")}]
    root = objects[0]
    root["$defs"] = {"name": {"type": "string"}}
    root["dependentRequired"] = {"tag": ["id"]}
    for i in range(2):
        objects[i]["properties"]["tag"]["anyOf"] = [{"not": True}, True]
    root["oneOf"] = [True, False]
    for i in range(1, 48):
        parent = 0 if i <= 6 else 1 + (i - 7) // 7
        objects[parent]["properties"][f"g{i}"] = objects[i]
    if histogram(root) != TARGET:
        raise AssertionError(histogram(root))
    return root
