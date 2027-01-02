#!/usr/bin/env python3
"""Join consented packages to measured consumers offline. Grants no authority."""

import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import downstream  # noqa: E402
from downstream import COMMIT, DIGEST, HANDLE, OWNER, SLUG, WITHHELD  # noqa: E402
from downstream import day, keys, names, need, text  # noqa: E402
from operational_window import Refusal, load, read_file, refuse  # noqa: E402

INVENTORY = "semaprax.package-inventory.v1"
INSPECT = "semaprax.package-inspect.v1"
PROJECT_LOCK = "semaprax.project-lock.v1"
PROGRAM_LOCK = "semaprax.program-lock.v1"
LOCK_FILE = "semaprax.lock"
SUBJECT = r"semaprax\.offline-semantic-package-subject\.v[3-6]"
GOAL = 3
SHARED = 2
MAX_LOCK = 1 << 20
MAX_SUBJECT = 16 << 20
# Only an external "package" counts toward adoption.
KINDS = ("package", "mirror", "fixture", "example", "standard-library")
TARGETS = {"native64", "wasm32"}
MAINTENANCE = ("active", "fixes-only", "unmaintained")
PACKAGE = WITHHELD | {
    "kind",
    "name",
    "version",
    "subject_digest",
    "maintainer",
    "license",
    "source",
    "minimum_compiler",
    "targets",
    "capabilities",
    "docs",
    "maintenance",
}
INSPECT_KEYS = {
    "schema",
    "lock_digest",
    "project",
    "packages",
    "provider",
    "exports",
    "private",
}
NAME = r"(?=.{1,128}\Z)[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)*"
VERSION = r"(0|[1-9][0-9]{0,9})(\.(0|[1-9][0-9]{0,9})){2}"
URL = r"(?=.{1,200}\Z)https://[a-z0-9][a-z0-9.-]*(/[A-Za-z0-9._~/-]*)?"
LOCKED_PATH = r"dependencies/[0-9a-f]{32}/[0-9a-f]{32}\.spx"


