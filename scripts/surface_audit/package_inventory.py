"""Read-only offline search over first-party and consenting package records."""

import argparse
from collections import Counter
from datetime import date, datetime, timezone
from pathlib import Path
from urllib.parse import urlsplit
import re
import sys
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parent))
import audit
from find_library import ALIASES, encode, terms

SCHEMA = "semaprax.package-inventory.v1"
REGISTRATIONS = Path(__file__).resolve().with_name("package-inventory.json")
DOCS = "docs/STANDARD-LIBRARY-CATALOG.md"
FIRST_PARTY = "first-party"
# Only "independent" can count toward adoption.
REGISTERED = ("independent", "mirror", "fixture", "example")
ORIGINS = (FIRST_PARTY, *REGISTERED)
MAX_RECORDS = 256
MAX_CONSENT_DAYS = 366

NAME = r"(?=.{1,64}\Z)[a-z][a-z0-9]*([.-][a-z0-9]+)*"
OWNER = r"[a-z0-9][a-z0-9-]{0,63}"
VERSION = r"(0|[1-9]\d{0,8})(\.(0|[1-9]\d{0,8})){2}"
REVISION = r"[0-9a-f]{40}"
DIGEST = r"sha256:[0-9a-f]{64}"
URL = r"https://[a-z0-9.-]{1,100}/[A-Za-z0-9._~/%+-]{1,200}"
LICENSE = r"(?=.{1,100}\Z)[A-Za-z0-9.+-]+( (AND|OR|WITH) [A-Za-z0-9.+-]+)*"
CAPABILITY = r"(?=.{1,100}\Z)[a-z][a-z0-9_]*(\.[a-z0-9_]+)+"


def read(path):
    with path.open("rb") as stream:
        raw = stream.read(audit.MAX_OUTPUT + 1)
    audit.require(len(raw) <= audit.MAX_OUTPUT, "input too large")
    return raw


def toml(raw):
    return tomllib.loads(raw.decode())


def fields(value, keys, label):
    audit.require(type(value) is dict and set(value) == set(keys), label + " fields")


