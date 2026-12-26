"""Measure complete brief exchanges with and without the syntax-v1 candidate."""

import argparse
from collections import Counter
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from contracts import (  # noqa: E402
    COMMAND, NAMES, ROOT, client, contract_inputs, m, require, resident,
)

PINS = {
    "contracts.json": "e7a1c6034b568d5e393b34144b857a6517daad5f67cf3f5a30727dd3b1b9da6f",
    "examples.json": "0465eff5f305015ca2341550ae0e5642b24e7c8cce1b93b71da718dc030c0588",
    "syntax_examples.json": "dace6957b23c297a2213c3a6f2a0b00233ec6bd5e5a1e4b4cb9f332e625fbc97",
}
SENDER = b'python3 -IB scripts/source_lines/request.py --base "$BASE" --tokenizer "$TOKENIZER"'
FLAGS = {"prior": b"", "opt_in": b" --syntax-v1"}


def pinned(name):
    raw = (HERE / name).read_bytes()
    require(m.sha(raw) == "sha256:" + PINS[name], name + " drift")
    return json.loads(raw)


def examples():
    old, current = pinned("examples.json"), pinned("syntax_examples.json")
    require(len(old) == 34 and old.keys() == current.keys(), "example set changed")
    for name in sorted(current):
        base = resident.read_base(ROOT / name)
        require(m.sha(base) == current[name], name + " drift")
        comment = "// reviewed\n"
        plan = resident.encode([current[name], [[len(base), len(base), comment]]])
        yield name, [base, base + comment.encode()], plan


def requests(counter, token, states, plan, frames, saved):
    base = states[0]
    prior = client.alternatives(base, plan, counter, token)
    opted = client.alternatives(base, plan, counter, token, syntax_v1=True)
    require({"raw", "packet"} <= prior.keys() and "syntax" not in prior, "prior options")
    require({k: v for k, v in opted.items() if k != "syntax"} == prior, "changed fallback")
    if "syntax" in opted:
        require(opted["syntax"].startswith(plan + b"S"), "syntax tag")
    costs = {}
    for mode, wire in opted.items():
        decoded = client.split(wire)
        require(decoded == (base, plan), "different source or plan")
        require(resident.prepare(*decoded) == (states, frames), "different local IPC")
        costs[mode] = m.cost(counter, wire)
    selected = {}
    for variant, options in (("prior", prior), ("opt_in", opted)):
        best = min(options, key=lambda mode: costs[mode][token])
        sent = client.encode(base, plan, counter, token, syntax_v1=variant == "opt_in")
        require(sent == options[best], "sender choice drift")
        selected[variant] = best
    if saved is not None:
        before = saved["alternatives"][token]
        require(before["selected"] == selected["prior"], "prior winner drift")
        require({k: v["request"] for k, v in before["modes"].items()}
                == {k: costs[k] for k in prior}, "prior request drift")
    return dict(selected=selected, requests=costs)


def previous_reply(counter, saved, states, plan, frames):
    """The five archived exchanges have only canonical no-diagnostic brief lines."""
    require(saved["plan"] == m.cost(counter, plan), "archived plan drift")
    line = b"[0]\n"
    for row, source, ipc in zip(saved["rounds"], states, frames, strict=True):
        require(row["source"] == m.cost(counter, source), "archived source drift")
        require(row["local_frame"] == m.cost(counter, ipc), "archived IPC drift")
        require(row["reply"] == m.cost(counter, line), "archived line drift")
    reply = line * len(states)
    require(saved["reply"] == m.cost(counter, reply), "archived exchange drift")
    return reply


def trial(compiler, scratch, counter, name, states, plan, saved=None, reuse=False):
    expected, frames = resident.prepare(states[0], plan)
    require(expected == states, name + " edit drift")
    choices = {t: requests(counter, t, states, plan, frames, saved)
               for t in m.PINNED_TOKENIZERS}
    if reuse:
        reply = previous_reply(counter, saved, states, plan, frames)
    else:
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            _, reply = resident.run_supplied(compiler, states[0], Path(root), plan, False)
    lines = reply.splitlines(keepends=True)
    statuses = [resident.brief_line(line) for line in lines]
    require(len(lines) == len(states), name + " reply count")
    if saved is not None:
        require(not any(statuses), name + " unexpected contract fixture refusal")
    return dict(name=name, reused=reuse, statuses=statuses, choices=choices,
                unchanged_reply=all(line == lines[0] for line in lines),
                sources=list(map(m.sha, states)), plan=m.cost(counter, plan),
                ipc=list(map(m.sha, frames)), reply=m.cost(counter, reply))


