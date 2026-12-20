"""Compare exact resident-service refresh requests and replies over matched edits."""

import argparse
from contextlib import ExitStack
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

SUITE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SUITE))
from repair_context.common import PINNED_TOKENIZERS, TokenCounter  # noqa: E402
from rattle.common import is_hex64, parse, require  # noqa: E402
from rattle.edit_matrix import change, fixture  # noqa: E402
from rattle.receipt_identity import verify_receipt  # noqa: E402
from rattle.refresh import compiler_hash, session  # noqa: E402
from rattle.service_io import DIGEST, Ticket, decode  # noqa: E402

SCHEMA = "semaprax.refresh-edit-token-cost.v1"


def one_edit(path, before, after):
    require(
        isinstance(path, str) and path and isinstance(before, str) and isinstance(after, str),
        "edit_type",
    )
    start = 0
    while start < min(len(before), len(after)) and before[start] == after[start]:
        start += 1
    suffix = 0
    while (
        suffix < min(len(before) - start, len(after) - start)
        and before[-suffix - 1] == after[-suffix - 1]
    ):
        suffix += 1
    end_before = len(before) - suffix
    end_after = len(after) - suffix
    return {
        "path": path,
        "start": len(before[:start].encode()),
        "end": len(before[:end_before].encode()),
        "text": after[start:end_after],
    }


def apply_edit(before, edit):
    require(set(edit) == {"path", "start", "end", "text"}, "edit_shape")
    raw = before.encode()
    start, end = edit["start"], edit["end"]
    require(
        type(start) is int
        and type(end) is int
        and 0 <= start <= end <= len(raw)
        and isinstance(edit["text"], str),
        "edit_range",
    )
    try:
        raw[:start].decode()
        raw[end:].decode()
        return (raw[:start] + edit["text"].encode() + raw[end:]).decode()
    except UnicodeError as error:
        raise ValueError("non_utf8_boundary") from error


def observe(client, method, params, stale=False):
    ticket = client.send(method, params, timeout=90)
    reply, _ = client.receive(ticket, expected_error="SPX-G530" if stale else "SPX-P201")
    return client.last_request, client.last_frame, reply


def target_source(original, name):
    return (
        original
        if name == "recovery"
        else change(original, {"malformed": "malformed", "valid": "shared", "stale": "repaired"}[name])
    )


def summarize(data, counter):
    return {
        "bytes": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
        "o200k_base": counter.count(data, "o200k_base"),
        "frame": data.decode("utf-8"),
    }


def recount(result, counter):
    require(
        result.get("schema") == SCHEMA and result.get("tokenizer") == PINNED_TOKENIZERS["o200k_base"],
        "archive_schema",
    )
    require(
        is_hex64(result["compiler_sha256"]) and result["publication_authority"] is False,
        "archive_producer",
    )
    require([case["callers"] for case in result["cases"]] == [1, 100], "archive_cases")
    for case in result["cases"]:
        require(
            [row["event"] for row in case["events"]] == ["malformed", "valid", "stale", "recovery"],
            "archive_events",
        )
        initial = case["initial_revision"]
        require(DIGEST.fullmatch(initial) and is_hex64(case["opening_sha256"]), "archive_identities")
        revision = initial
        originals = case["sources"]
        path = case["path"]
        current = originals[path]
        require(list(originals) == tomllib.loads(case["manifest"])["sources"], "archive_sources")
        for serial, row in enumerate(case["events"], 2):
            for key in ("full_request", "edit_request", "response"):
                value = row[key]
                require(
                    isinstance(value, dict) and set(value) == {"bytes", "sha256", "o200k_base", "frame"},
                    "archive_shape",
                )
                raw = value["frame"].encode("utf-8")
                require(
                    raw.endswith(b"\n") and raw.count(b"\n") == 1 and summarize(raw, counter) == value,
                    "archive_recount",
                )
            full, edit = (parse(row[key]["frame"].encode()) for key in ("full_request", "edit_request"))
            require(
                set(full) == set(edit) == {"jsonrpc", "id", "method", "params"}, "archive_request_shape"
            )
            require(
                full["jsonrpc"] == edit["jsonrpc"] == "2.0"
                and type(full["id"]) is type(edit["id"]) is int
                and full["id"] == edit["id"] == serial
                and full["method"] == "workspace/refresh"
                and edit["method"] == "workspace/refresh-edits",
                "archive_request",
            )
            a, b = full["params"], edit["params"]
            require(
                set(a) == {"expected_workspace_revision", "manifest", "sources"}
                and set(b) == {"expected_workspace_revision", "edits"}
                and a["manifest"] == case["manifest"],
                "archive_params",
            )
            base = initial if row["event"] == "stale" else revision
            require(
                a["expected_workspace_revision"] == b["expected_workspace_revision"] == base
                and len(b["edits"]) == 1,
                "archive_base",
            )
            patch = b["edits"][0]
            require(patch["path"] == path, "archive_path")
            target = apply_edit(originals[path] if row["event"] == "stale" else current, patch)
            require(target == target_source(originals[path], row["event"]), "archive_edit")
            require(
                a["sources"]
                == [
                    {"path": p, "source": target if p == path else text} for p, text in originals.items()
                ],
                "archive_reconstruction",
            )
            reply = decode(
                row["response"]["frame"].encode(),
                Ticket(serial, base, 0, 0, 0),
                expected_error="SPX-G530" if row["event"] == "stale" else "SPX-P201",
            )
            if row["event"] in ("valid", "recovery"):
                require(
                    "result" in reply and reply["result"]["payload"]["generation_reused"] is False,
                    "archive_success",
                )
                verify_receipt(reply["result"], base=base)
                successor = reply["result"]["workspace_revision"]
                require(successor != revision, "archive_no_transition")
                revision, current = successor, target
            else:
                require("error" in reply, "archive_failure")
        require(revision == initial and current == originals[path], "archive_recovery")
    return True


