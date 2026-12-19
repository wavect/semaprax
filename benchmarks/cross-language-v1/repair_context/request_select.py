#!/usr/bin/env python3
"""Choose plain JSON or model-text v2 for one model request by measured tokens.

Both alternatives are the same compiler-selected view: the model-text wire and
the JSON obtained by the compiler's own `--replay` of that wire. The complete
serialized request (framing, escaping, decoding instructions) is counted with a
pinned local tokenizer. Ties keep plain JSON. Selection is opt-in
(`--encoding auto`); an explicit encoding is returned unchanged and unscored.
"""

from __future__ import annotations

import argparse
import json
import pathlib
import resource
import sys
import tempfile
from dataclasses import dataclass
from typing import Any

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from common import (  # noqa: E402
    MAX_OUTPUT_BYTES, PINNED_TOKENIZERS, REPO_ROOT, CheckedFailure, Stopwatch, TokenCounter,
    compiler_argv, dumps, max_rss_bytes, run_ok, sha256, strict_json, write_new,
)

from scoring import BoundedCounter  # noqa: E402

SCHEMA = "semaprax.repair-context.request-selection.v1"
REPLAY_SCHEMA = "semaprax.repair-context.request-selection-replay.v1"
MODEL_TEXT_HEADER = b"SEMAPRAX-MODEL-TEXT 2\n"
ENCODINGS = ("json", "model-text")  # order is the deterministic tie break
PEER_OFFERS = {"json": "json", "model-text/2": "model-text"}
PRODUCER_OPTIONS = {
    "graph": set(),
    "context": {"--max-bytes"},
    "task-context": {"--seed", "--priority", "--reason", "--goal", "--revision", "--tokenizer", "--max-bytes", "--max-tokens"},
}
DECODE_MODEL_TEXT = (
    "SEMAPRAX model-text v2 follows. Header lines are `name byte_length value`. "
    "`dict N` lists N JSON string literals numbered from 0. In the body, `@K` outside "
    "a quoted string stands for dictionary literal K; everything else is JSON."
)


@dataclass(frozen=True)
class View:
    profile: str
    root: str
    source_revision: str
    wire: bytes  # exact model-text v2 bytes from the producer
    json: bytes  # exact selected JSON from the compiler's replay of `wire`
    seconds: dict[str, float]


def parse_model_text_metadata(wire: bytes) -> dict[str, str]:
    if not wire.startswith(MODEL_TEXT_HEADER):
        raise CheckedFailure("not_model_text_v2", "producer output is not a model-text v2 envelope")
    cursor = len(MODEL_TEXT_HEADER)
    fields: dict[str, str] = {}
    for name in (b"profile", b"root", b"source_revision", b"source_digest"):
        prefix = name + b" "
        if not wire.startswith(prefix, cursor):
            raise CheckedFailure("malformed_envelope", f"missing {name.decode()}")
        length_end = wire.find(b" ", cursor + len(prefix))
        digits = wire[cursor + len(prefix):length_end] if length_end > 0 else b""
        if not digits.isdigit() or (len(digits) > 1 and digits.startswith(b"0")) or len(digits) > 4:
            raise CheckedFailure("malformed_envelope", f"noncanonical {name.decode()} length")
        start = length_end + 1
        end = start + int(digits)
        if wire[end:end + 1] != b"\n":
            raise CheckedFailure("malformed_envelope", f"truncated {name.decode()}")
        try:
            fields[name.decode()] = wire[start:end].decode("utf-8")
        except UnicodeDecodeError as error:
            raise CheckedFailure("malformed_envelope", f"{name.decode()} is not UTF-8") from error
        cursor = end + 1
    return fields


def read_source(path: pathlib.Path) -> bytes:
    with path.open("rb") as handle:
        data = handle.read(MAX_OUTPUT_BYTES + 1)
    if len(data) > MAX_OUTPUT_BYTES:
        raise CheckedFailure("input_too_large", f"input exceeds {MAX_OUTPUT_BYTES} bytes")
    return data


