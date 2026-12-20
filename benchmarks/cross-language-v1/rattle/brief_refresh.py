"""Measure both sides of brief workspace exchanges against exact service replies."""

import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parent))
from repair_context.common import PINNED_TOKENIZERS, TokenCounter  # noqa: E402
from rattle.common import canonical, is_hex64, parse, require, sha256  # noqa: E402
from rattle.edit_matrix import fixture  # noqa: E402
from rattle.edit_tokens import recount  # noqa: E402
from rattle.receipt_identity import verify_receipt  # noqa: E402
from rattle.refresh import compiler_hash  # noqa: E402
from rattle.service_io import Client, remaining  # noqa: E402

SCHEMA = "semaprax.brief-refresh-cost.v1"
CONTROL = ROOT / "local-edit-tokens.json"
ENCODINGS = ("o200k_base", "cl100k_base")
EVENTS = ("open", "malformed", "valid", "stale", "recovery")
ACCEPTED = ("valid", "recovery")


def wire(value):
    return json.dumps(value).encode() + b"\n"


def request(serial, method, params):
    return dict(jsonrpc="2.0", method="workspace/" + method, id=serial, params=params)


@contextmanager
def service(compiler, project, *, mcp=False):
    with subprocess.Popen(
        [compiler, "service", project] + (["--mcp"] if mcp else []),
        env={"LC_ALL": "C"},
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        bufsize=0,
    ) as proc:
        try:
            client = Client(proc)
            yield client
            proc.stdin.close()
            require(proc.wait(timeout=10) == 0, "service_exit")
            client.finish()
        finally:
            if proc.poll() is None:
                proc.kill()


def exchange(client, req):
    # Reserve separate RPC ids for evidence reads so both edit streams keep
    # their original ids. Only one call is outstanding on either connection.
    require(not client.pending, "pending_exchange")
    client.serial = req["id"] - 1
    ticket = client.send(req["method"], req["params"])
    raw = client.frames.read(ticket.deadline)
    remaining(ticket.deadline)
    require(
        client.pending.popleft() is ticket and client.last_request == wire(req), "unexpected_request"
    )
    return dict(request=client.last_request.decode(), response=raw.decode())


def frame(record, req):
    require(
        set(record) == {"request", "response"} and record["request"].encode() == wire(req),
        "changed_request",
    )
    raw = record["response"].encode()
    require(raw.count(b"\n") == 1 and raw.endswith(b"\n"), "reply_framing")
    reply = parse(raw)
    require(
        isinstance(reply, dict)
        and reply.get("jsonrpc") == "2.0"
        and type(reply.get("id")) is int
        and reply["id"] == req["id"],
        "reply_identity",
    )
    return reply


def success(reply):
    require(
        set(reply) == {"jsonrpc", "id", "result"} and type(reply["result"]) is dict, "missing_result"
    )
    return reply["result"]


def status(revision, receipt=None):
    return dict(
        schema="semaprax.workspace-status-brief.v1",
        authority=False,
        opened=True,
        workspace_revision=revision,
        last_receipt_digest=receipt,
    )


def inputs(control):
    yield "open", request(1, "open", {}), request(1, "open-brief", {})
    for event in control["events"]:
        ordinary = parse(event["edit_request"]["frame"].encode())
        yield (
            event["event"],
            ordinary,
            request(ordinary["id"], "refresh-edits-brief", ordinary["params"]),
        )


def measure(compiler, root, control):
    project, _ = fixture(root, control["callers"])
    subprocess.run([compiler, "fmt", project], check=True, timeout=30, stdout=subprocess.DEVNULL)
    original = {p.name: p.read_bytes() for p in project.iterdir()}
    require(
        original
        == {
            k: v.encode()
            for k, v in {**control["sources"], "semaprax.toml": control["manifest"]}.items()
        },
        "fixture_drift",
    )
    calls = {}
    with service(compiler, project) as full, service(compiler, project) as brief:
        for name, left, right in inputs(control):
            pair = calls[name] = {"full": exchange(full, left), "brief": exchange(brief, right)}
            if name in ACCEPTED:
                ack = success(frame(pair["brief"], right))
                # Both reads are measured separately. A client with an
                # acknowledgement needs only the second to get the details.
                pair["status"] = exchange(brief, request(10 + left["id"], "status-brief", {}))
                pair["lookup"] = exchange(
                    brief,
                    request(
                        20 + left["id"],
                        "refresh-receipt",
                        dict(
                            expected_workspace_revision=ack["workspace_revision"],
                            receipt_digest=ack["receipt_digest"],
                        ),
                    ),
                )
    require(original == {p.name: p.read_bytes() for p in project.iterdir()}, "fixture_modified")
    verify_calls(calls, control)
    return calls


