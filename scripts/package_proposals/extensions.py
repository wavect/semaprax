"""Select pure functions of direct locked packages and render their registry.

The compiler owns lock verification, linking and type checking. This module
parses the explicit selection, checks each function against the inspected
package interface and renders canonical source. Refusals are `ValueError`
without local paths or compiler output.
"""

from __future__ import annotations

import json
from pathlib import Path
import re

SCHEMA = "semaprax.extensions.v1"
INSPECT_SCHEMA = "semaprax.package-inspect.v1"
MAX_HOOKS = 16
MAX_NAME_BYTES = 128
MAX_SELECTION_BYTES = 32 * 1024
MAX_INSPECT_BYTES = 1_048_576
I64_MIN, I64_MAX = -(2**63), 2**63 - 1

_FIELDS = ("slot", "package", "version", "id", "config")
_NAME = re.compile(r"[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)*")
_VERSION = re.compile(r"(0|[1-9][0-9]{0,9})(\.(0|[1-9][0-9]{0,9})){2}")
_DIGEST = re.compile(r"sha256:[0-9a-f]{64}")
_IDENT = r"[A-Za-z_][A-Za-z0-9_]*"
_HEADER = re.compile(rf"fn {_IDENT}\({_IDENT}: i64, {_IDENT}: i64\) -> i64")


def _require(condition: object, message: str) -> None:
    if not condition:
        raise ValueError(message)


def _unique(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result = dict(pairs)
    _require(len(result) == len(pairs), "duplicate JSON key")
    return result


def _json(raw: bytes, subject: str) -> dict:
    try:
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique)
    except (ValueError, RecursionError):
        raise ValueError(f"{subject} is not valid unique-key JSON") from None
    _require(isinstance(value, dict), f"{subject} is not a JSON object")
    return value


def _matches(pattern: re.Pattern[str], value: object) -> bool:
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def _is_name(value: object) -> bool:
    return _matches(_NAME, value) and len(value) <= MAX_NAME_BYTES


def _check_hooks(hooks: list[dict]) -> None:
    """Check every value that can reach generated source or a command line."""
    _require(len(hooks) <= MAX_HOOKS, "too many extension hooks")
    previous = 0
    seen: set[tuple[str, str]] = set()
    for hook in hooks:
        slot, package, version, stable_id, config = (hook[key] for key in _FIELDS)
        # type() rather than isinstance(): JSON true must not pass as 1.
        _require(
            type(slot) is int and 1 <= slot <= I64_MAX,
            "extension slot is not a positive i64",
        )
        _require(slot > previous, "extension slots are not strictly sorted")
        previous = slot
        _require(_is_name(package), "extension package name is invalid")
        _require(
            _matches(_VERSION, version)
            and all(int(part) <= 0xFFFFFFFF for part in version.split(".")),
            "extension version is invalid",
        )
        _require(_is_name(stable_id), "extension function id is invalid")
        _require(
            type(config) is int and I64_MIN <= config <= I64_MAX,
            "extension config is not an i64",
        )
        _require((package, stable_id) not in seen, "duplicate extension function")
        seen.add((package, stable_id))


def parse_selection(raw: bytes) -> list[dict]:
    """Return the hooks of one exact selection document, in slot order."""
    _require(len(raw) <= MAX_SELECTION_BYTES, "extension selection is too large")
    selection = _json(raw, "extension selection")
    _require(
        selection.keys() == {"schema", "hooks"}
        and selection["schema"] == SCHEMA
        and isinstance(selection["hooks"], list),
        "extension selection does not match its schema",
    )
    hooks = selection["hooks"]
    for hook in hooks:
        _require(
            isinstance(hook, dict) and hook.keys() == set(_FIELDS),
            "extension hook does not match its schema",
        )
    _check_hooks(hooks)
    return hooks


def render_registry(hooks: list[dict]) -> bytes:
    """Return the canonical `app.extensions` source. No hooks give the placeholder."""
    _check_hooks(hooks)
    uses = "".join(
        f'use function @id("{hook["id"]}") from {hook["package"]} as ext_{index};\n'
        for index, hook in enumerate(hooks)
    )
    # Only the matching branch runs. An unmatched slot returns its input.
    arms = "".join(
        f"{hook['slot']} => ext_{index}(value, {hook['config']}), "
        for index, hook in enumerate(hooks)
    )
    dispatch = f"match slot {{ {arms}_ => value, }}" if hooks else "value"
    registered = " || ".join(f"slot == {hook['slot']}" for hook in hooks) or "false"
    return f"""module app.extensions;
{uses}
@id("app.extensions.dispatch")
fn dispatch(slot: i64, value: i64) -> i64
{{
    {dispatch}
}}

@id("app.extensions.registered")
fn registered(slot: i64) -> bool
{{
    {registered}
}}
""".encode("ascii")


def _inspect(run, project: Path, name: str) -> dict:
    try:
        raw = run(
            *("package", "inspect", str(project), "--provider", name),
            *("--json", "--max-bytes", str(MAX_INSPECT_BYTES)),
        )
    except ValueError:
        raise ValueError("extension package inspection refused") from None
    report = _json(raw, "package inspection")
    _require(
        report["schema"] == INSPECT_SCHEMA
        and report["provider"] == name
        and _matches(_DIGEST, report["lock_digest"]),
        "package inspection returned a different report",
    )
    return report


def _only(rows: list[dict], key: str, value: str, message: str) -> dict:
    found = [row for row in rows if row[key] == value]
    _require(len(found) == 1, message)
    return found[0]


def _resolve(hook: dict, report: dict) -> dict:
    package = _only(
        report["packages"], "name", hook["package"], "extension package is not locked"
    )
    _require(package["direct"] is True, "extension package is not a direct dependency")
    _require(
        package["version"] == hook["version"],
        "extension version differs from the locked version",
    )
    _require(
        _matches(_DIGEST, package["subject_digest"]),
        "package inspection returned an invalid digest",
    )
    _require(package["capabilities"] == [], "extension package requires capabilities")
    export = _only(
        report["exports"], "id", hook["id"], "extension function is not exported"
    )
    _require(export["kind"] == "function", "extension export is not a function")
    _require(export["effects"] == [], "extension function has effects")
    _require(export["requires"] == [], "extension function has preconditions")
    # The compiler prints the identity, the header and then any contracts.
    signature = export["signature"]
    lines = signature.split("\n")
    _require(
        len(lines) >= 2
        and lines[0] == f'@id("{hook["id"]}")'
        and _HEADER.fullmatch(lines[1]),
        "extension function signature is not fn(i64, i64) -> i64",
    )
    return {
        **{key: hook[key] for key in _FIELDS},
        "sha256": package["subject_digest"],
        "signature": signature,
        "effects": export["effects"],
        "capabilities": package["capabilities"],
    }


def resolve_hooks(hooks: list[dict], project: Path, run) -> list[dict]:
    """Return the hooks with the locked facts a reviewer needs.

    `run` takes compiler arguments and returns stdout bytes. Each provider is
    inspected once, and every inspection must describe the same lock.
    """
    try:
        _check_hooks(hooks)
        names = sorted({hook["package"] for hook in hooks})
        reports = {name: _inspect(run, project, name) for name in names}
        _require(
            len({report["lock_digest"] for report in reports.values()}) <= 1,
            "project lock changed during inspection",
        )
        return [_resolve(hook, reports[hook["package"]]) for hook in hooks]
    except (AttributeError, IndexError, KeyError, TypeError):
        raise ValueError("malformed extension input or compiler report") from None
