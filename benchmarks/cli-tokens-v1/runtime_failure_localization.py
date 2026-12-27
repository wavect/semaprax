#!/usr/bin/env python3
"""Report the two historical LogLens runtime-failure observations in OPT #732."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import stat
from typing import Any


RECOUNT = Path(__file__).with_name("reports") / "codex-round7-mainc50-20261008-recount.json"
RECOUNT_SHA256 = "b1b7204234146559d87c893d69b59a74fc3042c5f0dfc7da993e8b49a791069f"
MAX_TRACE_BYTES = 64 * 1024 * 1024
MAX_EVENT_BYTES = 4 * 1024 * 1024
OBSERVATIONS = {
    2: {
        "cited_lines": (47, 49, 51),
        "localization_commands": 1,
        "repair_kind": "short_input_guard",
    },
    3: {
        "cited_lines": (33, 35, 37, 39, 41),
        "localization_commands": 2,
        "repair_kind": "string_find_bounds",
    },
}


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def verify_transcript(path: Path, expected_digest: str, cited_lines: tuple[int, ...]) -> dict[str, Any]:
    """Stream the transcript and release the counts only after its digest matches."""
    transcript_hash = hashlib.sha256()
    cited_event_sha256: dict[str, str] = {}
    outer_cli_turns = 0
    line_count = 0
    decode_error = None
    invalid_event = False
    with path.open("rb") as stream:
        for line_count, raw_line in enumerate(stream, 1):
            transcript_hash.update(raw_line)
            if decode_error is not None:
                continue

            # The line digest excludes only LF, retaining CR in a CRLF stream.
            line = raw_line.removesuffix(b"\n")
            try:
                event = json.loads(line)
            except ValueError as error:
                decode_error = error
                continue
            if not isinstance(event, dict) or not isinstance(event.get("type"), str):
                invalid_event = True
                continue

            outer_cli_turns += event["type"] == "turn.completed"
            if line_count in cited_lines:
                cited_event_sha256[str(line_count)] = sha256(line)

    if transcript_hash.hexdigest() != expected_digest:
        raise ValueError(f"{path.name} transcript digest differs from the retained recount")
    if line_count < max(cited_lines):
        raise ValueError(f"{path.name} is missing one or more cited events")
    if decode_error is not None:
        raise decode_error
    if invalid_event:
        raise ValueError(f"{path.name} contains an invalid exec event")
    return {
        "status": "verified",
        "outer_cli_turns": outer_cli_turns,
        "cited_event_sha256": cited_event_sha256,
    }


def _unique_fields(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("duplicate event field")
    return fields


def _invalid_constant(_):
    raise ValueError("invalid event number")


def _paired_trace(path: Path, expected: str, cited: tuple[int, ...]) -> tuple[str, str, dict]:
    """Inspect one bounded stream. An empty citation list denotes the rollout."""
    digest = hashlib.sha256()
    thread = None
    remaining = MAX_TRACE_BYTES
    turns = 0
    hashes = {}
    flags = os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_NOFOLLOW", 0)
    try:
        with open(path, "rb", opener=lambda name, _: os.open(name, flags)) as stream:
            info = os.fstat(stream.fileno())
            if not stat.S_ISREG(info.st_mode) or info.st_size > remaining:
                raise ValueError("invalid file")
            number = 0
            while line := stream.readline(min(MAX_EVENT_BYTES, remaining) + 1):
                if len(line) > min(MAX_EVENT_BYTES, remaining):
                    raise ValueError("size limit")
                remaining -= len(line)
                number += 1
                digest.update(line)
                event = json.loads(line.decode("utf-8"), object_pairs_hook=_unique_fields,
                                   parse_constant=_invalid_constant)
                if not isinstance(event, dict) or not isinstance(event.get("type"), str) or not event["type"]:
                    raise ValueError("invalid event")
                if cited:
                    turns += event["type"] == "turn.completed"
                    if number in cited:
                        hashes[str(number)] = sha256(line.removesuffix(b"\n"))
                    if "thread_id" not in event and "threadId" not in event:
                        continue
                    identifier = event.get("thread_id", event.get("threadId"))
                    if event.get("threadId", identifier) != identifier:
                        raise ValueError("ambiguous thread")
                elif event["type"] == "session_meta":
                    if thread is not None or not isinstance(event.get("payload"), dict):
                        raise ValueError("invalid metadata")
                    identifier = event["payload"].get("id")
                else:
                    continue
                if not isinstance(identifier, str) or not identifier or thread not in (None, identifier):
                    raise ValueError("invalid thread")
                thread = identifier
    except (OSError, ValueError, RecursionError):
        raise ValueError(f"{path.name} missing, malformed or outside trace limits") from None
    observed = digest.hexdigest()
    if observed != expected or thread is None or len(hashes) != len(cited):
        raise ValueError(f"{path.name} does not match the retained trace")
    return thread, observed, {"status": "verified", "outer_cli_turns": turns, "cited_event_sha256": hashes}


def report(transcripts: Path | None = None, *, verify_rollouts: bool = False) -> dict[str, Any]:
    if verify_rollouts and transcripts is None:
        raise ValueError("--verify-rollouts requires --transcripts")
    raw = RECOUNT.read_bytes()
    if sha256(raw) != RECOUNT_SHA256:
        raise ValueError("Round 7 recount digest differs from the published receipt")
    recount = json.loads(raw)
    provenance = recount["provenance"]
    attempts = []
    for trial in recount["trials"]:
        number = trial["number"]
        if trial["arm"] != "semaprax" or number not in OBSERVATIONS:
            continue
        observation = OBSERVATIONS[number]
        transcript_name = f"semaprax-{number:02d}.jsonl"
        transcript_digest = trial["evidence_sha256"]["exec"]
        verified = {"status": "not_supplied", "outer_cli_turns": None, "cited_event_sha256": None}
        extra = {}
        if verify_rollouts:
            expected = trial["evidence_sha256"]
            thread, observed_exec, verified = _paired_trace(
                transcripts / transcript_name, transcript_digest, observation["cited_lines"])
            rollout_thread, observed_rollout, _ = _paired_trace(
                transcripts / f"semaprax-{number:02d}.rollout.jsonl", expected["rollout"], ())
            if thread != rollout_thread:
                raise ValueError(f"{transcript_name} and rollout identify different threads")
            extra["trace_pair"] = {
                "status": "verified",
                "expected_sha256": {"exec": transcript_digest, "rollout": expected["rollout"]},
                "observed_sha256": {"exec": observed_exec, "rollout": observed_rollout},
            }
        elif transcripts is not None:
            verified = verify_transcript(transcripts / transcript_name, transcript_digest, observation["cited_lines"])
        attempts.append({
            "trial": f"semaprax-{number:02d}",
            "historical_observation": observation,
            "runtime_failure_code": "semaprax.text.v1/1",
            "failing_source_sha256": None,
            "failing_input_sha256": None,
            "exec_transcript": {"name": transcript_name, "sha256": transcript_digest, **verified},
            "rollout_sha256": trial["evidence_sha256"]["rollout"],
            **extra,
            "whole_attempt": {
                "acceptance_status": trial["status"],
                "acceptance_failure": trial["failure"],
                "model_requests": trial["model_requests"],
                "final_authored_tokens_proxy": trial["final_authored_tokens_proxy"],
                "agent_wall_seconds": trial["agent_wall_seconds"],
                "conditional_api_equivalent_usd": trial["conditional_api_equivalent_usd"],
                "actual_billed_usd": None,
            },
        })

    return {
        "schema": "semaprax.loglens.historical-runtime-failure-localization.v1",
        "observation_source": "https://github.com/wavect/semaprax/issues/732",
        "recount_sha256": RECOUNT_SHA256,
        "campaign_results_sha256": recount["results_sha256"],
        "compiler_source_commit": provenance["compiler_source_commit"],
        "compiler_binary_sha256": provenance["source_binary_sha256"],
        "model_requested": provenance["model_requested"],
        "effort_requested": provenance["effort_requested"],
        "attempts": attempts,
        "observed_localization_commands": sum(row["localization_commands"] for row in OBSERVATIONS.values()),
        "attributable_model_requests": None,
        "attributable_outer_cli_turns": None,
        "attributable_tokens": None,
        "attributable_wall_seconds": None,
        "attributable_billed_usd": None,
        "current_compiler_replay": None,
        "fresh_matched_observations": None,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--transcripts", type=Path, help="directory containing both original exec JSONL transcripts")
    parser.add_argument("--verify-rollouts", action="store_true", help="also authenticate both matching rollout files")
    args = parser.parse_args()
    try:
        result = report(args.transcripts, verify_rollouts=args.verify_rollouts)
    except (OSError, ValueError) as error:
        parser.exit(1, f"{parser.prog}: {error}\n")
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