def totals(rows, receiver, senders, token):
    result = {}
    for variant in FLAGS:
        choices = [r["choices"][token] for r in rows]
        modes = [c["selected"][variant] for c in choices]
        wires = [c["requests"][k] for c, k in zip(choices, modes, strict=True)]
        fields = ("bytes", token)
        request = {k: sum(w[k] for w in wires) for k in fields}
        reply = {k: sum(r["reply"][k] for r in rows) for k in fields}
        exchange = {k: request[k] + reply[k] + len(rows) * receiver[k] for k in fields}
        sender = senders[variant]["cost"]
        result[variant] = dict(
            selections=dict(Counter(modes)), requests=request, replies=reply,
            exchange=exchange,
            with_sender={k: exchange[k] + len(rows) * sender[k] for k in fields},
        )
    return result


def run(compiler, scratch):
    resident.regular(compiler)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    archive = pinned("contracts.json")
    require([r["name"] for r in archive["rows"]] == list(NAMES), "history inventory")
    old_tools = archive["tools"]
    paths = (set(old_tools) - {"compiler"}) | {
        str(Path(__file__).resolve().relative_to(ROOT)),
        str(Path(client.syntax.__file__).relative_to(ROOT)),
        "scripts/source_lines/request.py",
        *(str((HERE / name).relative_to(ROOT)) for name in PINS),
    }

    def pins():
        return {"compiler": m.ladder.file_sha(compiler),
                **{name: m.ladder.file_sha(ROOT / name) for name in sorted(paths)}}

    tools = pins()
    for key in old_tools.keys() - {"compiler", "scripts/source_lines/check.py"}:
        require(old_tools[key] == tools[key], "archived dependency drift: " + key)
    reuse = tools["compiler"] == old_tools["compiler"]
    counter = m.TokenCounter()
    identities = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    require(identities == archive["tokenizers"], "tokenizer drift")
    command = m.cost(counter, COMMAND)
    require(command == archive["command"], "receiver command drift")
    senders = {}
    for variant, flag in FLAGS.items():
        invocation = SENDER + flag + b"\n"
        senders[variant] = dict(text=invocation.decode(), cost=m.cost(counter, invocation))
    histories = contract_inputs.histories()
    require(histories.keys() == set(NAMES), "fixture inventory")
    groups = {
        "contracts": [trial(compiler, scratch, counter, row["name"], *histories[row["name"]],
                            saved=row, reuse=reuse) for row in archive["rows"]],
        "examples": [trial(compiler, scratch, counter, *case) for case in examples()],
    }
    require(pins() == tools, "tool drift")
    rows = groups["contracts"] + groups["examples"]
    return dict(
        schema="semaprax.syntax-transfer.v1", tools=tools, tokenizers=identities,
        command_text=COMMAND.decode(), command=command, senders=senders,
        check_sessions=sum(not row["reused"] for row in rows),
        reused_sessions=sum(row["reused"] for row in rows),
        brief_statuses={name: dict(Counter(str(status) for row in group
                                           for status in row["statuses"]))
                        for name, group in groups.items()},
        groups=groups,
        totals={name: {t: totals(group, command, senders, t) for t in m.PINNED_TOKENIZERS}
                for name, group in groups.items()},
        accounting="Each history charges the receiver command with LF, one full request "
        "(digest-bound edit plan with LF, tag and complete source payload), and one complete "
        "brief reply. Count each frame separately. Both selectors share identical decoded "
        "inputs and ordered compiler IPC. Contracts reuse #3182 replies only for matching "
        "compiler and checked hashes. Examples use the same 34 names with refreshed pins "
        "at 0e42c37d3 and one appended comment. with_sender additionally charges one local "
        "sender invocation per history including --syntax-v1 for opt-in. Excludes local IPC, "
        "environment setup, tools, tokenizer provisioning, instructions and runtime execution.",
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for arg in ("compiler", "scratch"):
        parser.add_argument("--" + arg, type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.compiler, args.scratch), sort_keys=True,
                     separators=(",", ":"), allow_nan=False))
