"""Prepare one isolated, tested update candidate for one locked consumer.

The compiler owns resolution, locking and staging. This module picks the update
root, replays the reviewed plan and checks the selected release and other locked roots.
A refusal after approval can leave `destination` behind for the caller to discard.
"""

import hashlib
import json
from pathlib import Path
import re

SCHEMA = "semaprax.package-proposal-candidate.v1"
MAX_INDEX_BYTES = 1_048_576
MAX_INSPECT_BYTES = 1_048_576
PIN = re.compile(r"sha256:[0-9a-f]{64}")
VERSION = re.compile(r"(0|[1-9][0-9]{0,9})(\.(0|[1-9][0-9]{0,9})){2}")


def _require(condition, message):
    if not condition:
        raise ValueError(message)


def _digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def _call(run, stage, *args):
    """Name the failed stage without repeating the compiler's diagnostics."""
    try:
        return run(*args)
    except ValueError:
        raise ValueError(f"{stage} refused") from None


def _json(run, stage, schemas, *args):
    raw = _call(run, stage, *args)
    try:
        value = json.loads(raw)
    except (ValueError, RecursionError):
        raise ValueError(f"{stage} returned invalid JSON") from None
    _require(
        isinstance(value, dict) and value.get("schema") in schemas,
        f"{stage} returned an unknown schema",
    )
    return value


def _version(text):
    _require(
        isinstance(text, str) and VERSION.fullmatch(text), "invalid package version"
    )
    return tuple(map(int, text.split(".")))


def _by_name(rows):
    result = {row["name"]: row for row in rows}
    _require(len(result) == len(rows), "duplicate package inventory row")
    return result


def _index(catalog, pin):
    with (catalog / "index.json").open("rb") as file:
        data = file.read(MAX_INDEX_BYTES + 1)
    _require(
        len(data) <= MAX_INDEX_BYTES and _digest(data) == pin,
        "catalog does not match the release pin",
    )
    return json.loads(data)["packages"]


def _offers(entries, root, version, release):
    """Whether an update of `root` at `version` would also fetch the release.

    Mirrors the compiler's traversal: an exact root, then every offered version
    of each required name. The compiler verifies these index edges itself.
    """
    pending, seen = [root], set()
    while pending:
        name = pending.pop()
        if name in seen:
            continue
        seen.add(name)
        for entry in entries:
            if entry["package"] != name or (
                name == root and entry["version"] != version
            ):
                continue
            if (name, entry["version"]) == (release["package"], release["version"]):
                return True
            pending.extend(entry["requires"])
    return False


def _check_paths(paths, installed, package):
    _require(paths, "consumer has no path to the released package")
    for path in paths:
        _require(
            path
            and path[-1] == package
            and all(name in installed for name in path)
            and installed[path[0]]["direct"] is True
            and all(b in installed[a]["requires"] for a, b in zip(path, path[1:])),
            "dependency path differs from the locked consumer",
        )


def _check_plan(plan, installed, release, offered, direct):
    package = release["package"]
    before, after = _by_name(plan["before"]), _by_name(plan["after"])
    _require(
        {n: r["version"] for n, r in before.items()}
        == {n: r["version"] for n, r in installed.items()},
        "consumer changed during preparation",
    )
    chosen = after.get(package)
    _require(
        chosen is not None
        and chosen["version"] == release["version"]
        and chosen["sha256"] == offered[package, release["version"]],
        "the exact release was not selected",
    )
    for name in before.keys() | after.keys():
        old, new = before.get(name), after.get(name)
        old_range = old and old["range"]
        new_range = new and new["range"]
        if name != package or not direct:
            _require(old_range == new_range, "update changed another direct range")
            if old_range is not None:
                _require(
                    new is not None and old["version"] == new["version"],
                    "update changed another direct version",
                )
        if new is None:
            continue
        if old is not None:
            _require(
                _version(new["version"]) >= _version(old["version"]),
                "update would downgrade a package",
            )
            if old["version"] == new["version"]:
                _require(
                    old["sha256"] == new["sha256"],
                    "update would rebuild an unchanged version",
                )
                continue
        _require(
            offered.get((name, new["version"])) == new["sha256"],
            "selected package is absent from the pinned catalog",
        )
    return before, after


def _changes(before, after):
    rows = []
    for name in sorted(before.keys() | after.keys()):
        old, new = before.get(name), after.get(name)
        if old == new:
            continue
        had = set(old["capabilities"]) if old else set()
        has = set(new["capabilities"]) if new else set()
        row = {"package": name}
        for key in ("version", "sha256", "range", "requires"):
            row[key] = {
                "before": old[key] if old else None,
                "after": new[key] if new else None,
            }
        row["capabilities"] = {
            "added": sorted(has - had),
            "removed": sorted(had - has),
        }
        rows.append(row)
    return rows