def produce(argv: list[str], cwd: pathlib.Path, profile: str, input_path: pathlib.Path,
            selection: str | None, options: list[list[str]], timeout: float,
            expected_revision: str | None = None) -> View:
    """Produce, replay-authenticate and revalidate one selected view."""
    if profile not in PRODUCER_OPTIONS:
        raise CheckedFailure("unknown_profile", "profile must be graph, context or task-context")
    if (profile == "graph") == bool(selection):
        raise CheckedFailure("selection_mismatch", "graph takes no selection; context and task-context require one")
    for option, value in options:
        if option not in PRODUCER_OPTIONS[profile] or not value or value.startswith("-"):
            raise CheckedFailure("producer_option_refused", f"`{option}` is not admitted for {profile}")
    producer = [*argv, "compact", profile, str(input_path), *([selection] if selection else []), "--encoding", "model-text"]
    for pair in options:
        producer.extend(pair)
    before = read_source(input_path)
    seconds: dict[str, float] = {}
    with Stopwatch() as watch:
        wire = run_ok(producer, cwd, timeout=timeout)
    seconds["produce"] = watch.seconds
    try:
        wire.decode("utf-8")
    except UnicodeDecodeError as error:
        raise CheckedFailure("not_model_text_v2", "binary output is never sent as text") from error
    meta = parse_model_text_metadata(wire)
    if meta["profile"] != {"graph": "full-graph", "context": "agent-context-v2", "task-context": "task-context-v1"}[profile]:
        raise CheckedFailure("profile_mismatch", f"producer reported profile {meta['profile']}")
    if expected_revision is not None and meta["source_revision"] != expected_revision:
        raise CheckedFailure("stale_revision", "selected source revision differs from the expected revision")
    with tempfile.TemporaryDirectory(prefix="semaprax-select-") as directory:
        wire_path = pathlib.Path(directory) / "selected.wire"
        wire_path.write_bytes(wire)
        with Stopwatch() as watch:
            # The compiler decodes the wire, regenerates the selected producer and
            # requires exact selected-content equality before printing JSON.
            selected_json = run_ok([*producer, "--replay", str(wire_path)], cwd, timeout=timeout)
        seconds["replay"] = watch.seconds
    strict_json(selected_json, "replayed selected JSON")
    with Stopwatch() as watch:
        again = run_ok(producer, cwd, timeout=timeout)
    seconds["revalidate"] = watch.seconds
    if again != wire or read_source(input_path) != before:
        raise CheckedFailure("stale_revision", "input or selected revision changed during selection")
    return View(profile, meta["root"], meta["source_revision"], wire, selected_json, seconds)


