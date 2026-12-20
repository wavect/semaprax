#!/usr/bin/env python3
"""Return one compiler-qualified before/after example for the current diagnostic.

`qualify` compiles every catalog entry with the named compiler: the `before`
source must fail with exactly the entry's code and the `after` source must
check (and run with the declared exit) in the same profile and target, keeping
every law line and adding no capability. `select` checks the caller's source,
joins its primary diagnostic to at most one qualified entry, and otherwise
returns routes or discriminating questions. Nothing here edits source.
"""

from __future__ import annotations

import argparse
import json
import pathlib
import re
import sys
import tempfile
from typing import Any

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from common import (  # noqa: E402
    PINNED_TOKENIZERS, CheckedFailure, TokenCounter, compiler_argv, compiler_identity, dumps,
    run, sha256, strict_json, write_new,
)

CATALOG_SCHEMA = "semaprax.repair-context.example-catalog.v1"
QUALIFICATION_SCHEMA = "semaprax.repair-context.example-qualification.v1"
RESPONSE_SCHEMA = "semaprax.repair-context.example-help.v1"
CODE = re.compile(rb"SPX-[A-Z]+[0-9]+|semaprax[.]status[.]v1/semaprax[.]contract[.]v1/[0-9]+")
LAW_PREFIXES = ("requires ", "ensures ", "invariant ")
AUTHORITY_PREFIXES = ("permit ", "uses ")
MAX_QUESTIONS = 3
DEFAULT_BUDGET = 400
SUPPORTED_PROFILES = ("source",)  # single-file source; Project fixtures are not built here


def load_catalog(path: pathlib.Path) -> tuple[bytes, list[dict[str, Any]]]:
    raw = path.read_bytes()
    catalog = strict_json(raw, "catalog")
    if catalog.get("schema") != CATALOG_SCHEMA:
        raise CheckedFailure("catalog_schema", f"expected {CATALOG_SCHEMA}")
    ids = [entry["id"] for entry in catalog["entries"]]
    if len(ids) != len(set(ids)):
        raise CheckedFailure("catalog_duplicate_id", "entry ids must be unique")
    return raw, catalog["entries"]


def diagnostics_from_check(stdout: bytes) -> list[dict[str, Any]]:
    """Read `check --json` output: one object, an object list, or JSON lines."""
    text = stdout.strip()
    if not text:
        return []
    try:
        values = [strict_json(text, "check output")]
    except CheckedFailure:
        values = []
        for line in text.splitlines():
            try:
                values.append(strict_json(line, "check output line"))
            except CheckedFailure:
                continue  # a non-JSON line carries no structured diagnostic
    found: list[dict[str, Any]] = []
    for value in values:
        if isinstance(value, list):
            found.extend(item for item in value if isinstance(item, dict))
        elif isinstance(value, dict) and isinstance(value.get("diagnostics"), list):
            found.extend(item for item in value["diagnostics"] if isinstance(item, dict))
        elif isinstance(value, dict) and "code" in value:
            found.append(value)
    return found


def primary_error(diagnostics: list[dict[str, Any]]) -> dict[str, Any] | None:
    for item in diagnostics:
        if item.get("severity", "error") == "error" and isinstance(item.get("code"), str):
            return item
    return None


def observe(argv: list[str], source: pathlib.Path, stage: str, timeout: float) -> tuple[int, dict[str, Any] | None]:
    """Run the compiler on one file; return its status and primary failure essentials."""
    if stage == "check":
        done = run([*argv, "check", str(source), "--json"], source.parent, timeout=timeout)
        primary = primary_error(diagnostics_from_check(done.stdout or done.stderr))
        if primary is None:
            return done.status, None
        essentials = {key: primary.get(key) for key in ("code", "severity", "message", "path", "location", "help")}
        return done.status, essentials
    if stage == "run":
        done = run([*argv, "run", str(source)], source.parent, timeout=timeout)
        if done.status == 0:
            return 0, None
        match = CODE.search(done.stderr) or CODE.search(done.stdout)
        first_line = done.stderr.decode("utf-8", "replace").strip().splitlines()[:1]
        return done.status, {"code": match.group().decode() if match else None,
                             "message": first_line[0][:512] if first_line else None, "exit_status": done.status}
    raise CheckedFailure("unknown_stage", f"stage `{stage}` is not check or run")


def protected_lines(source: str, prefixes: tuple[str, ...]) -> set[str]:
    return {line.strip() for line in source.splitlines() if line.strip().startswith(prefixes)}


def example_member(entry: dict[str, Any]) -> dict[str, Any]:
    return {"id": entry["id"], "why": entry["why"], "before": entry["before"], "after": entry["after"]}


def count_member(counter: TokenCounter, value: Any) -> dict[str, int | None]:
    data = json.dumps(value, ensure_ascii=False, sort_keys=True).encode("utf-8")
    counts: dict[str, int | None] = {"utf8_bytes": len(data)}
    for name in sorted(PINNED_TOKENIZERS):
        try:
            counts[name] = counter.count(data, name)
        except CheckedFailure:
            counts[name] = None
    return counts


