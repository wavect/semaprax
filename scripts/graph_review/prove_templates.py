"""Prove equality-only generic templates without specializing them."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import locked_template
import parametric
import prove_body
import regression
import review
from regression import require


def tool_ids():
    tools = prove_body.tool_ids()
    for module in (locked_template, parametric, sys.modules[__name__]):
        path = Path(module.__file__).resolve()
        tools["review"][path.name] = regression.file_digest(path)
    return tools


def generate(compiler, source):
    tools = tool_ids()
    data = review.read(source, review.MAX_SOURCE)
    result = _prove(compiler, data, tools)
    require(
        review.read(source, review.MAX_SOURCE) == data
        and regression.file_digest(compiler) == result["input"]["compiler"]
        and tool_ids() == tools,
        "source or tool drift",
    )
    return result


def generate_locked(compiler, manifest, package, selected):
    require(package and selected, "select a package and a template ID")
    tools = tool_ids()
    binary = regression.file_digest(compiler)
    data, binding = locked_template.snapshot(compiler, manifest, package)
    result = _prove(compiler, data, tools, selected, binding, binary)
    require(
        locked_template.snapshot(compiler, manifest, package) == (data, binding)
        and regression.file_digest(compiler) == binary
        and tool_ids() == tools,
        "project, source or tool drift",
    )
    result.update(
        schema="semaprax.locked-template-proof.v1",
        project=binding,
        selection=selected,
        scope="provider_template",
        equality="nonempty_equivalence_relations",
        execution="not_checked",
    )
    return result


def _prove(compiler, data, tools, selected=None, binding=None, expected=None):
    raw, binary = review.compile_snapshot(compiler, data, expected)
    graph = review.decode(raw)
    require(
        type(graph) is dict
        and graph.get("schema") in ("semaprax.graph.v14", "semaprax.graph.v34")
        and graph.get("view") == {"kind": "module"}
        and type(graph.get("nodes")) is list
        and len(graph["nodes"]) <= 10000,
        "expected template module graph",
    )
    seen, templates, instances = set(), {}, []
    for node in graph["nodes"]:
        require(
            type(node) is dict
            and type(node.get("id")) is str
            and node["id"]
            and node["id"] not in seen,
            "invalid node identity",
        )
        seen.add(node["id"])
        if node.get("kind") == "function_template":
            require(
                node.get("persistent") is True
                and node.get("identity_origin") == "explicit",
                "template identity required",
            )
            templates[node["id"]] = node
        if node.get("kind") == "function_instance":
            require(
                graph["schema"] == "semaprax.graph.v34"
                and node.get("persistent") is False,
                "invalid instance",
            )
            instances.append(node)
    require(len(templates) <= prove_body.MAX_FUNCTIONS, "too many templates")
    used = {key: [] for key in templates}
    for node in instances:
        require(node.get("template") in used, "unknown template")
        used[node["template"]].append(node["id"])
    if selected is not None:
        require(
            graph["module"] == binding["package"]
            and graph["revision"] == binding["revision"],
            "provider graph mismatch",
        )
        require(
            selected in templates, "expected an explicit template ID from this provider"
        )
        templates = {selected: templates[selected]}
    rows = []
    for key, node in sorted(templates.items()):
        row = parametric.prove(node)
        row["instances"] = sorted(used[key])
        rows.append(row)
        require(len(review.encode(rows)) <= review.MAX_REPORT, "report limit")
    statuses = {row["status"] for row in rows}
    status = (
        "refuted"
        if "refuted" in statuses
        else "proved"
        if statuses == {"proved"}
        else "incomplete"
    )
    return dict(
        schema="semaprax.template-proof.v1",
        authority="none",
        status=status,
        input=dict(
            schema=graph["schema"],
            revision=graph["revision"],
            compiler=binary,
            graph=review.digest(raw),
            source=review.digest(data),
        ),
        tools=tools,
        templates=rows,
    )


def render(result, compact, budget, prior=None):
    require(
        type(budget) is int and 0 < budget <= review.MAX_REPORT, "invalid byte budget"
    )
    full = review.encode(result)
    require(
        len(full) <= review.MAX_REPORT and (prior is None or prior == full),
        "report limit or stale receipt",
    )
    wire = full
    if compact:
        summary = dict(
            schema="semaprax.compact-template-proof.v1",
            full=review.digest(full),
            status=result["status"],
            templates=result["templates"],
        )
        if "project" in result:
            summary.update(
                schema="semaprax.compact-locked-template-proof.v1",
                package=result["project"]["package"],
                subject=result["project"]["subject"],
                selection=result["selection"],
                scope=result["scope"],
                equality=result["equality"],
                execution=result["execution"],
            )
        wire = review.encode(summary)
    require(len(wire) <= budget, "response limit")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--source", type=Path)
    inputs.add_argument("--project", type=Path)
    parser.add_argument("--package")
    parser.add_argument("--template")
    for name in ("compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private absolute scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        if args.project is not None:
            result = generate_locked(
                args.compiler, args.project, args.package, args.template
            )
        else:
            require(
                args.package is None and args.template is None,
                "selection requires --project",
            )
            result = generate(args.compiler, args.source)
        sys.stdout.buffer.write(render(result, args.compact, args.max_bytes, prior))
        return prove_body.EXIT[result["status"]]
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as exc:
        print(f"Template verification refused. {exc}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
