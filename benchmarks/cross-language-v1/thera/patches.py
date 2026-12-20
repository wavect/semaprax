"""Replay full-buffer and byte-range project edits against a pinned session oracle."""

import incremental as inc
import resident
from incremental import encode, require

BASELINE = "sha256:023a3880bd66698368737d20576a4a31a7c6f1ed0ea7e950b3b5e6f03ab1fdd3"
BRIEF = (*resident.RESIDENT[:-1], "--brief", "--json")
MODES = ("full", "patch", "brief", "recovery", "readback")


def _baseline(source):
    raw = inc.read(inc.c.HERE / "workspace.json", 1 << 20)
    require(inc.c.digest(raw) == BASELINE, "resident oracle drift")
    prior = inc.live.check.parse_json(raw.decode())["resident"]
    require(
        prior["sources"] == {p: inc.c.digest(data) for p, data in source.items()}
        and prior["order"] == resident.ORDER,
        "project or trace changed",
    )
    return prior["resident"]


def _patches(control, core):
    # All offsets are byte positions in the last successful source. Even
    # the broken API proposal must reconstruct the exact old full-buffer probe.
    op = core.index(b"left + right") + len(b"left ")
    name = core.index(b"calculator.add") + len(b"calculator.")
    edits = {
        "same": [[op, "+", "+"]],
        "body": [[op, "+", "-"]],
        "repeat": [[op, "-", "-"]],
        "broken": [[name, "add", "sum"], [op, "-", "+"]],
        "stale": [[op, "-", "+"]],
    }
    source = core
    result = {}
    for step in resident.ORDER:
        full, report = control[step]
        row = {
            "schema": "semaprax.project-overlay-session.v2",
            "base_revision": full["base_revision"],
            "expected_revision": full["expected_revision"],
        }
        candidate = source
        if full["overlays"]:
            row["patches"] = [{"path": resident.CORE, "edits": edits[step]}]
            for offset, old, new in reversed(edits[step]):
                end = offset + len(old.encode())
                require(candidate[offset:end] == old.encode(), "stale byte range")
                candidate = candidate[:offset] + new.encode() + candidate[end:]
            require(
                full["overlays"]
                == [{"path": resident.CORE, "source": candidate.decode()}],
                "full and patch candidates differ",
            )
        elif full["close"]:
            row["close"] = full["close"]
            candidate = core
        if report["status"] == "verified":
            source = candidate
        if step == "retained":
            require(
                source != core and report["work"]["modules_parsed"] == 0,
                "rejection lost the edited cache",
            )
        result[step] = row
    require(source == core, "close did not restore original bytes")
    return result


def _summary(report):
    reply = {
        "schema": "semaprax.project-overlay-brief.v1",
        "digest": inc.c.digest(encode(report)),
    }
    for key in (
        "frame",
        "revision",
        "status",
        "reason",
        "changed",
        "active",
        "diagnostics",
        "total",
    ):
        if key in report:
            reply[key] = report[key]
    for key in ("seed_work", "work"):
        if key in report:
            reply[key] = {
                field: report[key][field]
                for field in (
                    "modules_parsed",
                    "modules_reused",
                    "modules_resolved",
                    "checked_HIR_reused",
                )
            }
    if report.get("cold"):
        require(report["cold"]["matched"] is True, "cold disagreement")
        reply["cold"] = True
    return reply


def _exchange(mode, control, patches, brief):
    compact = mode in ("brief", "recovery", "readback")
    args = BRIEF if compact else resident.RESIDENT
    requests, replies = [], []
    for step in resident.ORDER:
        original, full = control[step]
        requests.append(encode(original if mode == "full" else patches[step]))
        replies.append(encode(brief[step] if compact else full))
        if mode == "readback" or (mode == "recovery" and step == "broken"):
            requests.append(
                encode(
                    {
                        "schema": "semaprax.project-overlay-evidence.v1",
                        "frame": brief[step]["frame"],
                        "digest": brief[step]["digest"],
                    }
                )
            )
            replies.append(encode(full))
    return args, requests, replies


def _study(source, enc, invoke=None):
    control = _baseline(source)
    patches = _patches(control, source[resident.CORE])
    brief = {key: _summary(control[key][1]) for key in resident.ORDER}
    streams, costs = {}, {}
    for mode in MODES:
        args, requests, replies = _exchange(mode, control, patches, brief)
        sent, expected = b"".join(requests), b"".join(replies)
        if invoke is not None:
            measured = invoke(args, sent)
            require(measured == expected, f"{mode} changed a reply or its LF")
        streams[mode] = {
            "messages": len(requests),
            "stdin": inc.c.digest(sent),
            "stdout": inc.c.digest(expected),
        }
        # The command is visible once per process. Charge the complete receipts,
        # including the evidence requests and their returned full reports.
        requests[0] = inc.tool.wire(args, requests[0])
        costs[mode] = inc.f.totals(enc, (requests, replies))
    for unit in inc.w.UNITS:
        require(
            costs["patch"]["request"][unit] < costs["full"]["request"][unit]
            and costs["patch"]["reply"][unit] == costs["full"]["reply"][unit]
            and costs["brief"]["combined"][unit] < costs["patch"]["combined"][unit]
            and costs["brief"]["combined"][unit]
            < costs["recovery"]["combined"][unit]
            < costs["readback"]["combined"][unit],
            f"unexpected traffic for {unit}",
        )
    result = {
        "baseline": BASELINE,
        "order": resident.ORDER.copy(),
        "patches": patches,
        "brief": brief,
        "streams": streams,
        "costs": costs,
    }
    require(len(encode(result)) <= 100 << 10, "patch receipt exceeds budget")
    return result


def run(work, tools, enc):
    require(not list(work.iterdir()), "range probe requires empty scratch")
    source = resident._sources()

    def invoke(args, wire):
        # The API and stale controls intentionally make exit status 1 sticky.
        raw = inc.tool.invoke(tools["compiler"], work, args, wire, 1)
        for path, data in source.items():
            require(inc.read(work / path, 4096) == data, "overlay modified project")
        return raw

    (work / "src").mkdir()
    try:
        for path, raw in source.items():
            (work / path).write_bytes(raw)
        result = _study(source, enc, invoke)
    finally:
        for path in resident.FILES:
            (work / path).unlink(missing_ok=True)
        (work / "src").rmdir()
    require(not list(work.iterdir()), "unexpected project artifacts")
    return result


def verify(result):
    """Rebuild the oracle messages, SHA-256 bindings and costs offline."""
    expected = _study(resident._sources(), inc.c.encoders())
    require(encode(result) == encode(expected), "range exchange receipt drift")