def qualify_entry(argv: list[str], entry: dict[str, Any], timeout: float, counter: TokenCounter) -> dict[str, Any]:
    result: dict[str, Any] = {"id": entry["id"], "before_sha256": sha256(entry["before"].encode()),
                              "after_sha256": sha256(entry["after"].encode())}
    if entry["profile"] not in SUPPORTED_PROFILES:
        return {**result, "status": "profile_unsupported_by_adapter"}
    if protected_lines(entry["before"], LAW_PREFIXES) - protected_lines(entry["after"], LAW_PREFIXES):
        return {**result, "status": "fix_drops_law"}
    if protected_lines(entry["after"], AUTHORITY_PREFIXES) - protected_lines(entry["before"], AUTHORITY_PREFIXES):
        return {**result, "status": "fix_widens_authority"}
    with tempfile.TemporaryDirectory(prefix="semaprax-example-") as directory:
        before_path = pathlib.Path(directory, "before", "main.spx")
        after_path = pathlib.Path(directory, "after", "main.spx")
        for path, text in ((before_path, entry["before"]), (after_path, entry["after"])):
            path.parent.mkdir()
            path.write_text(text, encoding="utf-8")
        status, failure = observe(argv, before_path, entry["stage"], timeout)
        observed = failure.get("code") if failure else None
        result["observed_code"] = observed
        if status == 0 or failure is None:
            return {**result, "status": "not_reproduced"}
        if entry["expected_code"] is None:
            return {**result, "status": "needs_pinning"}
        if observed != entry["expected_code"]:
            return {**result, "status": "not_reproduced"}
        after_status, after_failure = observe(argv, after_path, "check", timeout)
        if after_status != 0 or after_failure is not None:
            return {**result, "status": "fix_rejected", "fix_code": after_failure and after_failure.get("code")}
        if entry["stage"] == "run" or "after_run_exit" in entry:
            done = run([*argv, "run", str(after_path)], after_path.parent, timeout=timeout)
            if done.status != entry.get("after_run_exit", 0):
                return {**result, "status": "fix_run_mismatch", "fix_exit": done.status}
    help_command = ["semaprax", "help", "diagnostic", entry["expected_code"]]
    if run([*argv, *help_command[1:]], pathlib.Path.cwd(), timeout=timeout).status != 0:
        help_command = ["semaprax", "help", "diagnostic", "codes"]
    return {**result, "status": "qualified", "help_command": " ".join(help_command),
            "incremental_example": count_member(counter, example_member(entry))}


def qualify(args: argparse.Namespace, argv: list[str] | None = None) -> dict[str, Any]:
    argv = argv or compiler_argv(args.semaprax)
    raw, entries = load_catalog(args.catalog)
    counter = TokenCounter()
    identity = compiler_identity(argv, pathlib.Path.cwd(), args.timeout)
    results = [qualify_entry(argv, entry, args.timeout, counter) for entry in entries]
    return {"schema": QUALIFICATION_SCHEMA, "compiler": identity, "catalog_sha256": sha256(raw), "entries": results}


def fact_pairs(values: list[str]) -> dict[str, str]:
    facts: dict[str, str] = {}
    for value in values:
        key, separator, item = value.partition("=")
        if not separator or not key or not item:
            raise CheckedFailure("malformed_fact", "facts are key=value")
        facts[key] = item
    return facts


def help_id(entry: dict[str, Any], compiler: dict[str, Any], profile: str, target: str) -> str:
    bound = {"id": entry["id"], "before": sha256(entry["before"].encode()), "after": sha256(entry["after"].encode()),
             "code": entry["expected_code"], "profile": profile, "target": target,
             "executable": compiler["executable_sha256"], "skill": compiler["agent_skill_digest"]}
    return "spx-help:" + sha256(json.dumps(bound, sort_keys=True).encode())[7:31]


