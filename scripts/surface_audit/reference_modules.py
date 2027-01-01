"""Compare 17 reference modules with the current catalog, offline and read-only."""

import argparse
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import audit
import find_library

INVENTORY = Path(__file__).with_name("reference-modules.json")
MATRIX = audit.ROOT / "tests/project/standard_library/execution_matrix.rs"
SCHEMA = "semaprax.reference-modules.v1"
REPORT = "semaprax.reference-modules-report.v1"
WORKFLOWS = ("text", "data", "collections", "numeric", "error", "encoding")
IMPORT = re.compile(r"\bfrom (std(?:\.[a-z0-9_]+)+) as\b")
FUNCTION_IMPORT = re.compile(
    r'use\s+function\s+@id\("([^"]+)"\)\s+from\s+'
    r'(std(?:\.[a-z0-9_]+)+)\s+as\s+([A-Za-z_][A-Za-z0-9_]*)\s*;'
)
GATE = re.compile(r'\(\s*"(std\.[a-z0-9_.]+)",\s*Test\(\s*"([a-z0-9_:]+)"')
REFERENCE = {
    "std/io": (221, 28), "std/list": (126, 21), "std/string": (106, 20),
    "std/result": (65, None), "std/option": (57, None), "std/json": (34, None),
    "std/bytes": (29, None), "std/fs": (20, None), "std/env": (12, None),
    "std/array": (11, 4), "std/math": (8, None), "std/map": (7, None),
    "std/clock": (6, None), "std/rand": (5, None), "std/iter": (4, None),
    "std/datetime": (4, None), "std/set": (3, 1),
}


def read(path):
    """Read one inventory-selected file without leaving the checkout."""
    target = (audit.ROOT / path).resolve()
    audit.require(target.is_relative_to(audit.ROOT), "path leaves checkout: " + path)
    audit.require(target.is_file(), "missing file: " + path)
    return target.read_text(encoding="utf-8")


def mentions(text, name):
    return re.search(r"\b" + re.escape(name) + r"\b", text) is not None


def calls(text, name):
    return re.search(r"\b" + re.escape(name) + r"\s*(?:<[^>\n]*>\s*)?\(", text) is not None


def code_text(text):
    """Mask comments and text literals before looking for call spellings."""
    return re.sub(r'//[^\n]*|/\*[\s\S]*?\*/|"(?:\\.|[^"\\])*"', " ", text)


def importers():
    """Map each module to the .spx files under examples/ that import it."""
    found = {}
    for path in sorted((audit.ROOT / "examples").rglob("*.spx")):
        if path.name.startswith("."):
            continue
        relative = str(path.relative_to(audit.ROOT))
        for module in set(IMPORT.findall(read(relative))):
            found.setdefault(module, set()).add(relative)
    return found


def resolve(row, index, gates, usage):
    """Check one row against live files and derive every SEMAPRAX fact."""
    label = row["reference"]
    providers = {}
    for entry in index.values():
        if entry["module"] in row["modules"]:
            providers[entry["module"]] = entry
    audit.require(
        set(providers) == set(row["modules"]), label + ": module not in catalog"
    )
    builtins = []
    listed_ids = set()
    used = set()
    for operation in row["operations"]:
        ids = operation.get("ids", [])
        names = operation.get("builtins", [])
        audit.require(bool(ids) != bool(names), label + ": one operation source")
        for identity in ids:
            audit.require(identity in index, label + ": unknown ID " + identity)
            module = index[identity]["module"]
            audit.require(module in providers, label + ": unlisted module " + module)
            used.add(module)
            listed_ids.add(identity)
        if names:
            text = read(operation["doc"])
            for name in names:
                audit.require(
                    mentions(text, name), label + ": undocumented builtin " + name
                )
        builtins.extend(names)
    audit.require(used == set(providers), label + ": module without an operation")
    for path in row["example_files"]:
        text = read(path)
        code = code_text(text)
        imported_calls = any(
            identity in listed_ids and module in providers and calls(code, alias)
            for identity, module, alias in FUNCTION_IMPORT.findall(text)
        )
        builtin_use = any(
            (re.search(r"\bResult(?:<[^>\n]*>)?::(?:Ok|Err)\b", code) is not None)
            if name == "Result" else calls(code, name)
            for name in builtins
        )
        audit.require(
            imported_calls or builtin_use,
            label + ": example mentions no listed operation call: " + path,
        )
    audit.require(row["gaps"], label + ": gaps must be stated")
    for gap in row["gaps"]:
        audit.require(gap["missing"], label + ": empty gap")
        read(gap["owner"])
    modules = []
    for name in row["modules"]:
        audit.require(name in gates, label + ": no execution gate for " + name)
        entry = providers[name]
        modules.append(
            {
                "module": name,
                "status": entry["status"],
                "dependency": entry["dependency"],
                "required_profile": entry["required_profile"],
                "declared_targets": entry["targets"],
                "gate": "standard_library::" + gates[name],
            }
        )
    files = set().union(*(usage.get(name, set()) for name in row["modules"]))
    route = "compiler"
    if modules:
        route = "package+compiler" if builtins else "package"
    return {
        "reference": label,
        "reference_evidence": {k: row[k] for k in ("examples", "benchmarks", "note")},
        "workflows": row["workflows"],
        "route": route,
        "modules": modules,
        "operations": row["operations"],
        "example_files": row["example_files"],
        "importing_example_files": len(files),
        "gaps": row["gaps"],
    }


