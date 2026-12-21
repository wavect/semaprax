"""Resolve a deliberately bounded, entirely bundled set of schema resources."""

import re
from urllib.parse import urljoin, urlsplit

from admission import expect, local_pointer, pointer

_NAME = re.compile(r"[A-Za-z][A-Za-z0-9._-]*\Z")
_SIBLING = re.compile(r"\./[A-Za-z0-9_-][A-Za-z0-9._-]*\Z")


def resolve(schema):
    nodes = schema.nodes
    root = nodes[""]
    root_id = root.get("$id") if isinstance(root, dict) else None
    if isinstance(root, dict) and "$id" in root:
        loc = "/$id"
        expect(
            type(root_id) is str
            and re.fullmatch(
                r"https://[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?/[A-Za-z0-9._~/-]+", root_id
            )
            is not None,
            "resource-id",
            loc,
        )
        try:
            parts = urlsplit(root_id)
            hostname = parts.hostname
        except ValueError:
            expect(False, "resource-id", loc)
        expect(
            parts.scheme == "https"
            and bool(hostname)
            and not parts.username
            and not parts.password
            and not parts.query
            and not parts.fragment
            and parts.netloc == hostname
            and all(
                re.fullmatch(r"[a-z0-9](?:[a-z0-9-]*[a-z0-9])?", label)
                for label in hostname.split(".")
            )
            and bool(parts.path)
            and re.fullmatch(r"/[A-Za-z0-9._~/-]+", parts.path) is not None
            and all(part not in (".", "..") for part in parts.path.split("/")),
            "resource-id",
            loc,
        )

    resources = {"": root_id}
    by_uri = {root_id: ""} if root_id is not None else {}
    for path, node in nodes.items():
        if path == "" or not isinstance(node, dict) or "$id" not in node:
            continue
        loc = pointer(path, "$id")
        value = node["$id"]
        expect(
            root_id is not None
            and path.startswith("/$defs/")
            and "/" not in path[len("/$defs/") :]
            and type(value) is str
            and _SIBLING.fullmatch(value) is not None,
            "resource-id",
            loc,
        )
        uri = urljoin(root_id, value)
        expect(uri not in by_uri, "resource-id", loc)
        resources[path] = uri
        by_uri[uri] = path

    def owner(path):
        return max(
            (p for p in resources if not p or path == p or path.startswith(p + "/")),
            key=len,
        )

    anchors = {}
    for path, node in nodes.items():
        if not isinstance(node, dict) or "$dynamicAnchor" not in node:
            continue
        name = node["$dynamicAnchor"]
        loc = pointer(path, "$dynamicAnchor")
        expect(type(name) is str and _NAME.fullmatch(name) is not None, "anchor", loc)
        key = (owner(path), name)
        expect(key not in anchors, "duplicate-anchor", loc)
        anchors[key] = path

    overridden = set()
    for path, node in nodes.items():
        if not isinstance(node, dict):
            continue
        expect(not ("$ref" in node and "$dynamicRef" in node), "reference", path)
        keyword = "$dynamicRef" if "$dynamicRef" in node else "$ref"
        if keyword not in node:
            continue
        loc = pointer(path, keyword)
        ref = node[keyword]
        resource = owner(path)
        expect(type(ref) is str, "local-reference", loc)
        if keyword == "$dynamicRef":
            expect(
                ref.startswith("#") and _NAME.fullmatch(ref[1:]) is not None,
                "local-reference",
                loc,
            )
            name = ref[1:]
            expect((resource, name) in anchors, "missing-reference", loc)
            target = anchors.get(("", name), anchors[(resource, name)])
            if resource and owner(target) == "":
                overridden.add(target)
        else:
            if ref.startswith("#"):
                base, fragment = resource, ref
            else:
                uri, sep, suffix = ref.partition("#")
                expect(
                    root_id is not None
                    and (_SIBLING.fullmatch(uri) is not None or uri in by_uri),
                    "local-reference",
                    loc,
                )
                base_uri = resources[resource]
                resolved = urljoin(base_uri, uri)
                expect(resolved in by_uri, "missing-reference", loc)
                base = by_uri[resolved]
                expect(base == resource or resource == "", "resource-scope", loc)
                fragment = "#" + suffix if sep else "#"
            target = base + local_pointer(fragment, loc)
            expect(target in nodes, "missing-reference", loc)
            expect(owner(target) == base, "resource-scope", loc)
        schema.refs[path] = target
        schema.edges[path].append(target)

    # A root override executes in the inner resource's dynamic context.
    # Entering any resource from there would require context-sensitive
    # specialization, which this static resolver deliberately does not do.
    for start in overridden:
        pending, seen = [start], set()
        while pending:
            current = pending.pop()
            if current in seen:
                continue
            seen.add(current)
            target = schema.refs.get(current)
            expect(target is None or owner(target) == "", "resource-scope", current)
            pending.extend(schema.edges[current])
