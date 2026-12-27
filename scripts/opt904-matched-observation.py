#!/usr/bin/env python3
"""Run two authenticated evaluation images sequentially; this grants no admission."""
import argparse
import datetime
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import stat
import subprocess
import tempfile

import cargo_test_image
import libtest_summary
import source_byte_inverse
from cargo_test_image import binary_snapshot, file_digest

PACKAGE = Path(__file__).resolve().with_suffix("")
SCHEMA = "semaprax.opt904-paired-observation-runner.v1"
MARKER = "OPT904_MATCHED_JSON "


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def available_memory():
    if Path("/proc/meminfo").exists():
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemAvailable:"):
                return int(line.split()[1]) * 1024
    try:
        return os.sysconf("SC_AVPHYS_PAGES") * os.sysconf("SC_PAGE_SIZE")
    except (ValueError, OSError):
        return None


def logged_process(argv, worktree, env, log, lock):
    memory_log = log.with_suffix(".memory.jsonl")
    minimum = None
    samples = 0
    with log.open("xb") as stream, memory_log.open("x") as memory:
        # The build or test image retains the lock if the coordinating parent dies.
        with subprocess.Popen(argv, cwd=worktree, env=env, stdout=stream,
                              stderr=subprocess.STDOUT, pass_fds=(lock,)) as process:
            while True:
                available = available_memory()
                memory.write(json.dumps({
                    "utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
                    "process_pid": process.pid, "host_available_memory_bytes": available,
                }) + "\n")
                memory.flush()
                samples += 1
                if available is not None:
                    minimum = available if minimum is None else min(minimum, available)
                try:
                    status = process.wait(timeout=5)
                    break
                except subprocess.TimeoutExpired:
                    pass
    return {"status": status, "log_sha256": file_digest(log),
            "host_memory_log": memory_log.name, "host_memory_log_sha256": file_digest(memory_log),
            "host_memory_samples": samples, "minimum_sampled_host_available_memory_bytes": minimum,
            "host_memory_sample_interval_seconds": 5}


def emitted_library_test(log, worktree, target, host):
    binary = cargo_test_image.emitted_library_test(log, worktree)
    return binary, binary_snapshot(binary, worktree, target, host)


def command(argv, **kwargs):
    return subprocess.run(argv, check=True, **kwargs)


