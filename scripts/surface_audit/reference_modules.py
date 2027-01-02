"""Compare 17 reference modules with the current catalog, offline and read-only."""

import argparse
from pathlib import Path
import posixpath
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import audit
import find_library

INVENTORY = Path(__file__).with_name("reference-modules.json")
MATRIX = audit.ROOT / "tests/project/standard_library/execution_matrix.rs"
SCHEMA = "semaprax.reference-modules.v1"
REPORT = "semaprax.reference-modules-report.v3"
APPLICATION_INVENTORY = Path(__file__).with_name("reference-applications.json")
APPLICATION_SCHEMA = "semaprax.reference-applications.v2"
APPLICATIONS = (
    "examples/field-work", "examples/support-desk", "examples/release-inspector",
)
# Declarations do not count as calls. Web projection hooks have no stable ID.
APPLICATION_PATTERNS = {
    "ids": r'^[ \t]*@id\("{}"\)',
    "functions": r"^[ \t]*fn {}\s*\(",
    "calls": r"(?<!\bfn )\b{}\s*(?:<[^>\n]*>\s*)?\(",
}
APPLICATION_KINDS = {
    "ids": "application declarations",
    "functions": "web projection hooks",
    "calls": "compiler operations",
    "library": "imported library calls",
}
# Every group is required, so a local result cannot hide missing evidence.
APPLICATION_QUOTES = {
    "measurements": "Historical measurement",
    "local_checks": "Recorded local check",
    "limits": "Limit",
    "open_evidence": "Open evidence",
}
# Markdown links assume the report is saved beside this file.
REPORT_DIRECTORY = "scripts/surface_audit"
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


def applications(inventory, index):
    """Check each application's named operations and quoted evidence."""
    audit.require(inventory.get("schema") == APPLICATION_SCHEMA, "application schema")
    entries = inventory["applications"]
    audit.require(
        len(entries) == len(APPLICATIONS)
        and {entry["path"] for entry in entries} == set(APPLICATIONS),
        "reference applications",
    )
    statuses = {entry["module"]: entry["status"] for entry in index.values()}
    found = []
    for entry in entries:
        label = entry["path"]

        def owned(path):
            audit.require(
                path.startswith(label + "/") and ".." not in path.split("/"),
                label + ": source outside application: " + path,
            )
            return read(path)

        audit.require(entry["operations"], label + ": operations must be stated")
        for operation in entry["operations"]:
            kinds = [kind for kind in APPLICATION_KINDS if operation.get(kind)]
            audit.require(len(kinds) == 1, label + ": one operation source")
            kind = kinds[0]
            text = owned(operation["source"])
            if kind == "library":
                plain = code_text(text)
                called = {
                    identity
                    for identity, module, alias in FUNCTION_IMPORT.findall(text)
                    if identity in index and index[identity]["module"] == module
                    and calls(plain, alias)
                }
                for name in operation[kind]:
                    audit.require(name in called, label + ": missing library call " + name)
                continue
            if kind != "ids":
                text = code_text(text)
            for name in operation[kind]:
                pattern = APPLICATION_PATTERNS[kind].format(re.escape(name))
                audit.require(
                    re.search(pattern, text, re.MULTILINE),
                    "{}: {} not found: {}".format(label, kind, name),
                )
        for group in APPLICATION_QUOTES:
            audit.require(entry.get(group), label + ": " + group + " must be stated")
            for cited in entry[group]:
                quote = " ".join(cited["quote"].split())
                audit.require(
                    quote and quote in " ".join(owned(cited["source"]).split()),
                    "{}: {} quote not found: {}".format(label, group, quote),
                )
        imported = set()
        for path in sorted((audit.ROOT / label).rglob("*.spx")):
            if not path.name.startswith("."):
                imported.update(IMPORT.findall(read(str(path.relative_to(audit.ROOT)))))
        audit.require(imported <= set(statuses), label + ": module not in catalog")
        packages = [{"module": m, "status": statuses[m]} for m in sorted(imported)]
        found.append({**entry, "packages": packages})
    return found


def report(inventory=None, *, module=None, workflow=None, application_inventory=None):
    if application_inventory is None:
        application_inventory = audit.parse(APPLICATION_INVENTORY.read_bytes())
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
        "applications": applications(application_inventory, index),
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


def scope(row):
    """Summarize where a row's operations come from and their catalog status."""
    parts = ["{module} {status}".format(**entry) for entry in row["modules"]]
    if row["route"] != "package":
        parts.append("compiler operations (no catalog status)")
    return ", ".join(parts)


def package_scope(application):
    parts = ["{module} {status}".format(**entry) for entry in application["packages"]]
    return ", ".join(parts) or "none"


def link(path, label=None):
    target = posixpath.relpath(path, REPORT_DIRECTORY)
    return "[{}]({})".format(label or path, target)


def code(names):
    return ", ".join("`" + name + "`" for name in names)


