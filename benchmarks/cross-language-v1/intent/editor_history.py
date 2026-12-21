"""Verify the transition from Intent I to VI without rebasing any historical pins."""

import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
PIN = "sha256:9b34cea3b416d44a5f671e046d369448e6ddf1344f594b1d8eb1728d97259fb5"


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def archive():
    raw = (HERE / "editor.json").read_bytes()
    if digest(raw) != PIN:
        raise ValueError("editor evidence changed")
    return json.loads(raw)


def current_drivers(test, original):
    # The first archive is still checked byte for byte by both callers.
    # Only these two default editor modules gained the host switch.
    new = archive()
    drivers = new["history"]["tools"]["drivers"]
    test.assertEqual(set(drivers), set(original))
    test.assertEqual(
        {name for name in drivers if drivers[name] != original[name]},
        {"scripts/editor_lsp/session.py", "scripts/editor_lsp/server.py"},
    )
    extras = new["tools"]["drivers"]
    production = {
        str(p.relative_to(HERE.parents[2]))
        for p in (HERE.parents[2] / "scripts/editor_lsp/lint_support").rglob("*.py")
    }
    test.assertEqual(
        production,
        {
            name
            for name in extras
            if name.startswith("scripts/editor_lsp/lint_support/")
        },
    )
    for path in production:
        test.assertEqual(
            "sha256:" + extras[path], digest((HERE.parents[2] / path).read_bytes())
        )
    return drivers