def _tests(run, project):
    execution = "semaprax.project-execution.v1"
    declared = "semaprax.declared-input-tests.v1"
    report = _json(
        run, "candidate tests", (execution, declared), "test", project, "--json"
    )
    if report["schema"] == execution:
        rows = [report, *report["cases"]]
        passed = report["role"] == "test" and all(
            row["outcome"].get("kind") == "returned"
            and row["outcome"].get("value") == "0"
            for row in rows
        )
        laws = None  # This report schema does not carry law results.
    else:
        rows = report["tests"]
        passed = report["passed"] is True and all(row["passed"] is True for row in rows)
        laws = len(report.get("laws", []))
    _require(passed, "candidate tests did not pass")
    return {
        "schema": report["schema"],
        "backend": "interpreter",
        "passed": True,
        "cases": [row["stable_id"] for row in rows],
        "laws": laws,
    }


def _prepare(run, root, destination, release, catalog, at, paths):
    _require(
        all(path.is_absolute() for path in (root, destination, catalog)),
        "candidate paths must be absolute",
    )
    _require(type(at) is int and at >= 0, "invalid review time")
    package, version, pin = (release[key] for key in ("package", "version", "pin"))
    _require(isinstance(pin, str) and PIN.fullmatch(pin), "invalid release pin")
    entries = _index(catalog, pin)
    offered = {(e["package"], e["version"]): e["digest"] for e in entries}
    _require((package, version) in offered, "pinned catalog does not offer the release")

    inspected = _json(
        run,
        "consumer inspection",
        ("semaprax.package-inspect.v1",),
        *("package", "inspect", root, "--json", "--max-bytes", str(MAX_INSPECT_BYTES)),
    )
    installed = _by_name(inspected["packages"])
    _check_paths(paths, installed, package)
    previous = installed[package]["version"]
    _require(
        _version(version) > _version(previous),
        "release is not newer than the locked version",
    )

    direct = installed[package]["direct"] is True
    if direct:
        roots = [(package, version)]
    else:
        # Reselect an existing root unchanged. The release stays transitive.
        names = sorted({path[0] for path in paths})
        roots = [(name, installed[name]["version"]) for name in names]
    roots = [row for row in roots if _offers(entries, *row, release)]
    _require(roots, "pinned catalog offers no unchanged root for the release")

    def update(coordinate, *approval):
        return _json(
            run,
            "package update approval" if approval else "package update review",
            ("semaprax.source-update.v1",),
            *("package", "update", root, "@".join(coordinate), "--out", destination),
            *("--directory", catalog, "--pin", pin, "--at", str(at), *approval),
        )

    # Roots can offer different intermediate packages. Take the first that works.
    refusal = None
    for selected in roots:
        try:
            plan = update(selected)
            before, after = _check_plan(plan, installed, release, offered, direct)
            break
        except ValueError as error:
            refusal = error
    else:
        raise refusal

    review = plan["review"]
    _require(
        plan["published"] is False
        and isinstance(review, str)
        and PIN.fullmatch(review)
        and (plan["package"], plan["version"]) == selected
        and (plan["catalog"], plan["at"]) == (pin, at),
        "package update returned a different plan",
    )
    approved = update(selected, "--approve", review)
    _require(approved == {**plan, "published": True}, "approved update differs")

    _call(run, "candidate lock verification", "lock", destination, "--verify")
    tests = _tests(run, destination)

    source = {
        "manifest": plan["inputs"]["semaprax.toml"],
        "lock": plan["inputs"]["semaprax.lock"],
    }
    candidate = {"manifest": plan["manifest"], "lock": plan["lock"]}
    for directory, pins in ((root, source), (destination, candidate)):
        for key, file in (("manifest", "semaprax.toml"), ("lock", "semaprax.lock")):
            _require(
                _digest((directory / file).read_bytes()) == pins[key],
                "project files changed during preparation",
            )
    return {
        "schema": SCHEMA,
        "release": {
            "package": package,
            "version": version,
            "previous": previous,
            "sha256": offered[package, version],
            "catalog": pin,
            "at": at,
        },
        "direct": direct,
        "update_root": {"package": selected[0], "version": selected[1]},
        "paths": sorted(list(path) for path in paths),
        "source": source,
        **candidate,
        "changes": _changes(before, after),
        "tests": tests,
    }


def prepare(
    run,
    root: Path,
    destination: Path,
    release: dict,
    catalog: Path,
    at: int,
    paths: list[list[str]],
) -> dict:
    """Return the deterministic record of a fresh candidate at `destination`.

    `release["pin"]` is the digest of the catalog's `index.json`. Every refusal
    is a `ValueError` without local paths or compiler output.
    """
    try:
        return _prepare(run, root, destination, release, catalog, at, paths)
    except OSError:
        raise ValueError("cannot read candidate inputs") from None
    except (AttributeError, IndexError, KeyError, TypeError, RecursionError):
        raise ValueError("malformed candidate input or compiler report") from None
    except (json.JSONDecodeError, UnicodeDecodeError):
        raise ValueError("catalog index is not valid JSON") from None