def markdown(result):
    """Render the validated report with links relative to REPORT_DIRECTORY."""
    reference = result["reference"]
    combined = result["consumer"]
    lines = [
        "# Reference module comparison",
        "",
        "Generated by [reference_modules.py](reference_modules.py) with `--markdown`.",
        "Do not edit by hand. Catalog `{}`.".format(result["catalog"]),
        "",
        "Modules are those listed by [{name} {version}]({source}).".format(**reference),
        "The mapping is by purpose. It does not establish library or backend parity.",
        "This report checks names and sources but runs no gate, example or application.",
        "",
        "The [order intake](reference_workflow/src/core.spx) uses {}. Run {} to check {}.".format(
            link(combined["project"]), link(combined["driver"]),
            ", ".join(combined["targets"]),
        ),
        "",
        "## Status",
        "",
        "| Reference | Workflows | SEMAPRAX scope and status |",
        "| --- | --- | --- |",
    ]
    for row in result["rows"]:
        lines.append("| `{}` | {} | {} |".format(
            row["reference"], ", ".join(row["workflows"]), scope(row)
        ))
    lines += ["", "## Modules"]
    for row in result["rows"]:
        lines += ["", "### " + row["reference"], ""]
        for entry in row["modules"]:
            lines.append(
                "- Package `{}` is {} under `{}` for {}. See `{}` in the {}.".format(
                    entry["module"], entry["status"], entry["required_profile"],
                    code(entry["declared_targets"]), entry["gate"],
                    link(str(MATRIX.relative_to(audit.ROOT)), "execution matrix"),
                )
            )
        for operation in row["operations"]:
            names = operation.get("ids") or operation["builtins"]
            source = " (compiler, {})".format(link(operation["doc"])) if "doc" in operation else ""
            lines.append("- **{}** via {}{}".format(operation["need"], code(names), source))
        for path in row["example_files"]:
            lines.append("- See " + link(path))
        for gap in row["gaps"]:
            lines.append("- **Gap** — {}. See {}.".format(gap["missing"], link(gap["owner"])))
    lines += [
        "", "## Applications", "",
        "These applications exercise a subset of the catalog.",
        "Measurements and local checks are quoted from earlier local runs. They were",
        "not repeated for this report and do not describe the current revision.",
        "Open evidence lists what remains unmeasured, untested or unrecorded.",
    ]
    for entry in result["applications"]:
        lines += [
            "", "### " + entry["path"].rsplit("/", 1)[1], "",
            "- **Scope** — {}.".format(entry["scope"]),
            "- **Imported packages** — {}.".format(package_scope(entry)),
        ]
        for operation in entry["operations"]:
            kind = next(kind for kind in APPLICATION_KINDS if kind in operation)
            lines.append("- **{}** via {} ({}, {})".format(
                operation["need"], code(operation[kind]),
                APPLICATION_KINDS[kind], link(operation["source"]),
            ))
        for group, title in APPLICATION_QUOTES.items():
            for cited in entry[group]:
                lines.append('- **{}** — "{}" ({})'.format(
                    title, cited["quote"], link(cited["source"])
                ))
    lines += [
        "", "## Limits", "",
        "- Source checks are lexical. They do not prove that a call is reachable or ran.",
        "- Declared targets come from the catalog. Compiler operations",
        "  have no target list here.",
        "- The [order intake record](reference-workflow-macos.json) identifies the measured build.",
    ]
    return ("\n".join(lines) + "\n").encode()


def status_help():
    """Current status for --help, or the reason it cannot be stated."""
    try:
        result = report()
    except (ValueError, KeyError, TypeError, OSError) as exc:
        return "status unavailable: " + str(exc)
    lines = ["status in this checkout (no gate or application was run):"]
    lines += ["  {}: {}".format(row["reference"], scope(row)) for row in result["rows"]]
    lines += ["", "reference applications (limits: --markdown or --json):"]
    for entry in result["applications"]:
        lines.append("  {}: {}; library packages: {}".format(
            entry["path"], entry["scope"], package_scope(entry)
        ))
    return "\n".join(lines)


class Parser(argparse.ArgumentParser):
    def format_help(self):
        # Resolved only when help is shown, so other runs validate once.
        return super().format_help() + "\n" + status_help() + "\n"


def main():
    parser = Parser(description=__doc__, allow_abbrev=False)
    parser.add_argument("module", nargs="?", help="reference module, e.g. std/map")
    parser.add_argument("--workflow", choices=WORKFLOWS)
    output = parser.add_mutually_exclusive_group()
    output.add_argument("--json", action="store_true", help="full facts for tools")
    output.add_argument(
        "--markdown", action="store_true",
        help="report with links relative to " + REPORT_DIRECTORY,
    )
    args = parser.parse_args()
    try:
        result = report(module=args.module, workflow=args.workflow)
    except (ValueError, KeyError, TypeError, OSError) as exc:
        parser.error(str(exc))
    if args.json:
        reply = find_library.encode(result)
    else:
        reply = markdown(result) if args.markdown else render(result)
    sys.stdout.buffer.write(reply)


if __name__ == "__main__":
    main()