def match(pattern, value, label):
    audit.require(
        type(value) is str and re.fullmatch(pattern, value, re.ASCII), label
    )
    if pattern == URL:
        parsed = urlsplit(value)
        host = parsed.hostname or ""
        audit.require(
            all(re.fullmatch(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?", part)
                for part in host.split("."))
            and not re.search(r"%(?:2e|2f|5c|25)", parsed.path, re.IGNORECASE)
            and not re.search(r"%(?![0-9a-fA-F]{2})", parsed.path),
            label,
        )


def names(value, pattern, label):
    audit.require(type(value) is list and len(value) <= 64, label)
    for item in value:
        match(pattern, item, label)
    audit.require(value == sorted(set(value)), label + " must be sorted and unique")


def day(value, label):
    match(r"\d{4}-\d{2}-\d{2}", value, label)
    return date.fromisoformat(value)


def first_party(root=audit.ROOT):
    """Group catalog modules by package. Missing facts stay null."""
    project = toml(read(root / "Cargo.toml"))["package"]
    catalog = audit.parse(read(root / "std/catalog.json"))
    audit.require(
        catalog.get("schema") == "semaprax.standard-library-catalog.v1",
        "catalog schema",
    )
    rows = {}
    for module in catalog["modules"]:
        path = module["package"]
        match(r"std/[a-z0-9-]+", path, "package path")
        name, separator, requirement = module["dependency"].partition(" = ")
        match(NAME, name, "dependency name")
        audit.require(separator and requirement, "dependency")
        shared = {
            "name": name,
            "dependency": module["dependency"],
            "profile": module["required_profile"],
            "targets": module["targets"],
            "status": module["status"],
        }
        row = rows.get(name)
        if row is None:
            raw = read(root / path / "semaprax.toml")
            manifest = toml(raw)
            row = rows[name] = {
                **shared,
                "origin": FIRST_PARTY,
                "version": manifest.get("package", {}).get("version"),
                "maintainer": project["repository"].split("/")[-2],
                "license": project["license"],
                "source": {
                    "repository": project["repository"],
                    "path": path,
                    "manifest_sha256": audit.digest(raw),
                },
                "compiler": project["version"],
                "capabilities": {"status": "declared", "names": []},
                "docs": DOCS,
                "last_consumer_check": None,
                "maintenance": None,
                "modules": [],
            }
        audit.require(
            row["source"]["path"] == path and all(row[k] == shared[k] for k in shared),
            "conflicting first-party package: " + name,
        )
        audit.require(module["module"] not in row["modules"], "duplicate module")
        row["modules"].append(module["module"])
        effects = {e for d in module["declarations"] for e in d["effects"]}
        row["capabilities"]["names"] = sorted(
            effects.union(row["capabilities"]["names"])
        )
    audit.require(rows, "empty catalog")
    audit.require(
        len({row["source"]["path"] for row in rows.values()}) == len(rows),
        "conflicting first-party package path",
    )
    return list(rows.values())


def validate(row, library, today):
    """Check one registration and return whether its consent is in force."""
    fields(
        row,
        (
            "name",
            "origin",
            "version",
            "maintainer",
            "license",
            "source",
            "compiler",
            "targets",
            "capabilities",
            "docs",
            "last_consumer_check",
            "maintenance",
            "consent",
        ),
        "package",
    )
    match(NAME, row["name"], "package name")
    audit.require(re.split("[.-]", row["name"])[0] != "std", "reserved package name")
    audit.require(row["origin"] in REGISTERED, "package origin")
    match(VERSION, row["version"], "package version")
    match(OWNER, row["maintainer"], "maintainer")
    match(LICENSE, row["license"], "license")
    audit.require(row["license"] not in ("NONE", "NOASSERTION"), "license")
    match(VERSION, row["compiler"], "compiler version")
    match(URL, row["docs"], "docs URL")
    audit.require(
        row["maintenance"] in ("active", "maintenance-only", "unmaintained"),
        "maintenance status",
    )

    source = row["source"]
    fields(source, ("repository", "revision", "sha256"), "source")
    match(URL, source["repository"], "source repository")
    audit.require(
        not source["repository"].endswith(("/", ".git")), "source repository form"
    )
    match(REVISION, source["revision"], "source revision")
    match(DIGEST, source["sha256"], "source digest")
    repository = source["repository"].lower()
    if row["origin"] == "independent":
        audit.require(
            row["maintainer"] != library[0]["maintainer"]
            and repository != library[0]["source"]["repository"].lower(),
            "first-party package cannot be independent",
        )

    names(row["targets"], r"[a-z0-9-]{1,64}", "targets")
    audit.require(
        row["targets"]
        and set(row["targets"]) <= {t for r in library for t in r["targets"]},
        "unknown target",
    )
    capabilities = row["capabilities"]
    fields(capabilities, ("status", "names"), "capabilities")
    names(capabilities["names"], CAPABILITY, "capabilities")
    audit.require(
        capabilities["status"] == "declared"
        or (capabilities["status"] == "unknown" and not capabilities["names"]),
        "capability status",
    )

    check = row["last_consumer_check"]
    if check is not None:
        fields(check, ("date", "compiler_revision", "consumer", "evidence"), "check")
        audit.require(day(check["date"], "check date") <= today, "future check date")
        match(REVISION, check["compiler_revision"], "check compiler revision")
        match(URL, check["consumer"], "check consumer")
        match(URL, check["evidence"], "check evidence")
        consumer = check["consumer"].lower().rstrip("/").removesuffix(".git")
        audit.require(
            consumer != repository and not consumer.startswith(repository + "/"),
            "package cannot be its own consumer",
        )

    consent = row["consent"]
    fields(
        consent,
        ("granted_by", "scopes", "revision", "evidence", "granted", "expires"),
        "consent",
    )
    audit.require(consent["granted_by"] == row["maintainer"], "consent grantor")
    audit.require(consent["revision"] == source["revision"], "consent revision")
    names(consent["scopes"], "exercise|listing", "consent scopes")
    audit.require("listing" in consent["scopes"], "listing consent")
    audit.require(
        check is None or "exercise" in consent["scopes"], "exercise consent"
    )
    match(URL, consent["evidence"], "consent evidence")
    granted = day(consent["granted"], "consent grant date")
    expires = day(consent["expires"], "consent expiry date")
    audit.require(
        0 < (expires - granted).days <= MAX_CONSENT_DAYS, "consent period"
    )
    if check is not None:
        checked = day(check["date"], "check date")
        audit.require(granted <= checked < expires, "consumer check outside consent")
    return granted <= today < expires


def registered(raw, library, today):
    document = audit.parse(raw)
    fields(document, ("schema", "packages"), "registrations")
    audit.require(
        document["schema"] == "semaprax.package-registrations.v1",
        "registrations schema",
    )
    records = document["packages"]
    audit.require(
        type(records) is list and len(records) <= MAX_RECORDS, "package records"
    )
    owners, releases, pins, listed = {}, set(), {}, []
    for row in records:
        current = validate(row, library, today)
        name, source = row["name"], row["source"]
        repository = source["repository"].lower()
        owner = (row["origin"], row["maintainer"], repository)
        audit.require(
            owners.setdefault(name, owner) == owner, "conflicting package name: " + name
        )
        release = (name, row["version"])
        audit.require(release not in releases, "duplicate package release: " + name)
        releases.add(release)
        # One archive cannot be counted as two packages or releases.
        audit.require(
            pins.setdefault(source["sha256"], release) == release,
            "duplicate source pin: " + name,
        )
        if current:
            listed.append(row)
    return listed, len(records) - len(listed)


def inventory(raw=None, today=None, root=audit.ROOT):
    library = first_party(root)
    listed, withheld = registered(
        read(REGISTRATIONS) if raw is None else raw,
        library,
        today or datetime.now(timezone.utc).date(),
    )
    rows = sorted(
        library + listed,
        key=lambda row: (
            ORIGINS.index(row["origin"]),
            row["name"],
            [int(n) for n in (row["version"] or "0").split(".")],
        ),
    )
    return rows, withheld


def summary(rows):
    """Count distinct names, so several releases remain one package."""
    counts = Counter(origin for origin, _ in {(r["origin"], r["name"]) for r in rows})
    independent = [r for r in rows if r["origin"] == "independent"]
    return {
        "packages_by_origin": {origin: counts[origin] for origin in ORIGINS},
        "independent_maintainers": len({r["maintainer"] for r in independent}),
        "independent_with_consumer_check": len(
            {r["name"] for r in independent if r["last_consumer_check"]}
        ),
    }


def search(
    catalog, query="", *, origin=None, target=None, capability=None, limit=5, offset=0
):
    rows, withheld = catalog
    audit.require(
        query == "" or re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_. -]{0,127}", query),
        "invalid query",
    )
    audit.require(origin is None or origin in ORIGINS, "unknown origin")
    audit.require(
        target is None or any(target in r["targets"] for r in rows), "unknown target"
    )
    audit.require(type(limit) is int and 1 <= limit <= 50, "invalid limit")
    audit.require(type(offset) is int and offset >= 0, "invalid offset")
    wanted = [ALIASES.get(term, set()) | {term} for term in terms(query)]
    found = []
    for row in rows:
        caps = row["capabilities"]
        words = terms(
            " ".join(
                [row["name"], row["maintainer"], *row.get("modules", ()), *caps["names"]]
            )
        )
        if (
            all(word & words for word in wanted)
            and origin in (None, row["origin"])
            and (target is None or target in row["targets"])
            and (
                capability is None
                or capability in caps["names"]
                or capability == "none"
                and caps == {"status": "declared", "names": []}
            )
        ):
            found.append(row)
    audit.require(offset == 0 or offset < len(found), "offset past end")
    end = offset + limit
    return {
        "schema": SCHEMA,
        "inventory": audit.digest(encode(rows)),
        "summary": summary(rows),
        "withheld_without_current_consent": withheld,
        "matches": len(found),
        "next": end if end < len(found) else None,
        "rows": found[offset:end],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("query", nargs="?", default="")
    parser.add_argument("--origin", choices=ORIGINS)
    parser.add_argument("--target")
    parser.add_argument("--capability", help="exact declared capability or none")
    parser.add_argument("--limit", type=int, default=5)
    parser.add_argument("--offset", type=int, default=0)
    args = parser.parse_args()
    try:
        reply = encode(search(inventory(), **vars(args)))
    except (ValueError, KeyError, TypeError, RecursionError, OSError) as exc:
        parser.error(str(exc))
    sys.stdout.buffer.write(reply)


if __name__ == "__main__":
    main()