def git(repo, *args, **kwargs):
    return command(
        ["git", "--no-replace-objects", "-c", "core.autocrlf=false", "-C", str(repo), *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        **kwargs,
    ).stdout


def authenticated_file(root, row):
    path = root / row["path"]
    require(stat.S_ISREG(path.lstat().st_mode), f"not a regular source file: {path}")
    data = path.read_bytes()
    require(len(data) == row["bytes"] and digest(data) == row["sha256"], f"source drift: {path}")
    return data


def old_source_proof(repo, worktree, image, proof):
    original = git(repo, "show", f"{image['base']}:{proof['path']}")
    require(len(original) == proof["bytes"] and digest(original) == proof["sha256"], "old whole-source mismatch")
    for name in ("driver", "frame"):
        row = proof[name]
        start, end = row["start"], row["end"]
        require(recorded_usize(start) and recorded_usize(end) and start <= end <= len(original),
                f"old {name} has invalid byte bounds")
        body = original[start:end]
        require(digest(body) == row["sha256"] and len(body.splitlines()) == row["lines"], f"old {name} mismatch")
    require(original[proof["frame"]["start"]:proof["frame"]["end"]].count(
        b"result: Option<(ResolvedType, OwnershipMode)>"
    ) == 5, "complete old owning frame lost a tuple")
    binding = (worktree / proof["observer_inverse"]).read_bytes()
    require(digest(binding) == image["record_bindings"]["source_binding_sha256"], "old observer binding drift")
    row = json.loads(binding)["rows"][proof["path"]]
    current = (worktree / proof["path"]).read_bytes()
    require(len(current) == row["length"] and digest(current) == row["sha256"], "old observed source drift")
    require(row["before_length"] == len(original) and row["before_sha256"] == proof["sha256"],
            "old observer predecessor drift")
    require(isinstance(row["edits"], list), "old observer inverse requires an edit list")

    def edits():
        for edit in row["edits"]:
            require(isinstance(edit["current"], str), "old observer inverse requires current text")
            yield edit["start"], edit["end"], edit["before"], edit["current"]

    try:
        restored = source_byte_inverse.replay(current, edits())
    except (source_byte_inverse.InverseError, UnicodeError) as error:
        raise RuntimeError(f"old observer inverse refused: {error}") from error
    require(restored == original, "observer patch changed the complete old driver")


def prepare(repo, path, image, manifest, fetch_missing):
    try:
        actual = git(repo, "rev-parse", "--verify", f"{image['base']}^{{commit}}").decode().strip()
    except subprocess.CalledProcessError:
        require(fetch_missing, f"missing public base {image['base']}; provision it or use --fetch-missing")
        git(repo, "fetch", "--no-write-fetch-head", "--no-tags", "origin", image["base"])
        actual = git(repo, "rev-parse", f"{image['base']}^{{commit}}").decode().strip()
    require(actual == image["base"], "base commit substitution")
    require(git(repo, "rev-parse", f"{actual}^{{tree}}").decode().strip() == image["base_tree"], "base tree substitution")
    patch = authenticated_file(PACKAGE, image["patch"])
    git(repo, "worktree", "add", "--detach", str(path), actual)
    git(path, "apply", "--index", "--whitespace=nowarn", "-", input=patch)
    verify_image(path, image)
    if image["name"] == "old":
        old_source_proof(repo, path, image, manifest["old_source_proof"])


def verify_image(path, image):
    require(git(path, "write-tree").decode().strip() == image["patched_tree"], "patched index tree mismatch")
    git(path, "diff", "--quiet")
    for source in image["sources"]:
        authenticated_file(path, source)


def unique_fields(pairs):
    fields = dict(pairs)
    require(len(fields) == len(pairs), "ambiguous observation JSON fields")
    return fields


def collect_records(log, limit):
    records = []
    summary = None
    with log.open(encoding="utf-8") as stream:
        for line in stream:
            if MARKER in line:
                require(line.count(MARKER) == 1, "ambiguous record prefix")
                require(len(records) < limit, "too many matched records")
                records.append(json.loads(line.partition(MARKER)[2], object_pairs_hook=unique_fields))
            found = libtest_summary.parse_summary(line)
            if found is not None:
                require(summary is None, "ambiguous test harness summary")
                summary = found
    return records, summary


def read_records(log, image, manifest):
    records, summary = collect_records(log, manifest["records_per_image"])
    require(summary is not None and libtest_summary.passed_selection(summary, image["tests"]),
            "selected test count/status mismatch")
    require(len(records) == manifest["records_per_image"], "need exactly 66 complete matched records")
    return validate_groups(records, image, manifest)


# The frozen borrowed fixture predates #2772. Never interpret these bytes
# as a semantic graph. Only an unqualified frame observation may record the
# known rejection, and only with this exact source and historical graph.
REJECTED_SOURCE = "11eae702419fb3edb989643df67337ed677bbfd78b9a37857db80dcebb4c947c"
REJECTED_GRAPH = "2e7352d75ce2be6d7b5ea27fc1c3dd4b9e02fcc8b2b01a6d25c3258fd94264a7"


def check_rejected_match_graph(graph):
    require(digest(graph.encode()) == REJECTED_GRAPH, "historical graph bytes changed")
    conflicts = []

    def inspect(pairs):
        keys = [k for k, _ in pairs]
        if len(set(keys)) != len(keys):
            require(keys.count("ownership_mode") == 2 and len(keys) == len(set(keys)) + 1
                    and ("kind", "match") in pairs, "unexpected historical ambiguity")
            conflicts.append([v for k, v in pairs if k == "ownership_mode"])
        # Discard each object without ever constructing a winning mapping.

    json.loads(graph, object_pairs_hook=inspect)
    require(conflicts == [["value", "borrow"], ["value", "own"]], "historical match ambiguity changed")


def validate_groups(records, image, manifest, *, diagnostic=False, frame_only=False):
    if frame_only:
        require(not diagnostic and image["name"] == "old"
                and image["record_bindings"]["observation_source_sha256"]
                == "ec34b978fb5984b8eac6b3a4772a28e44fdf9d8359eb577063011fd7558e1bc0",
                "frame evidence requires the registered earlier observer")
    groups = {}
    image_units = None
    image_layout = None
    for row in records:
        validate_record(row)
        require(row["image_base"] == image["record_base"], "record image substitution")
        require(row["owning_immediate_old"] == (image["name"] == "old"), "old/current role substitution")
        for key, expected in image["record_bindings"].items():
            require(row[key] == expected, f"record source identity mismatch: {key}")
        require(row["required_rust"] == manifest["rust"], "record toolchain contract mismatch")
        source = row["source"].encode()
        require(digest(source) == row["source_sha256"] and len(source) == row["source_bytes"], "authored source drift")
        require(row["application_admission_proven"] is False and row["matched_old_image_required"] is True,
                "observation cannot claim application admission or erase pending matched proof")
        if image_units is None:
            image_units = row["replacement_units"]
        require(row["replacement_units"] == image_units, "replacement units changed within the image")
        # Each image observes one concrete Frame enum before dispatch. A
        # refusal can precede that observation, including before any full row.
        if row["frame_size"]:
            layout = row["frame_size"], row["frame_align"]
            if image_layout is None:
                image_layout = layout
            require(layout == image_layout, "frame layout changed within the image")
        cases = groups.setdefault(row["source_sha256"], {})
        require(row["case"] not in cases, "duplicate source/case record")
        cases[row["case"]] = row
    require(len(groups) == manifest["fixtures"], "fixture count mismatch")
    full_roles = [0] * len(_ROLES)
    for cases in groups.values():
        require(set(cases) == {"full", "exact", "short", "zero", "floor", "hostile"}, "incomplete case model")
        full = cases["full"]
        require(full["limit"] == 64 << 20 and full["floor"] == 0 and not full["attack"]
                and full["paid"] > 0, "baseline drift")
        graph = full["accepted_graph"]
        require(isinstance(graph, str), "missing full accepted semantic graph")
        require(digest(graph.encode()) == full["accepted_graph_sha256"] and len(graph.encode()) == full["accepted_graph_bytes"], "graph bytes mismatch")
        if frame_only and full["source_sha256"] == REJECTED_SOURCE:
            check_rejected_match_graph(graph)
        else:
            json.loads(graph, object_pairs_hook=unique_fields)
        require(full["frame_size"] > 0, "unobserved complete enum layout")
        require(full["requested_capacities"] == full["acquired_capacities"], "successful full backing incomplete")
        for index, role in enumerate(_ROLES):
            full_roles[index] += full[role]
        for case, row in cases.items():
            require(row["source"] == full["source"] and row["accepted_graph_sha256"] == full["accepted_graph_sha256"], "fixture graph/source changed between cases")
            require(row["accepted_graph_bytes"] == full["accepted_graph_bytes"], "graph length drift")
            require(row["attack"] == (case == "hostile"), "hostile case substitution")
            require(case == "full" or row["accepted_graph"] is None, "non-full case carries an accepted graph")
            if case in ("full", "exact"):
                require(not row["diagnostics"] and not row["refused"] and row["first_refusal"] is None, "accepted whole caller failed")
            elif case == "hostile":
                require(row["diagnostics"] and not row["refused"] and row["first_refusal"] is None, "hostile six-field control failed")
            else:
                require(row["diagnostics"] and row["refused"] and row["first_refusal"] is not None, "refusal control incomplete")
                require(all(error["code"] == "SPX-H006" for error in row["diagnostics"]),
                        "reservation refusal diagnostics differ from SPX-H006")
        require(cases["exact"]["limit"] == full["paid"] and cases["exact"]["paid"] == full["paid"]
                and cases["exact"]["floor"] == 0, "exact invoice drift")
        # Both successful runs resolve and revalidate the same checked
        # program with no attack or floor. Compare ordered frame requests
        # and actual witness work, leaving allocator metrics independent.
        for key in (*_CAPACITY_FIELDS, *_ROLES, "replacement_bill"):
            require(cases["exact"][key] == full[key], f"exact frame trace differs: {key}")
        # Both requested and acquired traces now agree across full and
        # exact. Storage starts empty and pushing Enter needs backing.
        # Only the unqualified calls-last reader may retain the missing
        # observations from the historical old image (#3234).
        capacities = full["requested_capacities"]
        require(capacities or (diagnostic and image["name"] == "old"),
                "missing successful frame backing observations")
        require(all(count > 0 for count in capacities), "zero successful frame capacity")
        require(cases["short"]["limit"] == full["paid"] - 1 and cases["short"]["floor"] == 0, "short boundary drift")
        require(cases["zero"]["limit"] == 0 and cases["zero"]["floor"] == 0, "zero boundary drift")
        require(cases["floor"]["limit"] == full["paid"] and cases["floor"]["floor"] == 1, "floor boundary drift")
        require(cases["hostile"]["limit"] == 64 << 20 and cases["hostile"]["floor"] == 0, "hostile boundary drift")
    require(not any(full_roles) if image["name"] == "old" else all(full_roles),
            "replacement roles do not match the frozen image")
    return groups


_ROLES = ("joins", "variant_views", "arm_views", "finishes")
_COUNTS = (
    "source_bytes", "accepted_graph_bytes", "limit", "floor", "paid", "frame_size", "frame_align",
    "full_frame_backing", *_ROLES, "replacement_bill", "allocated", "freed", "live", "highwater",
    "allocations", "reallocations",
)
_FLAGS = (
    "owning_immediate_old", "attack", "refused", "no_clone_payload_credit",
    "observation_overhead_is_test_only", "physical_within_paid", "matched_old_image_required",
    "application_admission_proven", "intervening_changes_preclude_opt904_only_total_invoice_credit",
)
_TEXT = (
    "image_base", "observation_source_sha256", "source_binding_sha256", "compiled_primary_source_sha256",
    "compiled_storage_source_sha256", "required_rust", "source_sha256", "source", "case",
    "accepted_graph_sha256", "graph_scope", "scope",
)
_CAPACITY_FIELDS = ("requested_capacities", "acquired_capacities")
_RECORD_FIELDS = {
    *_COUNTS, *_FLAGS, *_TEXT, *_CAPACITY_FIELDS, "compiler_toolchain_env", "accepted_graph",
    "first_refusal", "diagnostics", "replacement_units",
}


def recorded_usize(value):
    return type(value) is int and 0 <= value < (1 << 64)


def validate_record(row):
    """Check the closed fields and accounting identities emitted by both images."""
    require(isinstance(row, dict) and set(row) == _RECORD_FIELDS, "matched record fields differ")
    for key in _COUNTS:
        require(recorded_usize(row[key]), f"record {key} must be an unsigned integer")
    for key in _FLAGS:
        require(type(row[key]) is bool, f"record {key} must be a boolean")
    for key in _TEXT:
        require(isinstance(row[key], str), f"record {key} must be text")
    for key in ("compiler_toolchain_env", "accepted_graph"):
        require(row[key] is None or isinstance(row[key], str), f"record {key} must be null or text")

    require(row["live"] == 0 and row["allocated"] == row["freed"], "owned compiler Drop incomplete")
    require(row["highwater"] <= row["allocated"] and row["reallocations"] <= row["allocations"],
            "allocation counters are inconsistent")
    require(row["physical_within_paid"] == (row["allocated"] <= row["paid"]),
            "physical_within_paid differs from measured bytes")
    require(row["paid"] <= row["limit"] and row["floor"] <= row["limit"], "ledger exceeded selected bound")

    size, alignment = row["frame_size"], row["frame_align"]
    require((size == 0 and alignment == 0)
            or (size > 0 and alignment > 0 and (alignment & (alignment - 1)) == 0 and size % alignment == 0),
            "invalid enum layout")
    for key in _CAPACITY_FIELDS:
        values = row[key]
        require(isinstance(values, list) and len(values) <= 1024 and all(map(recorded_usize, values)),
                f"record {key} must be a bounded unsigned capacity list")
    if size == 0:
        require(row["refused"] and not any(row[key] for key in (*_CAPACITY_FIELDS, *_ROLES)),
                "unobserved frame layout requires a refusal before frame work")
    requested = iter(row["requested_capacities"])
    acquired = row["acquired_capacities"]
    require(all(capacity in requested for capacity in acquired), "acquired capacities do not follow requests")
    require(row["full_frame_backing"] == sum(acquired) * size, "complete frame backing invoice differs")
    units = row["replacement_units"]
    require(isinstance(units, list) and len(units) == len(_ROLES)
            and all(recorded_usize(unit) and unit > 0 for unit in units), "replacement units differ")
    require(row["replacement_bill"] == sum(row[role] * unit for role, unit in zip(_ROLES, units)),
            "replacement invoice differs from observed roles")

    first = row["first_refusal"]
    if first is not None:
        require(isinstance(first, dict) and set(first) == {"requested", "remaining", "floor", "stage"},
                "first receipt incomplete")
        for key in ("requested", "remaining", "floor"):
            require(recorded_usize(first[key]), f"first receipt {key} must be an unsigned integer")
        require(first["stage"] is None or isinstance(first["stage"], str), "first receipt stage must be null or text")
        require(first["remaining"] <= row["limit"] and first["floor"] <= row["limit"],
                "first receipt exceeds selected bound")

    diagnostics = row["diagnostics"]
    require(isinstance(diagnostics, list) and len(diagnostics) <= 8, "diagnostic list differs")
    for error in diagnostics:
        require(isinstance(error, dict) and set(error) == {"code", "severity", "message", "path", "span", "help"},
                "incomplete six-field diagnostic")
        require(isinstance(error["code"], str) and isinstance(error["message"], str)
                and error["severity"] in ("error", "warning"), "diagnostic text or severity differs")
        require(all(error[key] is None or isinstance(error[key], str) for key in ("path", "help")),
                "diagnostic path and help must be null or text")
        require(all(error[key] is None or len(error[key].encode()) <= 4096 for key in ("message", "path", "help")),
                "diagnostic text exceeds observer capacity")
        span = error["span"]
        require(span is None or (isinstance(span, list) and len(span) == 4 and all(map(recorded_usize, span))),
                "diagnostic span must be null or four unsigned coordinates")


def compare(old, current):
    require(set(old) == set(current), "old/current authored fixture sets differ")
    for source, old_cases in old.items():
        new_cases = current[source]
        require(old_cases["full"]["accepted_graph"] == new_cases["full"]["accepted_graph"], "complete accepted semantic graphs differ")
        for case in ("full", "exact", "hostile"):
            require(old_cases[case]["diagnostics"] == new_cases[case]["diagnostics"], "six-field old/current diagnostics differ")


# These are the only two observers eligible for the calls-last diagnostic.
# Keep the original patch in the index. Only the private worktree copy changes.
OBSERVER = "src/hir/validation/lexical_exit/matched_observation.rs"
_ORIGINAL_HASHES = {
    "old": "e21fcaf58c5a9c484b6670fd931f77677cf70b3902bd7ff083f9a52090157821",
    "current": "98e274ca1d2026bf1fb7cfbeec1ec1d9b22096936b44af16272125bc32f936b0",
}
DIAGNOSTIC_HASHES = {
    "old": "d37231960deb114da39e4aa6428af2da917341cb50b33ee2f57c0c1b583e20d4",
    "current": "9a0dffe955b125f99824c3e5c3456545adc71e20dd8a9834ec1f498adfb9aed5",
}


def diagnostic_observer(original, image):
    name = image["name"]
    require(name in _ORIGINAL_HASHES and digest(original) == _ORIGINAL_HASHES[name]
            == image["record_bindings"]["observation_source_sha256"], "unexpected frozen observer")
    lines = original.splitlines(keepends=True)
    # Both original sources have calls, variant_witness, generic_guard on
    # lines 284–286. Move the complete calls line after the two literal rows.
    lines.insert(285, lines.pop(283))
    changed = b"".join(lines)
    require(digest(changed) == DIAGNOSTIC_HASHES[name], "unexpected diagnostic observer")
    return changed


def verify_diagnostic(path, image):
    require(git(path, "write-tree").decode().strip() == image["patched_tree"], "diagnostic index drift")
    require(git(path, "diff", "--name-only", "-z") == OBSERVER.encode() + b"\0"
            and not git(path, "diff", "--summary"), "unexpected diagnostic worktree edits")
    expected = diagnostic_observer(git(path, "show", ":" + OBSERVER), image)
    for source in image["sources"]:
        if source["path"] == OBSERVER:
            source = {**source, "sha256": digest(expected)}
        authenticated_file(path, source)
    require((path / OBSERVER).read_bytes() == expected, "diagnostic copy changed")


def diagnostic_sources():
    # Read the literal Rust strings from the pinned patch. These literals use
    # only JSON-compatible escapes. Expand its three deterministic format!s.
    patch = (PACKAGE / "current.patch").read_bytes()
    body = patch.split(b"+++ b/" + OBSERVER.encode() + b"\n", 1)[1].split(b"\ndiff --git ", 1)[0]
    original = b"".join(line[1:] + b"\n" for line in body.splitlines()[1:])
    require(digest(original) == _ORIGINAL_HASHES["current"], "diagnostic fixture source drift")
    lines = original.decode().split("fn sources() -> Vec<String> {", 1)[1].split(
        "    vec![\n", 1)[1].split("    ]\n", 1)[0].splitlines()
    values = {"binary": "(" * 64 + "1" + "+1)" * 64, "calls": "+".join(["f(0)"] * 64),
              "nested": "match 0 {0=>" * 16 + "0" + ", _=>0,}" * 16}
    sources = []
    for line in lines:
        literal = line.strip()
        if literal.startswith("format!("):
            sources.append(json.loads(literal[8:-2]).format(**values))
        else:
            sources.append(json.loads(literal.removesuffix(".to_owned(),")))
    require(len(sources) == 11, "wrong frozen fixture population")
    return sources[:8] + sources[9:] + [sources[8]]


_CALLS_FAILURE = re.compile(
    r"assertion `left == right` failed: source=(.+); diagnostics=(\[.*\]); refused=true; "
    r"paid=([0-9]+); first=Some\(ReservationRefusal \{ requested: ([0-9]+), remaining: ([0-9]+), "
    r"floor: 0, stage: Some\(HirValidation\) \}\)"
)
_CALLS_EXPECTED = {
    "old": (67108842, 48, 22, "cleanup replay physical reservation exhausted during ordinary plan shared suffix pattern probe"),
    "current": (67108693, 2536, 171, "ordinary builder already failed"),
}


def read_diagnostic(log, image, manifest):
    name = image["name"]
    require(manifest["fixtures"] == 11 and manifest["records_per_image"] == 66
            and image["tests"] == {"old": 3, "current": 2}[name]
            and image["record_bindings"]["observation_source_sha256"] == _ORIGINAL_HASHES[name],
            "diagnostic requires the frozen image contract")
    bindings = {**image["record_bindings"], "observation_source_sha256": DIAGNOSTIC_HASHES[name]}
    return calls_last_records(log, {**image, "record_bindings": bindings}, manifest, historical=True)


def calls_last_records(log, image, manifest, *, historical=False, frame_only=False):
    name = image["name"]
    records, summary = collect_records(log, 60)
    require(summary is not None and summary["result"] == "FAILED"
            and summary["passed"] == image["tests"] - 1 and summary["failed"] == 1
            and summary["ignored"] == summary["measured"] == 0, "unexpected diagnostic test result")
    require(len(records) == 60, "need exactly 60 diagnostic records")
    groups = validate_groups(records, image, {**manifest, "fixtures": 10},
                             diagnostic=historical, frame_only=frame_only)
    if frame_only:
        require(REJECTED_SOURCE in groups, "missing historical match rejection")
        # No caller of this route receives any graph suitable for comparison.
        for cases in groups.values():
            del cases["full"]["accepted_graph"]
    sources = diagnostic_sources()
    require([row["source"] for row in records] == [s for s in sources[:-1] for _ in range(6)],
            "diagnostic source order or identity changed")

    failed_test = manifest["selector"] + "actual_image_cold_public_caller_invoices_diagnostics_refusals_and_drop"
    failures = []
    receipts = []
    with log.open(encoding="utf-8") as stream:
        for line in stream:
            if line.strip().startswith(manifest["selector"]):
                failures.append(line.strip())
            if "; diagnostics=" in line:
                receipts.append(_CALLS_FAILURE.fullmatch(line.strip()))
    require(failures == [failed_test] and len(receipts) == 1 and receipts[0] is not None,
            "missing or ambiguous calls64 failure")
    source, raw, paid, requested, remaining = receipts[0].groups()
    paid, requested, remaining = map(int, (paid, requested, remaining))
    expected_paid, expected_request, expected_remaining, reason = _CALLS_EXPECTED[name]
    require(source == sources[-1] and paid + remaining == 64 << 20 and requested > remaining
            and (paid, requested, remaining) == (expected_paid, expected_request, expected_remaining),
            "calls64 source or first payment drift")
    errors = json.loads(raw, object_pairs_hook=unique_fields)
    require(errors == [{"code": "SPX-H006", "severity": "error", "span": None, "path": None, "help": None,
                        "message": f"cleanup plan for function `main` failed independent replay: {reason}"}],
            "calls64 diagnostic drift")
    return groups, {"source": source, "source_sha256": digest(source.encode()), "diagnostics": errors,
                    "paid": paid, "limit": 64 << 20, "floor": 0, "refused": True,
                    "first_refusal": {"requested": requested, "remaining": remaining, "floor": 0,
                                      "stage": "HirValidation"}}


REGISTERED_SHA = "52ff82ebdc3a13e7d6d6cbc689da378d58a9ca86a69ac2cf0bf8f8d80ece1712"


def registered_image(path, image, overlay):
    changed = overlay.overlay(image, {row["path"]: authenticated_file(path, row)
                                      for row in image["sources"]}, diagnostic_observer)
    sources = []
    for row in image["sources"]:
        name = row["path"]
        if name in changed:
            data = changed[name]
            (path / name).write_bytes(data)
            row = {**row, "bytes": len(data), "sha256": digest(data)}
        sources.append(row)
    bindings = dict(image["record_bindings"], observation_source_sha256=digest(changed[OBSERVER]),
                    compiled_primary_source_sha256=digest(changed[overlay.ROOT]),
                    source_binding_sha256=digest(changed[overlay.BINDING]))
    return dict(image, sources=sources, record_bindings=bindings, delta=sorted(changed))


def verify_registered(path, image):
    require(git(path, "write-tree").decode().strip() == image["patched_tree"], "registered index drift")
    require(git(path, "diff", "--name-only", "-z") == b"".join(p.encode() + b"\0" for p in image["delta"])
            and not git(path, "diff", "--summary"), "unexpected registered worktree edits")
    for row in image["sources"]:
        authenticated_file(path, row)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--scratch-root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--fetch-missing", action="store_true")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--diagnostic-registered-old", action="store_true",
                       help="revisit only the earlier image with its actual frame label, never qualify")
    modes.add_argument("--diagnostic-calls-last", action="store_true",
                        help="observe ten fixtures before calls64 refusal, never qualify either image")
    parser.add_argument("--fetch-dependencies", action="store_true",
                        help="explicitly provision locked Cargo dependencies before each offline test invocation")
    args = parser.parse_args()
    repo = args.repo.resolve(strict=True)
    scratch = args.scratch_root.resolve(strict=True)
    require(scratch.is_dir(), "scratch root must already exist")
    args.output.mkdir(mode=0o700)
    manifest_bytes = (PACKAGE / "manifest.json").read_bytes()
    manifest = json.loads(manifest_bytes)
    require(manifest["schema"] == SCHEMA, "runner manifest schema mismatch")
    require(git(repo, "remote", "get-url", "origin").decode().strip() in manifest["origins"], "unexpected origin")
    registered = args.diagnostic_registered_old
    images = manifest["images"]
    if registered:
        overlay_path = Path(__file__).resolve().with_name("opt904_registered.py")
        require(file_digest(overlay_path) == REGISTERED_SHA, "registered observer drift")
        import opt904_registered as overlay
        require(Path(overlay.__file__).resolve() == overlay_path
                and digest(manifest_bytes) == overlay.MANIFEST, "registered observer or manifest drift")
        retained = overlay.receipt()
        images = [manifest["images"][0]]
        require(images[0]["name"] == "old", "earlier image missing")
    flags = os.O_CREAT | os.O_RDWR | os.O_CLOEXEC | os.O_NOFOLLOW
    lock = os.open("/tmp/semaprax-heavy-job.lock", flags, 0o600)
    created = []
    session = None
    result = {"schema": SCHEMA, "started_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
              "runner_sha256": file_digest(Path(__file__)), "manifest_sha256": digest(manifest_bytes),
              "cargo_test_image_sha256": file_digest(Path(cargo_test_image.__file__)),
              "libtest_summary_sha256": file_digest(Path(libtest_summary.__file__)),
              "source_byte_inverse_sha256": file_digest(Path(source_byte_inverse.__file__)),
              "host": platform.platform(), "host_lock": "/tmp/semaprax-heavy-job.lock",
              "available_physical_pages_bytes_before_jobs": available_memory(),
              "dependency_fetch_opted_in": args.fetch_dependencies,
              "application_admission_proven": False, "opt904_only_total_invoice_savings_proven": False}
    diagnostic = args.diagnostic_calls_last or registered
    verify = verify_registered if registered else verify_diagnostic
    if registered:
        result.update(schema="semaprax.opt904-registered-old-diagnostic.v1",
                      overlay_sha256=REGISTERED_SHA, retained_receipt_sha256=overlay.RECEIPT,
                      historical_calls64_refusals={k: retained[k]["calls64_refusal"] for k in ("old", "current")})
    if diagnostic:
        result.update(diagnostic_calls_last=True, diagnostic_observation_complete=False,
                      paired_observation_complete=False)
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        rustc = command(["rustup", "run", manifest["rust"], "rustc", "--version", "--verbose"], stdout=subprocess.PIPE).stdout.decode()
        require(rustc.splitlines()[0].startswith(f"rustc {manifest['rust']} "), "actual compiler version mismatch")
        host = next(line.removeprefix("host: ") for line in rustc.splitlines() if line.startswith("host: "))
        result["rustc_verbose"] = rustc
        result["cargo_verbose"] = command(["rustup", "run", manifest["rust"], "cargo", "--version", "--verbose"], stdout=subprocess.PIPE).stdout.decode()
        session = Path(tempfile.mkdtemp(prefix="opt904-actual-images-", dir=scratch))
        groups = {}
        result["attempted_images"] = []
        result["failed_images"] = []
        for image in images:
            worktree = session / image["name"]
            image_result = {"base": image["base"], "base_tree": image["base_tree"],
                            "patched_tree": image["patched_tree"], "patch_sha256": image["patch"]["sha256"],
                            "qualified": False}
            result[image["name"]] = image_result
            result["attempted_images"].append(image["name"])
            try:
                created.append(worktree)
                prepare(repo, worktree, image, manifest, args.fetch_missing)
                if diagnostic:
                    observer = worktree / OBSERVER
                    original = observer.read_bytes()
                    if registered:
                        image = registered_image(worktree, image, overlay)
                        old_source_proof(repo, worktree, image, manifest["old_source_proof"])
                        image_result["registered_sources"] = image["sources"]
                    else:
                        observer.write_bytes(diagnostic_observer(original, image))
                    verify(worktree, image)
                    image_result.update(original_observer_sha256=digest(original),
                                        diagnostic_observer_sha256=file_digest(observer))
                env = os.environ.copy()
                for key in ("RUSTC", "RUSTDOC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_ENCODED_RUSTFLAGS"):
                    env.pop(key, None)
                env.update(manifest["environment"])
                env.update({"RUSTUP_TOOLCHAIN": manifest["rust"], "CARGO_BUILD_TARGET": host,
                            "CARGO_TARGET_DIR": str(worktree / "target" / "opt904-private")})
                if args.fetch_dependencies:
                    fetch_env = env.copy()
                    fetch_env["CARGO_NET_OFFLINE"] = "false"
                    fetch_log = args.output / f"{image['name']}-dependency-fetch.log"
                    image_result["dependency_fetch"] = logged_process(
                        ["rustup", "run", manifest["rust"], "cargo", "fetch", "--locked", "--target", host],
                        worktree, fetch_env, fetch_log, lock,
                    )
                    require(image_result["dependency_fetch"]["status"] == 0,
                            f"{image['name']} locked dependency provisioning failed; separate log retained")
                build_log = args.output / f"{image['name']}-build.log"
                argv = ["rustup", "run", manifest["rust"], "cargo", "test", "--locked", "--offline", "-p", "semaprax",
                        "--lib", "--no-run", "--message-format=json"]
                image_result["build"] = logged_process(argv, worktree, env, build_log, lock)
                require(image_result["build"]["status"] == 0,
                        f"{image['name']} library test build failed; complete build log retained")
                target = Path(env["CARGO_TARGET_DIR"])
                binary, snapshot = emitted_library_test(build_log, worktree, target, host)
                if diagnostic:
                    verify(worktree, image)
                image_result["executed_test_image"] = snapshot
                log = args.output / f"{image['name']}-test.log"
                require(binary_snapshot(binary, worktree, target, host) == snapshot, "test executable drift before execution")
                image_result.update(logged_process(
                    [str(binary), manifest["selector"], "--test-threads=1", "--nocapture"],
                    worktree, env, log, lock,
                ))
                require(binary_snapshot(binary, worktree, target, host) == snapshot, "test executable drift after execution")
                if diagnostic:
                    verify(worktree, image)
                    require(image_result["status"] == 101, "expected libtest failure on calls64")
                    if not registered:
                        groups[image["name"]], image_result["calls64_refusal"] = read_diagnostic(log, image, manifest)
                    else:
                        groups["old"], image_result["calls64_refusal"] = calls_last_records(
                            log, image, manifest, frame_only=True)
                        image_result.update(graph_qualified=False, rejected_graph_sha256=REJECTED_GRAPH,
                                            rejected_source_sha256=REJECTED_SOURCE)
                        overlay.compare(groups["old"], image_result["calls64_refusal"], retained["old"])
                        image_result["observations"] = [
                            {key: row[key] for key in ("source_sha256", "case", "frame_size", "frame_align",
                             "requested_capacities", "acquired_capacities", "full_frame_backing",
                             "limit", "paid", "floor", "first_refusal", "diagnostics", "accepted_graph_sha256")}
                            for cases in groups["old"].values() for row in cases.values()
                        ]
                    image_result["diagnostic_records"] = 60
                else:
                    require(image_result["status"] == 0, f"{image['name']} selected tests failed; complete log retained")
                    verify_image(worktree, image)
                    groups[image["name"]] = read_records(log, image, manifest)
                    image_result["qualified"] = True
            except Exception as error:
                # A failed arm earns no qualification. Still attempt the other
                # independent image to collect all failures in this same batch.
                image_result["error"] = f"{type(error).__name__}: {error}"
                result["failed_images"].append(image["name"])
            finally:
                # Never overlap builds or retain the first image's target.
                # Cleanup failure aborts before another heavy command starts.
                if worktree.exists():
                    git(repo, "worktree", "remove", "--force", str(worktree))
                if worktree in created:
                    created.remove(worktree)
                image_result["worktree_and_private_target_removed"] = True
        require(not result["failed_images"],
                "one or more independent image qualifications failed; all attempted logs retained")
        if registered:
            require(set(groups) == {"old"}, "expected only the earlier diagnostic")
            result.update(diagnostic_observation_complete=True, records_per_image=60,
                          retained_outcomes_matched=True, old_later_borrowed_witness_runtime_suite_qualified=False)
            return
        require(set(groups) == {"old", "current"}, "both complete qualified record groups required")
        compare(groups["old"], groups["current"])
        if diagnostic:
            result.update(diagnostic_observation_complete=True, records_per_image=60)
        else:
            result["paired_observation_complete"] = True
            result["records_per_image"] = manifest["records_per_image"]
        result["fixture_sources"] = sorted(groups["old"])
        result["accepted_graph_sha256_by_source"] = {
            source: cases["full"]["accepted_graph_sha256"] for source, cases in groups["old"].items()
        }
        result["six_field_diagnostic_cases_compared"] = ["full", "exact", "hostile"]
        result["old_later_borrowed_witness_runtime_suite_qualified"] = False
    except BaseException as error:
        result["paired_observation_complete"] = False
        result["error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        cleanup = []
        for worktree in reversed(created):
            if worktree.exists():
                try:
                    git(repo, "worktree", "remove", "--force", str(worktree))
                except subprocess.CalledProcessError:
                    cleanup.append(str(worktree))
        if session is not None and not cleanup:
            session.rmdir()
        result["cleanup_remaining"] = cleanup
        result["finished_utc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        (args.output / "result.json").write_text(json.dumps(result, indent=2) + "\n")
        os.close(lock)


if __name__ == "__main__":
    main()
