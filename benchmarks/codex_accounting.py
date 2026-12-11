"""Offline Codex transcript reconciliation and conditional historical pricing."""

from __future__ import annotations

from collections.abc import Iterator
import json
import math
import re
from pathlib import Path
from typing import Any

PRICE_USD_PER_MTOK = {
    "input": 2.0, "cache_read": 0.1, "cache_write": 2.5, "output": 10.0,
}
SHORT_CONTEXT_LIMIT = 272_000


def _usage(value: Any) -> dict[str, int | None]:
    names = ("input_tokens", "cached_input_tokens", "cache_write_input_tokens", "output_tokens", "reasoning_output_tokens")
    if not isinstance(value, dict):
        return {name: None for name in names}
    return {
        name: value.get(name) if type(value.get(name)) is int and value[name] >= 0 else None
        for name in names
    }


def _same_usage(left: dict[str, int | None], right: dict[str, int | None]) -> bool:
    return all(left.get(name) == right.get(name) for name in left)


def _jsonl_objects(path: Path) -> Iterator[dict[str, Any] | None]:
    """Read one record at a time, retaining a marker for each malformed line."""
    with path.open("rb") as stream:
        for line in stream:
            try:
                event = json.loads(line.decode("utf-8"))
            except (json.JSONDecodeError, UnicodeDecodeError):
                yield None
                continue
            yield event if isinstance(event, dict) else None


def has_single_agent_reply(path: Path, expected: str) -> bool:
    """Check the calibration reply across the complete exec stream."""
    found = False
    for event in _jsonl_objects(path):
        if event is None:
            return False
        item = event.get("item", {})
        if isinstance(item, dict) and item.get("type") == "agent_message":
            text = item.get("text")
            if found or not isinstance(text, str) or text.strip() != expected:
                return False
            found = True
    return found


def parse_exec_jsonl(path: Path) -> dict[str, Any]:
    """Read the final outer-turn total without treating tool items as turns."""
    completed = 0
    final_turn_usage = None
    tool_counts: dict[str, int] = {}
    invalid = 0
    thread_ids: list[str] = []
    for event in _jsonl_objects(path):
        if event is None:
            invalid += 1
            continue
        if event.get("type") == "turn.completed":
            completed += 1
            final_turn_usage = _usage(event.get("usage")) if completed == 1 else None
        if event.get("type") == "item.completed":
            item = event.get("item")
            kind = item.get("type") if isinstance(item, dict) else None
            if isinstance(kind, str):
                tool_counts[kind] = tool_counts.get(kind, 0) + 1
        thread = event.get("thread_id") or event.get("threadId")
        if isinstance(thread, str) and thread not in thread_ids:
            thread_ids.append(thread)
    return {
        "final_turn_usage": final_turn_usage,
        "turn_completed_events": completed,
        "codex_outer_turns": completed,
        "tool_item_counts": tool_counts,
        "thread_ids": thread_ids,
        "invalid_stream_lines": invalid,
        "model_observed": None,
        "model_identity_note": "The exec JSONL does not expose an observed model identity.",
        "stable_context_tokens": None,
    }


def _rollout_records_with_integrity(
    path: Path,
) -> tuple[list[dict[str, Any]], list[str], list[str], int | None, int, int]:
    requests: list[dict[str, Any]] = []
    models: list[str] = []
    efforts: list[str] = []
    context_window: int | None = None
    seen: set[str] = set()
    malformed_lines = 0
    orphan_usage_records = 0
    for event in _jsonl_objects(path):
        if event is None:
            malformed_lines += 1
            continue
        payload = event.get("payload")
        if not isinstance(payload, dict):
            if event.get("type") == "token_usage_record":
                orphan_usage_records += 1
            continue
        if event.get("type") == "turn_context":
            for value, sink in ((payload.get("model"), models), (payload.get("effort"), efforts)):
                if isinstance(value, str) and value not in sink:
                    sink.append(value)
        if event.get("type") == "token_usage_record":
            usage = _usage(payload.get("usage"))
            identity = payload.get("response_id") or payload.get("turn_id")
            if not isinstance(identity, str) or not identity.strip():
                orphan_usage_records += 1
                continue
            key = json.dumps([identity, usage], sort_keys=True)
            if key not in seen:
                seen.add(key)
                requests.append({"request_id": identity, "usage": usage})
        if event.get("type") == "event_msg" and payload.get("type") == "token_count":
            info = payload.get("info")
            if isinstance(info, dict) and isinstance(info.get("model_context_window"), int):
                context_window = info["model_context_window"]
    return requests, models, efforts, context_window, malformed_lines, orphan_usage_records


def _rollout_records(path: Path) -> tuple[list[dict[str, Any]], list[str], list[str], int | None]:
    """Compatibility projection of rollout records without integrity counters."""
    requests, models, efforts, context_window, _, _ = _rollout_records_with_integrity(path)
    return requests, models, efforts, context_window