def frame_request(encoding: str, view: View, frame: str, task_text: str) -> bytes:
    """Serialize the complete model-facing request for one alternative."""
    if encoding == "json":
        preface = (f"SEMAPRAX selected {view.profile} JSON follows. root={view.root} "
                   f"source_revision={view.source_revision}")
        payload = view.json.decode("utf-8")
    else:
        preface = DECODE_MODEL_TEXT
        payload = view.wire.decode("utf-8")
    content = (task_text + "\n\n" if task_text else "") + preface + "\n" + payload
    if frame == "raw":
        return content.encode("utf-8")
    if frame == "json-string":
        return json.dumps({"role": "user", "content": content}, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    raise CheckedFailure("unknown_frame", f"frame `{frame}` is not json-string or raw")


def admitted_encodings(peer_accepts: list[str]) -> tuple[list[str], int]:
    accepted = {PEER_OFFERS[offer] for offer in peer_accepts if offer in PEER_OFFERS}
    return [encoding for encoding in ENCODINGS if encoding in accepted], sum(offer not in PEER_OFFERS for offer in peer_accepts)


def choose(requests: dict[str, bytes], counter: TokenCounter | BoundedCounter, tokenizer: str,
           max_request_tokens: int | None, scoring_max_bytes: int) -> dict[str, Any]:
    """Pick the admitted request with the fewest tokens; JSON wins ties."""
    if not requests:
        raise CheckedFailure("no_admitted_encoding", "peer admits neither json nor model-text/2")
    if tokenizer not in PINNED_TOKENIZERS:
        raise CheckedFailure("unknown_tokenizer", f"`{tokenizer}` is not an approved tokenizer")
    counts: dict[str, dict[str, Any]] = {name: {"request_bytes": len(data), "request_tokens": None} for name, data in requests.items()}
    unavailable = None
    identity = None
    if any(len(data) > min(scoring_max_bytes, MAX_OUTPUT_BYTES) for data in requests.values()):
        unavailable = "scoring_limit"
    else:
        try:
            identity = counter.identity(tokenizer)
            for name, data in requests.items():
                counts[name]["request_tokens"] = counter.count(data, tokenizer)
        except CheckedFailure as error:
            if error.reason == "unknown_tokenizer":
                raise
            unavailable = error.reason
            for entry in counts.values():
                entry["request_tokens"] = None
    if unavailable is not None:
        feasible = [key for key, data in requests.items()
                    if max_request_tokens is None or len(data) <= max_request_tokens]
        # Byte length bounds tokens from above for byte-level BPE vocabularies.
        if not feasible:
            raise CheckedFailure("request_too_large", "scoring unavailable and the byte upper bound exceeds the request limit")
        selected = "json" if "json" in feasible else feasible[0]
        return {"selected": selected, "reason": f"fallback_{unavailable}", "admission_basis": "utf8-bytes-upper-bound",
                "tokenizer": None, "counts": counts}
    fitting = [name for name in requests if max_request_tokens is None or counts[name]["request_tokens"] <= max_request_tokens]
    if not fitting:
        raise CheckedFailure("request_too_large", "no admitted encoding fits the request token limit")
    selected = min(fitting, key=lambda name: (counts[name]["request_tokens"], ENCODINGS.index(name)))
    tokens = sorted(counts[name]["request_tokens"] for name in fitting)
    if len(fitting) == 1:
        reason = "only_admitted_fit" if len(requests) > 1 else "only_admitted_encoding"
    elif tokens[0] == tokens[1]:
        reason = "tie_prefers_json"
    else:
        reason = "fewest_tokens"
    return {"selected": selected, "reason": reason, "admission_basis": "measured_tokens",
            "tokenizer": {key: identity[key] for key in ("name", "package_version", "vocabulary_fingerprint")},
            "counts": counts}


def select(args: argparse.Namespace, counter: TokenCounter | None = None, argv: list[str] | None = None) -> tuple[bytes, dict[str, Any]]:
    argv = argv or compiler_argv(args.semaprax)
    admitted, ignored_offers = admitted_encodings(args.peer_accepts.split(","))
    if args.encoding != "auto" and args.encoding not in admitted:
        raise CheckedFailure("peer_incompatible", f"peer does not accept explicit encoding {args.encoding}")
    if not admitted:
        raise CheckedFailure("no_admitted_encoding", "peer admits neither json nor model-text/2")
    try:
        task_text = read_source(args.task_file).decode("utf-8") if args.task_file else ""
    except UnicodeDecodeError as exc:
        raise CheckedFailure("invalid_task", "task must be UTF-8") from exc
    view = produce(argv, pathlib.Path.cwd(), args.profile, args.input.resolve(), args.selection,
                   args.producer_option or [], args.timeout, args.expected_revision)
    if args.encoding != "auto":
        request = frame_request(args.encoding, view, args.frame, task_text)
        if args.max_request_tokens is not None:
            requests = {args.encoding: request}
            decision = choose(requests, counter or BoundedCounter(requests), args.tokenizer,
                              args.max_request_tokens, args.scoring_max_bytes)
            return request, {"schema": SCHEMA, "profile": view.profile, **decision}
        return request, {"schema": SCHEMA, "profile": view.profile, "selected": args.encoding,
                         "reason": "explicit_encoding", "tokenizer": None,
                         "counts": {args.encoding: {"request_bytes": len(request), "request_tokens": None}}}
    requests = {name: frame_request(name, view, args.frame, task_text) for name in admitted}
    counter = counter or BoundedCounter(requests)
    rss_before = max_rss_bytes(resource.RUSAGE_SELF)
    with Stopwatch() as watch:
        decision = choose(requests, counter, args.tokenizer, args.max_request_tokens, args.scoring_max_bytes)
    diagnostics = {
        "schema": SCHEMA, "profile": view.profile, **decision,
        "admitted": admitted, "ignored_peer_offers": ignored_offers,
        "max_request_tokens": args.max_request_tokens,
        "overhead": {
            "compiler_seconds": {key: round(value, 6) for key, value in view.seconds.items()},
            "scoring_seconds": round(watch.seconds, 6),
            "self_max_rss_bytes_before_scoring": rss_before,
            "self_max_rss_bytes_after_scoring": max_rss_bytes(resource.RUSAGE_SELF),
            "children_max_rss_bytes": max_rss_bytes(resource.RUSAGE_CHILDREN),
            "count_memo_hits": counter.memo_hits,
        },
    }
    return requests[decision["selected"]], diagnostics


def replay_saved(args: argparse.Namespace) -> dict[str, Any]:
    """Re-run every saved projection case on both pinned tokenizers and both frames."""
    argv = compiler_argv(args.semaprax)
    saved = strict_json(args.measurements.read_bytes(), "measurements")
    counter = TokenCounter()
    results = []
    all_hold = True
    for case in saved["cases"]:
        views = [("graph", None, case["full"]["sha256"], case)]
        if "task_context" in case:
            task = case["task_context"]
            views.append(("task-context", task["stable_id"], task["full"]["sha256"], task))
        for profile, selection, full_sha, record in views:
            saved_model_text = next(p["compact"]["sha256"] for p in record["projections"] if p["encoding"] == "model-text")
            view = produce(argv, REPO_ROOT, profile, REPO_ROOT / case["case"], selection, [], args.timeout)
            entry: dict[str, Any] = {
                "case": case["case"], "profile": profile, "selection": selection,
                "json_matches_saved": sha256(view.json) == full_sha,
                "model_text_matches_saved": sha256(view.wire) == saved_model_text,
                "compiler_seconds": {key: round(value, 6) for key, value in view.seconds.items()},
                "tokenizers": {},
            }
            for tokenizer in sorted(PINNED_TOKENIZERS):
                saved_tokens = record["tokenizers"][tokenizer]["tokens"]
                per_frame = {"payload": {
                    "json_tokens": counter.count(view.json, tokenizer),
                    "model_text_tokens": counter.count(view.wire, tokenizer),
                    "saved_json_tokens": saved_tokens["full"],
                    "saved_model_text_tokens": saved_tokens["compact_model_text"],
                }}
                for frame in ("json-string", "raw"):
                    requests = {name: frame_request(name, view, frame, "") for name in ENCODINGS}
                    with Stopwatch() as watch:
                        decision = choose(requests, BoundedCounter(requests), tokenizer, None, MAX_OUTPUT_BYTES)
                    for key, data in requests.items():
                        if decision["counts"][key]["request_tokens"] != counter.count(data, tokenizer):
                            raise CheckedFailure("recount_mismatch", "worker and local recount must agree")
                    cheapest = min(item["request_tokens"] for item in decision["counts"].values())
                    holds = decision["counts"][decision["selected"]]["request_tokens"] <= cheapest
                    all_hold = all_hold and holds
                    per_frame[frame] = {"selected": decision["selected"], "reason": decision["reason"],
                                        "counts": decision["counts"], "selected_is_cheapest": holds,
                                        "scoring_seconds": round(watch.seconds, 6)}
                entry["tokenizers"][tokenizer] = per_frame
            results.append(entry)
    return {"schema": REPLAY_SCHEMA, "all_selected_cheapest": all_hold, "cases": results,
            "tokenizers": {name: counter.identity(name)["vocabulary_fingerprint"] for name in sorted(PINNED_TOKENIZERS)},
            "self_max_rss_bytes": max_rss_bytes(resource.RUSAGE_SELF),
            "children_max_rss_bytes": max_rss_bytes(resource.RUSAGE_CHILDREN)}


def parser() -> argparse.ArgumentParser:
    root = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = root.add_subparsers(dest="command", required=True)
    one = commands.add_parser("select", help="build one model request")
    one.add_argument("--semaprax", type=pathlib.Path, required=True)
    one.add_argument("--profile", required=True, choices=sorted(PRODUCER_OPTIONS))
    one.add_argument("--input", type=pathlib.Path, required=True)
    one.add_argument("--selection")
    one.add_argument("--producer-option", nargs=2, action="append", metavar=("OPTION", "VALUE"))
    one.add_argument("--encoding", choices=("json", "model-text", "auto"), default="json",
                     help="explicit encodings are preserved; auto opts in to token selection")
    one.add_argument("--tokenizer", default="o200k_base")
    one.add_argument("--frame", choices=("json-string", "raw"), default="json-string")
    one.add_argument("--task-file", type=pathlib.Path, help="UTF-8 task text included identically in both alternatives")
    one.add_argument("--peer-accepts", default="json,model-text/2")
    one.add_argument("--expected-revision")
    one.add_argument("--max-request-tokens", type=int)
    one.add_argument("--scoring-max-bytes", type=int, default=MAX_OUTPUT_BYTES)
    one.add_argument("--timeout", type=float, default=60.0)
    one.add_argument("--output", type=pathlib.Path, required=True, help="new file for the selected request bytes")
    replay = commands.add_parser("replay-saved", help="replay the six saved projection views")
    replay.add_argument("--semaprax", type=pathlib.Path, required=True)
    replay.add_argument("--measurements", type=pathlib.Path,
                        default=REPO_ROOT / "benchmarks/compact-semantic-projection-v2/local-token-measurements.json")
    replay.add_argument("--timeout", type=float, default=300.0)
    return root


def main() -> int:
    args = parser().parse_args()
    try:
        if args.command == "select":
            request, diagnostics = select(args)
            write_new(args.output, request)
            sys.stdout.buffer.write(dumps(diagnostics))
            return 0
        report = replay_saved(args)
        sys.stdout.buffer.write(dumps(report))
        return 0 if report["all_selected_cheapest"] else 1
    except CheckedFailure as error:
        sys.stdout.buffer.write(dumps({"schema": SCHEMA, "refused": error.reason}))
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