def verify_calls(calls, control):
    require(set(calls) == set(EVENTS), "exchange_inventory")
    for name, left, right in inputs(control):
        pair = calls[name]
        expected_keys = {"full", "brief"} | ({"lookup", "status"} if name in ACCEPTED else set())
        require(set(pair) == expected_keys, "incomplete_pair")
        full = frame(pair["full"], left)
        brief = frame(pair["brief"], right)
        raw = pair["full"]["response"].encode()
        if name == "open":
            require(sha256(raw) == control["opening_sha256"], "changed_open")
            opened = success(full)
            verify_receipt(opened)
            require(opened["workspace_revision"] == control["initial_revision"], "open_revision")
            require(
                canonical(success(brief)) == canonical(status(opened["workspace_revision"])),
                "opening_ack",
            )
            continue
        prior = control["events"][left["id"] - 2]
        require(raw == prior["response"]["frame"].encode(), "changed_result")
        if name not in ACCEPTED:
            require(
                "error" in full and pair["brief"]["response"] == pair["full"]["response"],
                "changed_refusal",
            )
            continue
        complete = success(full)
        verify_receipt(complete, base=left["params"]["expected_workspace_revision"])
        rev = complete["workspace_revision"]
        digest = complete["payload"]["receipt_digest"]
        ack = dict(
            schema="semaprax.workspace-refresh-brief.v1",
            authority=False,
            workspace_revision=rev,
            receipt_digest=digest,
            generation_reused=complete["payload"]["generation_reused"],
        )
        require(canonical(success(brief)) == canonical(ack), "wrong_ack")
        saved = success(frame(pair["status"], request(10 + left["id"], "status-brief", {})))
        require(canonical(saved) == canonical(status(rev, digest)), "lost_ack")
        lookup = request(
            20 + left["id"],
            "refresh-receipt",
            dict(expected_workspace_revision=rev, receipt_digest=digest),
        )
        recovered = success(frame(pair["lookup"], lookup))
        require(canonical(recovered) == canonical(complete), "receipt_drift")


def costs(calls, counter):
    out = {}
    for unit in ("bytes", *ENCODINGS):

        def count(text):
            raw = text.encode()
            return len(raw) if unit == "bytes" else counter.count(raw, unit)

        out[unit] = {
            name: {arm: [count(pair["request"]), count(pair["response"])] for arm, pair in rows.items()}
            for name, rows in calls.items()
        }
    return out


def totals(rows):
    full, brief = [sum(sum(rows[name][arm]) for name in EVENTS) for arm in ("full", "brief")]
    reads = sum(sum(rows[name]["lookup"]) for name in ACCEPTED)
    valid = rows["valid"]
    saving = sum(valid["full"]) - sum(valid["brief"])
    lookup = sum(valid["lookup"])
    statuses = sum(sum(rows[name]["status"]) for name in ACCEPTED)
    return dict(
        full=full,
        brief=brief,
        brief_with_both_lookups=brief + reads,
        brief_with_both_recoveries=brief + reads + statuses,
        valid_saving=saving,
        valid_lookup=lookup,
        break_even_per_100=max(0, min(100, 100 * saving // lookup)),
    )


def validate(record, control_bytes, counter):
    require(
        record["schema"] == SCHEMA
        and record["publication_authority"] is False
        and record["control_sha256"] == sha256(control_bytes)
        and is_hex64(record["compiler_sha256"])
        and len(record["compiler_sha256"]) == 64
        and record["tokenizers"] == PINNED_TOKENIZERS,
        "invalid_record",
    )
    controls = parse(control_bytes)
    recount(controls, counter)
    require([c["callers"] for c in record["cases"]] == [1, 100], "callers")
    for case, control in zip(record["cases"], controls["cases"], strict=True):
        verify_calls(case["calls"], control)
        measured = costs(case["calls"], counter)
        require(canonical(case["costs"]) == canonical(measured), "changed_costs")
        require(
            canonical(case["totals"]) == canonical({k: totals(v) for k, v in measured.items()}),
            "changed_totals",
        )


def run(compiler, control_bytes, counter):
    controls = parse(control_bytes)
    recount(controls, counter)
    identity = compiler_hash(compiler)
    cases = []
    with tempfile.TemporaryDirectory() as tmp:
        for control in controls["cases"]:
            calls = measure(compiler, Path(tmp), control)
            measured = costs(calls, counter)
            cases.append(
                dict(
                    callers=control["callers"],
                    calls=calls,
                    costs=measured,
                    totals={k: totals(v) for k, v in measured.items()},
                )
            )
    require(identity == compiler_hash(compiler), "compiler_changed")
    record = dict(
        schema=SCHEMA,
        compiler_sha256=identity,
        control_sha256=sha256(control_bytes),
        tokenizers=PINNED_TOKENIZERS,
        publication_authority=False,
        cases=cases,
    )
    validate(record, control_bytes, counter)
    return record


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    option = parser.add_mutually_exclusive_group(required=True)
    option.add_argument("--compiler", type=Path)
    option.add_argument("--recount", type=Path)
    args = parser.parse_args()
    control_bytes = CONTROL.read_bytes()
    counter = TokenCounter()
    if args.recount:
        data = parse(args.recount.read_bytes())
        validate(data, control_bytes, counter)
        for case in data["cases"]:
            print(case["callers"], case["totals"])
    else:
        print(
            json.dumps(
                run(args.compiler.resolve(strict=True), control_bytes, counter),
                indent=2,
                sort_keys=True,
                ensure_ascii=False,
            )
        )