def trace_usage(exec_usage: dict[str, Any], rollout: Path) -> dict[str, Any]:
    requests, models, efforts, context_window, malformed_lines, orphan_usage_records = (
        _rollout_records_with_integrity(rollout)
    )
    final = exec_usage.get("final_turn_usage")
    summed: dict[str, int | None] = {}
    for name in _usage({}):
        values = [request["usage"][name] for request in requests]
        summed[name] = sum(values) if values and all(value is not None for value in values) else None
    reconciled = (
        isinstance(final, dict)
        and all(value is not None for value in final.values())
        and _same_usage(final, summed)
        and exec_usage.get("invalid_stream_lines", 0) == 0
        and malformed_lines == 0
        and orphan_usage_records == 0
    )
    return {
        "model_requests": requests if reconciled else [],
        "model_request_count": len(requests) if reconciled else None,
        "model_observed": models[0] if reconciled and len(models) == 1 else None,
        "effort_observed": efforts[0] if reconciled and len(efforts) == 1 else None,
        "model_context_window": context_window,
        "model_identity_source": "client turn_context; provider-resolved model is unavailable",
        "provider_resolved_model": None,
        "legacy_net_input_tokens": (sum(r["usage"]["input_tokens"] for r in requests) - requests[0]["usage"]["input_tokens"] * len(requests)) if reconciled and requests and all(r["usage"]["input_tokens"] is not None for r in requests) else None,
        "legacy_net_note": "Codex input includes cache subsets; subtract first request total once per model request for historical comparability only, never task-only input.",
        "request_usage_sum": summed,
        "final_turn_usage": final,
        "reconciled": reconciled,
        "rollout_malformed_lines": malformed_lines,
        "rollout_orphan_usage_records": orphan_usage_records,
        "reconciliation_note": "Per-request trace sum must equal final turn.completed usage; tool item counts are separate.",
    }


def _finite_rate(rate: Any) -> bool:
    if not isinstance(rate, (int, float)) or isinstance(rate, bool) or rate < 0:
        return False
    try:
        return math.isfinite(rate)
    except OverflowError:
        return False


def list_price_estimate(requests: list[dict[str, Any]], price_book: dict[str, Any] | None = None) -> dict[str, Any]:
    """Conditional standard-price estimate; actual billing and cache-write amount remain unknown."""
    # Compatibility calls use the explicitly dated historical card, never a
    # claim about today's price. Live/recount routes pass their saved card.
    card = ({"date": "2026-10-08", "standard_short_context_usd_per_million": PRICE_USD_PER_MTOK}
            if price_book is None else price_book)
    prices = card.get("standard_short_context_usd_per_million") if isinstance(card, dict) else None
    date = card.get("date") if isinstance(card, dict) else None
    card_valid = (isinstance(date, str) and re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}", date) is not None
        and isinstance(prices, dict) and set(prices) == set(PRICE_USD_PER_MTOK)
        and all(_finite_rate(rate) for rate in prices.values()))
    amount, writes = 0.0, 0
    valid = bool(requests) and card_valid
    if not card_valid:
        requests = []
    for request in requests:
        known = _usage(request.get("usage"))
        if not all(known[key] is not None for key in ("input_tokens", "cached_input_tokens", "cache_write_input_tokens", "output_tokens")):
            valid = False
            break
        uncached = known["input_tokens"] - known["cached_input_tokens"] - known["cache_write_input_tokens"]
        if uncached < 0 or known["input_tokens"] > SHORT_CONTEXT_LIMIT:
            valid = False
            break
        writes += known["cache_write_input_tokens"]
        output_rate = prices["output"]
        try:
            # A zero rate needs no conversion of the exact output token count.
            output_charge = known["output_tokens"] * output_rate if output_rate else output_rate
            amount += (
                uncached * prices["input"]
                + known["cached_input_tokens"] * prices["cache_read"]
                + known["cache_write_input_tokens"] * prices["cache_write"]
                + output_charge
            ) / 1_000_000
        except OverflowError:
            valid = False
            break
        if not math.isfinite(amount):
            valid = False
            break
    write_cost = 0.0
    if valid:
        try:
            write_cost = writes * prices["cache_write"] / 1_000_000
        except OverflowError:
            valid = False
        else:
            valid = math.isfinite(write_cost)
    return {
        "standard_short_context_api_equivalent_usd": round(amount, 6) if valid else None,
        "assumptions": "each request input <=272k; input/cache-read/cache-write/output use published standard rates",
        "actual_billed_usd": None, "cache_write_tokens": writes if valid else None,
        "cache_write_cost_usd": round(write_cost, 6) if valid else None,
        "reason": None if valid else "missing/invalid dated rate card, per-request usage, bucket subset, or short-context threshold",
    }