def select(args: argparse.Namespace, argv: list[str] | None = None, counter: TokenCounter | None = None) -> dict[str, Any]:
    argv = argv or compiler_argv(args.semaprax)
    counter = counter or TokenCounter()
    raw, entries = load_catalog(args.catalog)
    qualification = strict_json(args.qualification.read_bytes(), "qualification")
    source = args.source.resolve()
    before_bytes = source.read_bytes()
    revision = sha256(before_bytes)
    status, failure = observe(argv, source, args.stage, args.timeout)
    if source.read_bytes() != before_bytes:
        raise CheckedFailure("stale_revision", "source changed while it was checked")
    response: dict[str, Any] = {"schema": RESPONSE_SCHEMA, "source_revision": revision,
                                "profile": args.profile, "target": args.target}
    if status == 0 or failure is None:
        return {**response, "outcome": "no_failure"}
    code = failure.get("code")
    response["diagnostic"] = failure  # verbatim code, message, path, span and compiler help
    routes = [f"semaprax help diagnostic {code}" if code else "semaprax help diagnostic codes"]
    if qualification.get("schema") != QUALIFICATION_SCHEMA or qualification.get("catalog_sha256") != sha256(raw):
        return {**response, "outcome": "route_only", "reason": "stale_qualification", "routes": routes}
    live = compiler_identity(argv, pathlib.Path.cwd(), args.timeout)
    if live != qualification["compiler"]:
        return {**response, "outcome": "route_only", "reason": "compiler_changed_since_qualification", "routes": routes}
    qualified = {item["id"]: item for item in qualification["entries"] if item.get("status") == "qualified"}
    facts = fact_pairs(args.fact or [])
    candidates = [
        entry for entry in entries
        if entry["id"] in qualified and entry["expected_code"] == code and entry["profile"] == args.profile
        and args.target in entry["targets"] and entry["stage"] == args.stage
        and all(entry["facts"].get(key) == value for key, value in facts.items())
    ]
    if not candidates:
        return {**response, "outcome": "no_compatible_example", "routes": routes + ["semaprax help language author:tasks"]}
    if len(candidates) > 1:
        questions = []
        for key in sorted({key for entry in candidates for key in entry["facts"]}):
            values = sorted({entry["facts"].get(key, "") for entry in candidates})
            if len(values) > 1:
                questions.append({"fact": key, "choices": values})
        return {**response, "outcome": "ambiguous", "questions": questions[:MAX_QUESTIONS], "routes": routes}
    entry = candidates[0]
    # A saved qualification is a hint, never permission to trust a fix or
    # display an arbitrary command. Replay just the selected pair.
    fresh = qualify_entry(argv, entry, args.timeout, counter)
    if fresh != qualified[entry["id"]] or fresh["status"] != "qualified":
        return {**response, "outcome": "route_only", "reason": "qualification_drift", "routes": routes}
    if source.read_bytes() != before_bytes:
        raise CheckedFailure("stale_revision", "source changed during example replay")
    identifier = help_id(entry, live, args.profile, args.target)
    response.update({"outcome": "example", "help_id": identifier, "help_command": qualified[entry["id"]]["help_command"]})
    if args.seen_help_id == identifier and args.seen_revision == revision:
        return {**response, "example_omitted": "unchanged_within_revision"}
    member = example_member(entry)
    counts = count_member(counter, member)
    response["incremental_counts"] = counts
    measured = [counts[name] for name in sorted(PINNED_TOKENIZERS)]
    if any(value is None for value in measured):
        # Byte length bounds byte-level BPE tokens from above.
        if counts["utf8_bytes"] > args.budget:
            return {**response, "example_omitted": "tokenizer_unavailable_over_byte_bound"}
    elif max(measured) > args.budget:
        return {**response, "example_omitted": "over_budget"}
    response["example"] = member
    # Counts the complete response as serialized at this point, i.e. excluding this member.
    response["complete_response_counts"] = count_member(counter, response)
    return response


def parser() -> argparse.ArgumentParser:
    here = pathlib.Path(__file__).resolve().parent
    root = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = root.add_subparsers(dest="command", required=True)
    qualify_parser = commands.add_parser("qualify")
    qualify_parser.add_argument("--semaprax", type=pathlib.Path, required=True)
    qualify_parser.add_argument("--catalog", type=pathlib.Path, default=here / "examples.json")
    qualify_parser.add_argument("--output", type=pathlib.Path, required=True)
    qualify_parser.add_argument("--timeout", type=float, default=60.0)
    select_parser = commands.add_parser("select")
    select_parser.add_argument("--semaprax", type=pathlib.Path, required=True)
    select_parser.add_argument("--catalog", type=pathlib.Path, default=here / "examples.json")
    select_parser.add_argument("--qualification", type=pathlib.Path, required=True)
    select_parser.add_argument("--source", type=pathlib.Path, required=True)
    select_parser.add_argument("--stage", choices=("check", "run"), default="check")
    select_parser.add_argument("--profile", default="source")
    select_parser.add_argument("--target", default="interpreter")
    select_parser.add_argument("--fact", action="append", help="discriminating fact, key=value")
    select_parser.add_argument("--seen-help-id")
    select_parser.add_argument("--seen-revision")
    select_parser.add_argument("--budget", type=int, default=DEFAULT_BUDGET)
    select_parser.add_argument("--timeout", type=float, default=60.0)
    return root


def main() -> int:
    args = parser().parse_args()
    try:
        if args.command == "qualify":
            write_new(args.output, dumps(qualify(args)))
            return 0
        sys.stdout.buffer.write(dumps(select(args)))
        return 0
    except CheckedFailure as error:
        sys.stdout.buffer.write(dumps({"schema": RESPONSE_SCHEMA, "refused": error.reason, "detail": error.detail}))
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
