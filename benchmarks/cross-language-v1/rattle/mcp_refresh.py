"""Price one real MCP edit, including initialization, discovery and optional recovery."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parent))
from repair_context.common import PINNED_TOKENIZERS, TokenCounter  # noqa: E402
from rattle.brief_refresh import CONTROL, costs, exchange, frame, service, success, validate, wire  # noqa: E402
from rattle.common import canonical, is_hex64, parse, require, sha256  # noqa: E402
from rattle.edit_matrix import fixture  # noqa: E402
from rattle.refresh import compiler_hash  # noqa: E402

REFERENCE = ROOT / "local-brief-refresh.json"
SCHEMA = "semaprax.mcp-refresh-cost.v1"
VERSION = "2025-11-25"
ADDED = ["workspace__status_brief", "workspace__refresh_edits_brief", "workspace__refresh_receipt"]
ARMS = ["previous", "full", "brief", "scoped"]
BRIEF = ("brief", "scoped")


def rpc(serial, method, params):
    return dict(jsonrpc="2.0", method=method, id=serial, params=params)


INIT = rpc(
    1,
    "initialize",
    dict(protocolVersion=VERSION, capabilities={}, clientInfo=dict(name="cost", version="1")),
)
SELECTION = {"semaprax.edit-tools.v1": {"only": True}}
SCOPED_INIT = rpc(1, "initialize", dict(INIT["params"], capabilities={"experimental": SELECTION}))
READY = wire(dict(jsonrpc="2.0", method="notifications/initialized"))
LIST = rpc(2, "tools/list", {})


def tool(serial, name, arguments):
    return rpc(serial, "tools/call", dict(name="workspace__" + name, arguments=arguments))


def inner(record, req):
    result = success(frame(record, req))
    require(set(result) == {"content", "isError"} and result["isError"] is False, "tool_refusal")
    parts = result["content"]
    require(
        type(parts) is list
        and len(parts) == 1
        and set(parts[0]) == {"type", "text"}
        and parts[0]["type"] == "text",
        "tool_content",
    )
    envelope = parse(parts[0]["text"].encode())
    require(
        envelope.get("jsonrpc") == "2.0" and type(envelope.get("id")) is int and envelope["id"] == 0,
        "inner_id",
    )
    return success(envelope)


def references(archive):
    calls = archive["cases"][1]["calls"]
    params = parse(calls["valid"]["full"]["request"].encode())["params"]
    values = [success(parse(calls["valid"][arm]["response"].encode())) for arm in ("full", "brief")]
    initial = success(parse(calls["open"]["brief"]["response"].encode()))
    return params, initial, *values


def lookup(ack):
    return tool(
        5,
        "refresh_receipt",
        dict(
            expected_workspace_revision=ack["workspace_revision"], receipt_digest=ack["receipt_digest"]
        ),
    )


def capture(compiler, project, arm, params):
    brief = arm in BRIEF
    suffix = "_brief" if brief else ""
    with service(compiler, project, mcp=True) as client:
        rows = {"initialize": exchange(client, SCOPED_INIT if arm == "scoped" else INIT)}
        require(os.write(client.input, READY) == len(READY), "short_notification")
        rows["initialized"] = {"request": READY.decode(), "response": ""}
        rows["list"] = exchange(client, LIST)
        rows["status"] = exchange(client, tool(3, "status" + suffix, {}))
        req = tool(4, "refresh_edits" + suffix, params)
        rows["edit"] = exchange(client, req)
        if brief:
            rows["lookup"] = exchange(client, lookup(inner(rows["edit"], req)))
    return rows


def check(rows, archive):
    params, initial, full, ack = references(archive)
    require(set(rows) == set(ARMS), "mcp_arms")
    catalogues = {}
    for arm in ARMS:
        brief = arm in BRIEF
        suffix = "_brief" if brief else ""
        trace = rows[arm]
        names = {"initialize", "initialized", "list", "status", "edit"}
        require(set(trace) == (names | {"lookup"} if brief else names), "mcp_inventory")
        hello = success(frame(trace["initialize"], SCOPED_INIT if arm == "scoped" else INIT))
        require(
            hello.get("protocolVersion") == VERSION
            and hello["capabilities"]["tools"]["listChanged"] is False,
            "mcp_version",
        )
        selection = hello["capabilities"].get("experimental")
        require(
            canonical(selection) == canonical(SELECTION if arm == "scoped" else None),
            "selection_mismatch",
        )
        require(trace["initialized"] == {"request": READY.decode(), "response": ""}, "notification")
        listed = success(frame(trace["list"], LIST))
        require(set(listed) == {"tools"}, "catalogue")
        tools = listed["tools"]
        by_name = {t["name"]: t for t in tools}
        require(
            len(tools) == len(by_name)
            and {"workspace__status" + suffix, "workspace__refresh_edits" + suffix} <= by_name.keys(),
            "tools_missing",
        )
        catalogues[arm] = tools
        status = inner(trace["status"], tool(3, "status" + suffix, {}))
        if brief:
            require(canonical(status) == canonical(initial), "mcp_brief_status")
        else:
            require(
                status["workspace_revision"] == initial["workspace_revision"]
                and status["authority"] is False
                and status["payload"]["opened"] is True,
                "mcp_status",
            )
        actual = inner(trace["edit"], tool(4, "refresh_edits" + suffix, params))
        require(canonical(actual) == canonical(ack if brief else full), "mcp_result")
        if brief:
            require(canonical(inner(trace["lookup"], lookup(actual))) == canonical(full), "mcp_recovery")
    require(rows["brief"]["list"] == rows["full"]["list"], "discovery_drift")
    current = catalogues["full"]
    require(canonical(catalogues["scoped"]) == canonical(current[-len(ADDED) :]), "scoped_inventory")
    for step in ("edit", "lookup", "status"):
        require(rows["brief"][step] == rows["scoped"][step], "scoped_behavior")

    require(
        canonical(current[: -len(ADDED)]) == canonical(catalogues["previous"])
        and [t["name"] for t in current[-len(ADDED) :]] == ADDED,
        "tool_delta",
    )


def totals(metrics):
    result = {}
    for unit, arms in metrics.items():

        def cost(arm, key):
            return sum(arms[arm][key])

        result[unit] = {
            arm: dict(
                discovery=cost(arm, "list"),
                edit=cost(arm, "edit"),
                start=sum(cost(arm, key) for key in ("initialize", "initialized", "list", "status")),
                lookup=cost(arm, "lookup") if arm in BRIEF else 0,
            )
            for arm in ARMS
        }
    return result


def verify(record, reference, counter):
    require(
        record["schema"] == SCHEMA
        and record["publication_authority"] is False
        and record["reference_sha256"] == sha256(reference)
        and record["tokenizers"] == PINNED_TOKENIZERS,
        "mcp_schema",
    )
    hashes = record["compiler_sha256"]
    require(
        set(hashes) == {"previous", "candidate"}
        and all(is_hex64(h) and len(h) == 64 for h in hashes.values())
        and len(set(hashes.values())) == 2,
        "mcp_hashes",
    )
    check(record["calls"], parse(reference))
    measured = costs(record["calls"], counter)
    require(
        canonical(record["costs"]) == canonical(measured)
        and canonical(record["totals"]) == canonical(totals(measured)),
        "mcp_costs",
    )


def measure(exes, reference, counter):
    hashes = {k: compiler_hash(v) for k, v in exes.items()}
    params, _, _, _ = references(parse(reference))
    with tempfile.TemporaryDirectory() as work:
        project, _ = fixture(Path(work), 100)
        subprocess.run(
            [exes["candidate"], "fmt", project], check=True, timeout=30, stdout=subprocess.DEVNULL
        )

        def snapshot():
            return {p.name: p.read_bytes() for p in project.iterdir()}

        before = snapshot()
        rows = {}
        for arm in ARMS:
            exe = exes["previous" if arm == "previous" else "candidate"]
            rows[arm] = capture(exe, project, arm, params)
            require(snapshot() == before, "mcp_project_changed")
    require(hashes == {k: compiler_hash(v) for k, v in exes.items()}, "mcp_compiler_changed")
    measured = costs(rows, counter)
    return dict(
        schema=SCHEMA,
        publication_authority=False,
        compiler_sha256=hashes,
        reference_sha256=sha256(reference),
        tokenizers=PINNED_TOKENIZERS,
        calls=rows,
        costs=measured,
        totals=totals(measured),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--candidate", type=Path)
    parser.add_argument("--recount", type=Path)
    args = parser.parse_args()
    if not (
        (args.recount and not (args.baseline or args.candidate))
        or (args.baseline and args.candidate and not args.recount)
    ):
        parser.error("provide either --recount or both --baseline and --candidate")
    reference = REFERENCE.read_bytes()
    counter = TokenCounter()
    validate(parse(reference), CONTROL.read_bytes(), counter)
    if args.recount:
        record = parse(args.recount.read_bytes())
    else:
        record = measure(
            dict(
                previous=args.baseline.resolve(strict=True),
                candidate=args.candidate.resolve(strict=True),
            ),
            reference,
            counter,
        )
    verify(record, reference, counter)
    print(
        json.dumps(
            record["totals"] if args.recount else record, indent=2, sort_keys=True, ensure_ascii=False
        )
    )