def sha256(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def number(version):
    return tuple(map(int, version.split(".")))


def strings(value, label):
    need(
        isinstance(value, list)
        and all(isinstance(item, str) for item in value)
        and len(set(value)) == len(value),
        "fields",
        label,
    )
    return value


def parse(data, code):
    def unique(pairs):
        result = dict(pairs)
        need(len(result) == len(pairs), "duplicate", f"JSON key in {code}")
        return result

    try:
        return json.loads(data, object_pairs_hook=unique)
    except (ValueError, RecursionError):
        return refuse(code, "invalid JSON")


def check_package(entry, as_of):
    """Return None when the record may be published, else (status, reason)."""
    need(isinstance(entry, dict), "fields", "package")
    need(text(entry.get("id"), SLUG), "fields", "id")
    need(entry.get("origin") in ("external", "first-party"), "fields", "origin")
    block = downstream.withheld(entry)
    if block:
        return block
    keys(entry, PACKAGE, "package")
    need(entry["kind"] in KINDS, "fields", "kind")
    need(text(entry["name"], NAME), "fields", "name")
    standard = entry["name"].split(".")[0] == "std"
    need(standard == (entry["kind"] == "standard-library"), "origin", "std name and kind")
    for name in ("version", "minimum_compiler"):
        need(text(entry[name], VERSION), "fields", name)
    need(text(entry["subject_digest"], DIGEST), "fields", "subject_digest")
    need(text(entry["maintainer"], HANDLE), "fields", "maintainer")
    own = entry["maintainer"].casefold() == OWNER
    need(own == (entry["origin"] == "first-party"), "origin", "maintainer contradicts origin")
    need(text(entry["license"], r"[A-Za-z0-9][A-Za-z0-9.+-]{0,39}"), "fields", "license")
    keys(entry["source"], {"repository", "revision"}, "source")
    need(text(entry["source"]["repository"], URL), "fields", "repository")
    need(text(entry["source"]["revision"], COMMIT), "fields", "source revision")
    need(text(entry["docs"], URL), "fields", "docs")
    names(entry["targets"], TARGETS, "targets")
    need(entry["targets"], "fields", "targets")
    for item in strings(entry["capabilities"], "capabilities"):
        need(text(item, NAME), "fields", "capability")
    keys(entry["maintenance"], {"status", "reviewed_on"}, "maintenance")
    need(entry["maintenance"]["status"] in MAINTENANCE, "fields", "maintenance")
    need(day(entry["maintenance"]["reviewed_on"]) <= as_of, "date", "review is in the future")
    return downstream.permitted(entry, as_of)


def read_lock(data):
    """Check the envelope of exact lock bytes and return the facts it binds."""
    value = parse(data, "lock")
    keys(value, {"schema", "digest", "bytes", "payload"}, "lock")
    schema, digest, size = value["schema"], value["digest"], value["bytes"]
    need(schema in (PROJECT_LOCK, PROGRAM_LOCK), "lock", "schema")
    need(text(digest, DIGEST) and type(size) is int, "lock", "envelope")
    head = f'{{"bytes":{size},"digest":"{digest}","payload":'.encode()
    tail = f',"schema":"{schema}"}}\n'.encode()
    need(data.startswith(head) and data.endswith(tail), "lock", "not canonical")
    body = data[len(head) : -len(tail)]
    framed = schema.encode() + b"\0" + len(body).to_bytes(8, "little") + body
    need(len(body) == size and sha256(framed) == digest, "lock", "payload digest")
    payload = value["payload"]
    facts = {"digest": digest, "direct": None, "rows": None}
    try:
        need(payload["schema"] == schema, "lock", "payload schema")
        if schema == PROJECT_LOCK:
            facts["name"] = payload["package"]["name"]
            facts["compiler"] = payload["compiler"]["version"]
            facts["direct"] = {row["name"]: row["range"] for row in payload["dependencies"]}
            paths = [row["path"] for row in payload["source"]["files"]]
            facts["subjects"] = sorted(
                "sha256:" + "".join(path[:-4].split("/")[1:])
                for path in paths
                if text(path, LOCKED_PATH)
            )
        else:
            facts["name"], facts["compiler"] = payload["name"], payload["compiler"]
            facts["rows"] = {
                row["name"]: (row["version"], row["subject_digest"], row["file_digest"])
                for row in payload["subjects"]
            }
            facts["subjects"] = sorted(row["subject_digest"] for row in payload["subjects"])
    except (AttributeError, KeyError, TypeError):
        refuse("lock", "payload fields")
    need(text(facts["compiler"], VERSION), "lock", "compiler version")
    return facts


def check_inspection(report, lock):
    """Bind a `package inspect --json` report to its lock. Return rows by name."""
    keys(report, INSPECT_KEYS, "inspection")
    need(report["schema"] == INSPECT, "inspection", "schema")
    need(report["provider"] is None, "inspection", "inspect without --provider")
    need(report["lock_digest"] == lock["digest"], "inspection", "different lock")
    need(report["project"] == lock["name"], "inspection", "different project")
    rows = report["packages"]
    need(isinstance(rows, list) and len(rows) <= 64, "inspection", "packages")
    found = {}
    try:
        for row in rows:
            name = row["name"]
            need(text(name, NAME) and name not in found, "inspection", "package name")
            need(text(row["version"], VERSION), "inspection", "version")
            need(text(row["subject_digest"], DIGEST), "inspection", "subject digest")
            direct = row["direct"]
            need(type(direct) is bool, "inspection", "direct")
            need(isinstance(row["range"], str) == direct, "inspection", "direct range")
            strings(row["capabilities"], "inspection capabilities")
            need(
                sorted(strings(row["requires"], "requires")) == sorted(row["ranges"]),
                "inspection",
                "requirements",
            )
            need(isinstance(row["availability"], dict), "inspection", "availability")
            found[name] = row
    except (KeyError, TypeError):
        refuse("inspection", "package fields")

    digests = sorted(row["subject_digest"] for row in found.values())
    need(digests == lock["subjects"], "inspection", "packages differ from the lock")
    if lock["rows"] is not None:
        need(
            all(lock["rows"][n][:2] == (r["version"], r["subject_digest"]) for n, r in found.items())
            if set(lock["rows"]) == set(found)
            else False,
            "inspection",
            "coordinates differ from the lock",
        )
    if lock["direct"] is not None:
        # Lock rows that are not installed are modules bundled with the compiler.
        direct = {name: row["range"] for name, row in found.items() if row["direct"]}
        locked = {name: rule for name, rule in lock["direct"].items() if name in found}
        need(direct == locked, "inspection", "direct dependencies differ from the lock")
    reached, queue = set(), [name for name, row in found.items() if row["direct"]]
    while queue:
        name = queue.pop()
        need(name in found, "inspection", "missing required package")
        if name not in reached:
            reached.add(name)
            queue += found[name]["requires"]
    need(reached == set(found), "inspection", "unreachable package")
    return found


def read_pinned(root, name, pin, limit):
    """Read one input the workload ran with, without naming it on refusal."""
    path = PurePosixPath(name)
    need(
        not path.is_absolute() and ".." not in path.parts and str(path) == name,
        "project",
        "unsafe input path",
    )
    try:
        need((root / path).resolve(strict=True) == root / path, "project", "symlink input")
        data, digest, _ = read_file(root / path, limit)
    except (OSError, Refusal):
        refuse("project", "cannot safely read a pinned input")
    need(digest == pin, "project", "input differs from the measured run")
    return data


def consumer_use(entry, report, root, inspection):
    """Return the packages that the measured workload actually locked and ran."""
    try:
        root = root.resolve(strict=True)
    except OSError:
        refuse("project", "missing project directory")
    sources = report["sources"]
    need(sources.get(LOCK_FILE) in entry["locks"], "lock", "not a recorded, measured lock")
    lock = read_lock(read_pinned(root, LOCK_FILE, sources[LOCK_FILE], MAX_LOCK))
    found = check_inspection(inspection, lock)

    # Passing builds do not read the lock. Compare the subject files that the
    # workload staged with the subjects that the lock names.
    vendored = set(entry["files"].get("vendored", []))
    installed = {}
    for name, pin in sorted(sources.items()):
        if pin in vendored and name.endswith(".json"):
            value = parse(read_pinned(root, name, pin, MAX_SUBJECT), "subject")
            if isinstance(value, dict) and text(value.get("schema"), SUBJECT):
                digest = value.get("digest")
                need(text(digest, DIGEST), "subject", "digest")
                need(digest not in installed, "duplicate", "installed subject")
                installed[digest] = pin
    for name, row in found.items():
        pin = installed.get(row["subject_digest"])
        need(pin is not None, "subject", "locked package is not a vendored input")
        if lock["rows"] is not None:
            need(lock["rows"][name][2] == pin, "subject", "file differs from the lock")
    return found, lock["compiler"]


def contradictions(package, row, compiler):
    """Name the inventory fields that the consumer's locked facts refute."""
    available = {name for name, state in row["availability"].items() if state == "available"}
    return [
        name
        for name, wrong in (
            ("capabilities", set(package["capabilities"]) != set(row["capabilities"])),
            ("minimum_compiler", number(package["minimum_compiler"]) > number(compiler)),
            ("subject_digest", package["subject_digest"] != row["subject_digest"]),
            ("targets", not set(package["targets"]) <= available),
        )
        if wrong
    ]


def account(inventory, corpus, reports, evidence, as_of, revision=None):
    """`evidence` maps a consumer ID to (project directory, inspection)."""
    keys(inventory, {"schema", "packages"}, "inventory")
    need(inventory["schema"] == INVENTORY, "fields", "inventory schema")
    packages = inventory["packages"]
    need(isinstance(packages, list) and len(packages) <= 256, "fields", "packages")
    blocks = [check_package(entry, as_of) for entry in packages]
    need(len({entry["id"] for entry in packages}) == len(packages), "duplicate", "package id")
    full = [entry for entry in packages if set(entry) == PACKAGE]
    for fields in (("name", "version"), ("subject_digest",)):
        seen = {tuple(entry[field] for field in fields) for entry in full}
        need(len(seen) == len(full), "duplicate", "package coordinate or subject")

    base = downstream.account(corpus, reports, as_of, revision)
    status = {row["id"]: row for row in base["entries"]}
    need(set(evidence) <= set(status), "consumer", "no matching entry")
    supplied = {report["workload"]: report for report in reports}
    eligible = [
        entry
        for entry in corpus["entries"]
        if set(entry) != WITHHELD and status[entry["id"]]["status"] != "excluded"
    ]
    measured = [e for e in eligible if status[e["id"]]["status"] == "measured"]
    # A consumer made only of copied files is not independent.
    fresh = downstream.count_files(measured, eligible)[1]

    listed = {
        (entry["name"], entry["version"]): entry
        for entry, block in zip(packages, blocks)
        if block is None
    }
    uses = {coordinate: [] for coordinate in listed}
    refuted = {coordinate: set() for coordinate in listed}
    consumers = []
    for entry in corpus["entries"]:
        name = entry["id"]
        row = {"id": name, "origin": entry["origin"]}
        consumers.append(row)
        if status[name]["status"] != "measured":
            row |= {"status": "blocked", "reason": "workload-" + status[name]["status"]}
        elif status[name]["outcome"] != "as-expected":
            row |= {"status": "blocked", "reason": "workload-unexpected"}
        elif name not in evidence:
            row |= {"status": "missing", "reason": "no-dependency-evidence"}
        else:
            found, compiler = consumer_use(entry, supplied[name], *evidence[name])
            known = 0
            for package, facts in found.items():
                coordinate = package, facts["version"]
                if coordinate not in listed:
                    continue
                known += 1
                wrong = contradictions(listed[coordinate], facts, compiler)
                refuted[coordinate].update(wrong)
                if not wrong:
                    uses[coordinate].append((entry, facts["direct"]))
            # Unlisted packages have no recorded permission, so only count them.
            row |= {
                "status": "verified",
                "direct": sum(facts["direct"] for facts in found.values()),
                "transitive": sum(not facts["direct"] for facts in found.values()),
                "unlisted": len(found) - known,
            }

    rows, listed_by, used_by, shared = [], set(), set(), 0
    for entry, block in zip(packages, blocks):
        row = {"id": entry["id"], "origin": entry["origin"]}
        rows.append(row)
        if block:
            row |= {"status": block[0], "reason": block[1]}
            continue
        coordinate = entry["name"], entry["version"]
        maintainer = entry["maintainer"].casefold()
        good = [] if refuted[coordinate] else uses[coordinate]
        direct, transitive = (
            {
                consumer["maintainer"].casefold()
                for consumer, is_direct in good
                if is_direct == wanted
                and consumer["id"] in fresh
                and consumer["maintainer"].casefold() != maintainer
            }
            for wanted in (True, False)
        )
        counted = entry["origin"] == "external" and entry["kind"] == "package"
        row |= {name: entry[name] for name in sorted(PACKAGE - WITHHELD)}
        row |= {
            "status": "contradicted" if refuted[coordinate] else "checked" if good else "unchecked",
            "contradicted": sorted(refuted[coordinate]),
            "counts_toward_adoption": counted,
            "independent_consumers": {
                "direct": len(direct),
                "transitive": len(transitive),
                "total": len(direct | transitive),
            },
            "last_successful_check": {"revision": revision, "compiler": base["compiler"]}
            if good
            else None,
        }
        if counted:
            listed_by.add(maintainer)
            if direct or transitive:
                used_by.add(maintainer)
            shared += len(transitive) >= SHARED
    return {
        "schema": "semaprax.package-accounting.v1",
        "authority": "none",
        "consent_proof": "operator-held, not checked",
        "as_of": as_of.isoformat(),
        "revision": revision,
        "compiler": base["compiler"],
        "packages": rows,
        "consumers": consumers,
        "independent_maintainers": {
            "goal": GOAL,
            "listed": len(listed_by),
            "used": len(used_by),
            "remaining": max(0, GOAL - len(used_by)),
        },
        "transitive_packages_shared_by_independent_consumers": shared,
    }


def search(result, term):
    """Keep packages whose published text contains `term`. Totals are unchanged."""
    fields = ("id", "name", "maintainer", "license", "targets", "capabilities")
    term = term.casefold()
    kept = [
        row
        for row in result["packages"]
        if any(term in json.dumps(row.get(field, "")).casefold() for field in fields)
    ]
    omitted = len(result["packages"]) - len(kept)
    return result | {"packages": kept, "omitted_packages": omitted}


def main():
    here = Path(__file__).resolve()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--inventory", type=Path, default=here.with_name("package-inventory.json")
    )
    parser.add_argument("--corpus", type=Path, default=here.with_name("downstream.json"))
    parser.add_argument("--as-of", required=True, help="consent date, YYYY-MM-DD")
    parser.add_argument("--revision", help="tested compiler commit, needed with reports")
    parser.add_argument("--report", type=Path, action="append", default=[])
    parser.add_argument(
        "--consumer",
        nargs=3,
        action="append",
        default=[],
        metavar=("ID", "PROJECT", "INSPECT_JSON"),
        help="locked project and its `package inspect --json` output",
    )
    parser.add_argument("--find", help="filter packages by published text")
    args = parser.parse_args()
    need(len(args.report) <= 256, "report", "too many reports")
    evidence = {
        name: (Path(project), load(Path(inspection))[0])
        for name, project, inspection in args.consumer
    }
    need(len(evidence) == len(args.consumer), "duplicate", "consumer")
    result = account(
        load(args.inventory)[0],
        load(args.corpus)[0],
        [load(path)[0] for path in args.report],
        evidence,
        day(args.as_of),
        args.revision,
    )
    failed = any(row["status"] == "contradicted" for row in result["packages"]) or any(
        row.get("reason") == "workload-unexpected" for row in result["consumers"]
    )
    if args.find is not None:
        result = search(result, args.find)
    print(json.dumps(result, sort_keys=True, separators=(",", ":")))
    return int(failed)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Refusal as error:
        print(f"package accounting refused: {error}", file=sys.stderr)
    except (ValueError, RecursionError):
        print("package accounting refused: input: invalid JSON", file=sys.stderr)
    sys.exit(2)