def measure(compiler, root, callers, counter):
    project, path = fixture(root, callers)
    subprocess.run([compiler, "fmt", project], check=True, timeout=30, stdout=subprocess.DEVNULL)
    manifest = (project / "semaprax.toml").read_text()
    originals = {p: (project / p).read_text() for p in tomllib.loads(manifest)["sources"]}
    with ExitStack() as stack:
        full, initial, _ = stack.enter_context(session(compiler, project))
        edit, other, _ = stack.enter_context(session(compiler, project))
        require(initial == other and full.last_frame == edit.last_frame, "open_mismatch")
        opening_sha256 = hashlib.sha256(full.last_frame).hexdigest()
        revision, current = initial, originals[path]
        events = []
        for name in ("malformed", "valid", "stale", "recovery"):
            target = target_source(originals[path], name)
            base = initial if name == "stale" else revision
            source = originals[path] if name == "stale" else current
            patch = one_edit(path, source, target)
            require(apply_edit(source, patch) == target, "patch_reconstruction")
            sources = [
                {"path": p, "source": target if p == path else text} for p, text in originals.items()
            ]
            left = {"expected_workspace_revision": base, "manifest": manifest, "sources": sources}
            right = {"expected_workspace_revision": base, "edits": [patch]}
            a, response_a, reply_a = observe(full, "workspace/refresh", left, stale=name == "stale")
            b, response_b, reply_b = observe(
                edit, "workspace/refresh-edits", right, stale=name == "stale"
            )
            require(response_a == response_b and reply_a == reply_b, "response_mismatch")
            if name in ("valid", "recovery"):
                require(
                    "result" in reply_a and reply_a["result"]["authority"] is False, "expected_success"
                )
                next_revision = reply_a["result"]["workspace_revision"]
                require(next_revision != revision, "revision_unchanged")
                revision, current = next_revision, target
            else:
                require("error" in reply_a, "expected_refusal")
            events.append(
                {
                    "event": name,
                    "full_request": summarize(a, counter),
                    "edit_request": summarize(b, counter),
                    "response": summarize(response_a, counter),
                }
            )
        require(
            (project / "semaprax.toml").read_text() == manifest
            and all((project / p).read_text() == text for p, text in originals.items()),
            "fixture_modified",
        )
    return {
        "callers": callers,
        "opening_sha256": opening_sha256,
        "initial_revision": initial,
        "path": path,
        "manifest": manifest,
        "sources": originals,
        "events": events,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    choices = parser.add_mutually_exclusive_group(required=True)
    choices.add_argument("--compiler", type=Path)
    choices.add_argument("--recount", type=Path)
    args = parser.parse_args()
    counter = TokenCounter()
    if args.recount is not None:
        record = parse(args.recount.read_bytes())
        recount(record, counter)
        for case in record["cases"]:
            print(case["callers"], "callers, o200k_base tokens")
            for row in case["events"]:
                print(
                    row["event"],
                    *(row[k]["o200k_base"] for k in ("full_request", "edit_request", "response")),
                )
        return
    compiler = args.compiler.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        result = {
            "schema": SCHEMA,
            "publication_authority": False,
            "compiler_sha256": compiler_hash(compiler),
            "tokenizer": PINNED_TOKENIZERS["o200k_base"],
            "cases": [measure(compiler, Path(tmp), count, counter) for count in (1, 100)],
        }
    require(compiler_hash(compiler) == result["compiler_sha256"], "compiler_changed")
    recount(result, counter)
    print(json.dumps(result, indent=2, sort_keys=True, ensure_ascii=False))


if __name__ == "__main__":
    main()