def consumer(inventory):
    """Check that the one combined program calls a listed operation per row."""
    entry = inventory["consumer"]
    read(entry["project"])
    read(entry["driver"])
    called = set()
    code = ""
    for path in entry["sources"]:
        text = read(path)
        plain = code_text(text)
        code += plain
        called.update(
            identity
            for identity, _, alias in FUNCTION_IMPORT.findall(text)
            if calls(plain, alias)
        )
    audit.require(
        set(entry["uses"]) == {row["reference"] for row in inventory["rows"]},
        "consumer: every reference module",
    )
    for row in inventory["rows"]:
        label = "consumer: " + row["reference"]
        listed = {
            name
            for operation in row["operations"]
            for name in operation.get("ids", []) + operation.get("builtins", [])
        }
        names = entry["uses"][row["reference"]]
        audit.require(names, label + ": no operation")
        for name in names:
            audit.require(name in listed, label + ": unlisted " + name)
            found = name in called or (
                re.search(r"\bResult<[^>\n]*>::(?:Ok|Err)\b", code) is not None
                if name == "Result" else "." not in name and calls(code, name)
            )
            audit.require(found, label + ": not called " + name)
    return entry


def report(inventory=None, *, module=None, workflow=None):
    if inventory is None:
        inventory = audit.parse(INVENTORY.read_bytes())
    audit.require(inventory.get("schema") == SCHEMA, "inventory schema")
    names = [row["reference"] for row in inventory["rows"]]
    audit.require(len(names) == 17 and set(names) == set(REFERENCE), "17 distinct modules")
    audit.require(inventory.get("reference") == {
        "name": "AILANG", "version": "v1.10.0",
        "source": "https://github.com/sunholo-data/ailang/blob/v1.10.0/docs/docs/reference/stability.md",
    }, "reference identity")
    for row in inventory["rows"]:
        audit.require((row["examples"], row["benchmarks"]) == REFERENCE[row["reference"]],
                      row["reference"] + ": reference counts changed")
    audit.require(module is None or module in names, "unknown reference module")
    covered = {tag for row in inventory["rows"] for tag in row["workflows"]}
    audit.require(covered == set(WORKFLOWS), "workflow inventory")
    revision, index = find_library.inventory(audit.CATALOG.read_bytes())
    pairs = GATE.findall(MATRIX.read_text(encoding="utf-8"))
    gates = dict(pairs)
    audit.require(gates and len(gates) == len(pairs), "execution matrix rows")
    usage = importers()
    # Resolve every row before filtering so a filter cannot hide drift.
    rows = [resolve(row, index, gates, usage) for row in inventory["rows"]]
    return {
        "schema": REPORT,
        "reference": inventory["reference"],
        "consumer": consumer(inventory),
        "catalog": revision,
        "executed": False,
        "rows": [
            row
            for row in rows
            if (module is None or row["reference"] == module)
            and (workflow is None or workflow in row["workflows"])
        ],
    }


def render(result):
    """One compact block per module; JSON carries the full facts."""
    lines = [
        "catalog " + result["catalog"],
        "gates listed, not executed",
        "combined program: " + result["consumer"]["project"],
        "combined driver: " + result["consumer"]["driver"],
    ]
    for row in result["rows"]:
        cited = row["reference_evidence"]
        benchmarks = cited["benchmarks"]
        lines += [
            "",
            row["reference"] + "  [" + ", ".join(row["workflows"]) + "]",
            "  reference: {} examples, {} benchmarks".format(
                cited["examples"], "unstated" if benchmarks is None else benchmarks
            ),
            "  route: {}; {} importing files under examples/".format(
                row["route"], row["importing_example_files"]
            ),
        ]
        for entry in row["modules"]:
            lines.append(
                "  {module} ({status}, {required_profile}): {gate}".format(**entry)
            )
        for operation in row["operations"]:
            names = operation.get("ids") or operation["builtins"]
            lines.append("  has: " + operation["need"] + " = " + ", ".join(names))
        used = result["consumer"]["uses"][row["reference"]]
        lines.append("  combined program uses: " + ", ".join(used))
        for path in row["example_files"] or ["none"]:
            lines.append("  example: " + path)
        for gap in row["gaps"]:
            lines.append("  gap: " + gap["missing"] + " -> " + gap["owner"])
    return ("\n".join(lines) + "\n").encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("module", nargs="?", help="reference module, e.g. std/map")
    parser.add_argument("--workflow", choices=WORKFLOWS)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    try:
        result = report(module=args.module, workflow=args.workflow)
    except (ValueError, KeyError, TypeError, OSError) as exc:
        parser.error(str(exc))
    sys.stdout.buffer.write(
        find_library.encode(result) if args.json else render(result)
    )


if __name__ == "__main__":
    main()
