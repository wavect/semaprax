"""Reproduce the three pinned Thera studies using the current editor."""

from types import SimpleNamespace

import scale


PRIOR = "sha256:978fd367d5d6a663589b27d962f439eca6379c6f6ee0d7dbcd9c04f1571f3525"
CHANGED = {
    f"scripts/editor_lsp/{name}.py"
    for name in ("server", "project", "project_session", "session")
}
ADDED = {"scripts/editor_lsp/project_contracts.py"}


def _archive(name, expected):
    raw = scale.read(scale.c.HERE / (name + ".json"), 1 << 20)
    scale.require(scale.c.digest(raw) == expected, f"{name} receipt drift")
    return scale.live.check.parse_json(raw.decode())


def replay(args):
    """Run the actual editor study and check every observation through scale."""
    prior = _archive("scale", PRIOR)
    discovery = _archive("discovery", prior["baseline"])
    workspace = _archive("workspace", discovery["baseline"])
    result = scale.run(
        SimpleNamespace(
            compiler=args.compiler,
            frontend=args.frontend,
            scratch=args.scratch,
            thera=args.thera,
            timings=False,
        )
    )
    tools = result["tools"]
    original = prior["tools"]["drivers"]
    current = tools["drivers"]
    scale.require(set(current) == set(original) | ADDED, "editor inventory drift")
    for path in original.keys() - CHANGED:
        scale.require(current[path] == original[path], f"driver drift at {path}")
    inner = scale.c.digest(scale.encode(workspace | {"tools": tools}))
    middle = scale.c.digest(scale.encode(discovery | {"tools": tools, "replay": inner}))
    expected = prior | {"tools": tools, "replay": middle}
    encoded = scale.encode(result)
    scale.require(
        encoded == scale.encode(expected), "tenth replay observations changed"
    )
    return {
        "schema": "semaprax.intent.history.v1",
        "tools": tools,
        "scale_digest": scale.c.digest(encoded),
    }
