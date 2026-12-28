"""Measure effectful, contracted source histories over the existing line transports."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(HERE))
from measure import client, m, r, require  # noqa: E402
import contract_execution  # noqa: E402
import contract_inputs  # noqa: E402

resident = client.resident
UNITS = ("bytes", *m.PINNED_TOKENIZERS)
NAMES = ("nested", "broken", "exits", "tail", "twice")
COMMAND = b'python3 -IB scripts/source_lines/check.py --compiler "$SPX" --scratch "$SSD_TMP"\n'


def difference(counter, whole, prefix):
    """Marginal cost, including any token boundaries that changed."""
    a, b = m.cost(counter, whole), m.cost(counter, prefix)
    return {k: a[k] - b[k] for k in UNITS}


def split_payload(payload):
    # Include the one-byte tag in each header. For P, keep the closing
    # envelope bracket in the body so the two slices exactly concatenate.
    if payload.startswith(b"R"):
        return payload[:1], payload[1:]
    if payload.startswith(b"D"):
        header, lf, body = payload.partition(b"\n")
        require(lf, "dictionary header")
        return header + lf, body
    require(payload.startswith(b"P"), "unknown source tag")
    fields = resident.decode(payload[1:])
    header = b"P" + resident.encode(fields[:3])[:-2] + b","
    require(payload.startswith(header), "line packet header")
    return header, payload[len(header):]


def prepare(counter, name, states, plan):
    require(len(states) == (3 if name == "nested" else 2), "unexpected history")
    expected, frames = resident.prepare(states[0], plan)
    require(expected == states, "edit plan does not reconstruct the history")
    by_token = {}
    seen = {}
    for token in m.PINNED_TOKENIZERS:
        choices = client.alternatives(states[0], plan, counter, token)
        require({"raw", "packet"} <= choices.keys(), "missing baseline")
        modes = {}
        for mode, request in choices.items():
            if request not in seen:
                base, edits = client.split(request)
                require(edits == plan and base == states[0], "changed input")
                require(resident.prepare(base, edits) == (expected, frames), "frame drift")
                payload = request[len(plan):]
                header, body = split_payload(payload)
                require(plan + header + body == request, "incomplete accounting")
                info = {
                    "request": m.cost(counter, request),
                    "header": m.cost(counter, header),
                    "body": m.cost(counter, body),
                }
                if name == "nested":
                    first = resident.encode(resident.decode(plan)[:-1])
                    before = first + payload
                    require(resident.prepare(*client.split(before))[0] == states[:-1],
                            "retry prefix drift")
                    info["retry_request_delta"] = difference(counter, request, before)
                seen[request] = info
            modes[mode] = seen[request]
        best = min(choices, key=lambda mode: modes[mode]["request"][token])
        require(client.encode(states[0], plan, counter, token) == choices[best],
                "sender chose a different request")
        by_token[token] = {"selected": best, "modes": modes}
    return expected, frames, by_token


def trial(compiler, scratch, counter, name, states, plan):
    reconstructed, frames, by_token = prepare(counter, name, states, plan)
    # Every wire now has the exact same base, canonical plan and ordered IPC
    # frames. Run the shared receiver once, including the repeated retry state.
    status, reply = resident.run_supplied(compiler, reconstructed[0], scratch, plan, False)
    lines = reply.splitlines(keepends=True)
    require(status == 0 and len(lines) == len(reconstructed), "static check failed")
    require(all(resident.brief_line(line) == 0 for line in lines), "unexpected refusal")
    roles = ["base", "wrong_body", "retry"] if name == "nested" else ["base", "comment"]
    rounds = []
    changes = resident.decode(plan)[1:]
    for i, role in enumerate(roles):
        row = dict(role=role, source=m.cost(counter, reconstructed[i]),
                   local_frame=m.cost(counter, frames[i]), reply=m.cost(counter, lines[i]))
        if i:
            row["edits"] = m.cost(counter, resident.encode(changes[i - 1])[:-1])
        rounds.append(row)
    result = dict(name=name, plan=m.cost(counter, plan), reply=m.cost(counter, reply),
                  rounds=rounds, alternatives=by_token)
    if name == "nested":
        result["retry_reply_delta"] = difference(counter, reply, b"".join(lines[:-1]))
    result["evidence"] = contract_execution.observe(compiler, scratch, name, reconstructed)
    return result


def summarize(rows, command, token):
    # The dictionary is optional. Never report a partial corpus as its total.
    totals = {}
    for mode in ("raw", "packet", "dictionary", "selected"):
        requests = []
        for row in rows:
            choice = row["alternatives"][token]
            key = choice["selected"] if mode == "selected" else mode
            if key not in choice["modes"]:
                break
            requests.append(choice["modes"][key]["request"])
        else:
            totals[mode] = {
                k: sum(r[k] + row["reply"][k] + command[k]
                       for r, row in zip(requests, rows, strict=True))
                for k in ("bytes", token)
            }
    return totals


def run(compiler, scratch):
    resident.regular(compiler)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = [
        Path(__file__).resolve(), HERE / "measure.py", HERE / "contract_inputs.py",
        HERE / "contract_execution.py", ROOT / "scripts/token_measurement.py",
        HERE.parents[1] / "repair_context/common.py", HERE.parents[1] / "kodo/measure_source.py",
        *(Path(mod.__file__) for mod in (
            client, client.packet, client.literals, resident, r, r.edits, r.edits.client,
            m, m.ladder,
        )),
    ]

    def pins():
        return {"compiler": m.ladder.file_sha(compiler),
                **{str(p.relative_to(ROOT)): m.ladder.file_sha(p) for p in files}}

    tools = pins()
    counter = m.TokenCounter()
    identities = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    require(all(i["package_version"] == "0.12.0" for i in identities), "tokenizer drift")
    histories = contract_inputs.histories()
    require(histories.keys() == set(NAMES), "fixture inventory")
    rows = []
    for name in NAMES:
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            rows.append(trial(compiler, Path(root), counter, name, *histories[name]))
    require(pins() == tools, "tool drift")
    command = m.cost(counter, COMMAND)
    return dict(
        schema="semaprax.contract-transfer.v1", tools=tools, tokenizers=identities,
        command=command, command_text=COMMAND.decode(), check_sessions=len(rows), rows=rows,
        totals={t: summarize(rows, command, t) for t in m.PINNED_TOKENIZERS},
        accounting="Per history: one normalized receiver command with LF, one complete "
        "request (plan LF, tagged header, body), one complete brief response. "
        "Only whole frames enter totals. Component counts are standalone. Retry "
        "deltas compare whole frames with and without the last planned round. "
        "No interactive retry or model instructions. Local compiler IPC, reconstructed "
        "source and independent graph and execution observations are reported separately "
        "and excluded. Identical frames share one check session across all transports.",
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.compiler, args.scratch), sort_keys=True,
                     separators=(",", ":"), allow_nan=False))
