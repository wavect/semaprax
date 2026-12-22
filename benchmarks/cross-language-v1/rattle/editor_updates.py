"""Measure standalone editor position storage and replay two distant token edits."""

import argparse
import gc
import json
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import tracemalloc

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parents[2] / "scripts/editor_lsp"))
from positions import Index, MAX_SOURCE  # noqa: E402
from repair_context.common import TokenCounter  # noqa: E402
from test_live import Client  # noqa: E402
from wire import compact, frame  # noqa: E402


def compare_positions(driver):
    """Compare every legal boundary with a locally supplied Rattle #45 driver."""
    alphabet = ["\r", "\r\n", "\n", " ", "q", "😺", "ß", "𐐀", "Ċ", "\u0301", "中", "+"]
    source = "".join(random.Random(23).choices(alphabet, k=25000)).encode()
    index = Index(source)
    offsets = [
        i
        for i in range(len(source) + 1)
        if (i == len(source) or source[i] & 0xC0 != 0x80)
        and source[max(i - 1, 0) : i + 1] != b"\r\n"
    ]
    rows = subprocess.check_output([driver], input=source, timeout=30).splitlines()
    for offset, row in zip(offsets, rows, strict=True):
        byte, line, character, back = map(int, row.split())
        pos = {"line": line, "character": character}
        if not (
            byte == back == offset == index.offset(pos) and index.position(byte) == pos
        ):
            raise ValueError(f"position mismatch at byte {offset}")
    return {"source_bytes": len(source), "boundaries": len(rows)}


def storage(index_type=Index):
    """Count traced bytes retained by the index, excluding the existing source."""
    results = {}
    for case, source in (
        ("empty_lines", b"\n" * MAX_SOURCE),
        ("sparse_unicode", b"a" * (MAX_SOURCE - 4) + "😀".encode()),
        ("short_unicode", "é\n".encode() * (MAX_SOURCE // 3)),
    ):
        gc.collect()
        tracemalloc.start()
        try:
            index = index_type(source, "utf-16")
            results[case] = tracemalloc.get_traced_memory()[0]
            if index.offset(index.position(len(source))) != len(source):
                raise ValueError("end position mismatch")
        finally:
            tracemalloc.stop()
        del index
    return results


def exchange(client, sparse):
    uri = "file:///probe.spx"
    doc = {"uri": uri}

    def request(method, ident, **params):
        client.send(method, params, ident)
        packet = client.receive()
        if packet.get("id") != ident or "result" not in packet:
            raise ValueError(f"{method} failed")
        return packet

    request(
        "initialize",
        1,
        capabilities={},
        initializationOptions={"semapraxSparseTokenEdits": sparse},
    )
    client.send("initialized", {})
    rows = [f'@id("probe.f{i}") fn f{i}() -> i64 {{ {i} }}\n' for i in range(255)]
    rows.append('@id("probe.main") fn main() -> i64 { 0 }\n')
    full = "textDocument/semanticTokens/full"
    for version in (1, 2):
        text = "module probe;\n" + "".join(rows)
        if version == 1:
            client.send(
                "textDocument/didOpen",
                dict(
                    textDocument=dict(
                        doc, version=version, languageId="semaprax", text=text
                    )
                ),
            )
        else:
            client.send(
                "textDocument/didChange",
                dict(
                    textDocument=dict(doc, version=version),
                    contentChanges=[{"text": text}],
                ),
            )
        packet = client.receive()
        if packet.get("method") != "textDocument/publishDiagnostics" or packet[
            "params"
        ] != dict(doc, version=version, diagnostics=[]):
            raise ValueError(f"source rejected {str(packet)[:380]}")
        if version == 1:
            before = request(full, 2, textDocument=doc)["result"]
            for i in (0, 255):
                rows[i] = "\n" + rows[i]
    packet = request(
        full + "/delta", 3, textDocument=doc, previousResultId=before["resultId"]
    )
    after = request(full, 4, textDocument=doc)["result"]
    result = packet["result"]
    data = before["data"].copy()
    if len(data) != 256 * 5 or len(result["edits"]) != (2 if sparse else 1):
        raise ValueError("unexpected token or splice count")
    for edit in reversed(result["edits"]):
        start = edit["start"]
        data[start : start + edit["deleteCount"]] = edit.get("data", [])
    if data != after["data"] or after["resultId"] != result["resultId"]:
        raise ValueError("delta replay mismatch")
    request("shutdown", 5)
    client.send("exit")
    if client.proc.wait(timeout=10) != 0:
        raise ValueError("unclean editor shutdown")
    return before, after, packet


def measure(compiler):
    results = {"utf16_index_bytes": storage()}
    counter = TokenCounter()
    baseline = None
    for sparse in (False, True):
        with tempfile.TemporaryDirectory() as scratch:
            client = Client(compiler, Path(scratch))
            try:
                before, after, packet = exchange(client, sparse)
            finally:
                client.close()
        if sparse:
            if (before, after) != baseline:
                raise ValueError("editor sessions diverged")
        else:
            baseline = before, after
        results["sparse" if sparse else "single"] = {
            "frame_bytes": len(frame(packet)),
            "body_o200k_base": counter.count(compact(packet), "o200k_base"),
        }
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument(
        "--rattle-positions",
        type=Path,
        help="Local editor_positions.rs driver built with PR #45",
    )
    args = parser.parse_args()
    results = measure(args.compiler.resolve(strict=True))
    if args.rattle_positions:
        results["rattle_45"] = compare_positions(
            args.rattle_positions.resolve(strict=True)
        )
    print(json.dumps(results, sort_keys=True))
