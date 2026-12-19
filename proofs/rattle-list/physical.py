"""Private observation copies only. Never publish or time the instrumented copies."""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess


def _check(ok, reason):
    if not ok:
        raise ValueError(reason)


def _run(args, work, *, success=True):
    run = subprocess.run(args, cwd=work, env={"PATH": os.defpath, "TMPDIR": str(work)},
                         capture_output=True, timeout=60, text=True)
    if success:
        _check(run.returncode == 0, f"observation failed: {run.stderr[:300]}")
    return run


def native(work, clang, level, result):
    original = (work / f"native{level}.c").read_text()
    anchor = "static __attribute__((unused)) void spx_list_release(struct spx_context *ctx) {"
    _check(original.count(anchor) == 1 and original.count("free(node);") == 1,
           "unrecognized list allocator")
    # There is no free before the single root release. Traverse the actual
    # allocation chain independently of the tail links of the returned list.
    probe = r"""
    size_t cells = 0;
    for (struct spx_list_node *p = ctx->list_nodes; p; p = p->allocated_next)
        ++cells;
    fprintf(stderr, "OBS %zu %zu", cells, sizeof(struct spx_list_node));
    for (struct spx_list_node *p = ctx->list_nodes; p; p = p->tail)
        fprintf(stderr, " %lld", (long long)p->head);
    fputc('\n', stderr);
"""
    code = "#include <stdio.h>\n" + original.replace(anchor, anchor + probe)
    src, exe = work / "observed.c", work / "observed"
    src.write_text(code)
    _run([clang, level, src, "-o", exe], work)
    ok = result["status"] == "returned"
    run = _run([exe], work, success=ok)
    _check(bool(run.returncode) != ok, "observed native disposition changed")
    if ok:
        _check(int(run.stdout.strip()) == result["value"], "observed native result changed")
    rows = [s for s in run.stderr.splitlines() if s.startswith("OBS ")]
    if not rows and not ok:
        return None
    _check(len(rows) == 1, "expected one list release")
    cells, width, *vector = map(int, rows[0].split()[1:])
    return cells, width, vector


def wasm(work, node, result):
    data = (work / "wasm/app.wasm").read_bytes()
    # Restrict to the reviewed closed-list emission with one private memory,
    # four globals and exactly one public function. Only section 7 changes.
    pos, entries = 8, {}
    while pos < len(data):
        start, kind, pos = pos, data[pos], pos + 1
        length = shift = 0
        while True:
            byte = data[pos]
            pos += 1
            length |= (byte & 127) << shift
            if byte < 128:
                break
            shift += 7
            _check(shift <= 28, "bad section size")
        _check(pos+length <= len(data) and kind not in entries, "ambiguous section")
        entries[kind] = (start, pos+length, data[pos:pos+length])
        pos += length
    _check(entries[5][2] == bytes([1, 0, 1]) and entries[6][2] ==
           bytes.fromhex("04 7f01418080040b 7f0141000b 7f0141000b 7f01418080040b"),
           "unknown memory or heap layout")
    begin, end, exports = entries[7]
    _check(exports[:-1] == b"\x01\x0dsemaprax_main\x00", "unexpected exports")
    payload = b"\x03" + exports[1:] + b"\x04heap\x03\x03\x03mem\x02\x00"
    copy = work / "observation.wasm"
    copy.write_bytes(data[:begin] + bytes([7,len(payload)]) + payload + data[end:])
    proc = _run([node, Path(__file__).with_name("heap.mjs"), copy], work)
    obs = json.loads(proc.stdout)
    ok = result["status"] == "returned"
    _check(obs["ok"] == ok, "observed Wasm disposition changed")
    if ok:
        _check(int(obs["value"]) == result["value"], "observed Wasm result changed")
    return obs["cells"], 16, [int(v) for v in obs["values"]]


def observe(work, bench, backend, result, values, implementation):
    if backend == "interpreter" or result["status"] in {"build_refused", "timeout", "runner_error"}:
        return
    record = (wasm(work, bench.node, result) if backend == "wasm" else
              native(work, bench.clang, backend.removeprefix("native"), result))
    if record is None:
        return
    total, width, actual = record
    result["physical"] = {"peak_live_nodes": total, "total_nodes": total, "bytes_per_node": width}
    if result["status"] == "returned":
        expected = values if implementation == "control" else list(reversed(values))
        _check(actual == expected, f"complete list mismatch in {backend} for {work.name}")
        result["physical"]["vector_elements_checked"] = len(expected)
