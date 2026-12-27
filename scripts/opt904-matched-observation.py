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


def read_records(log, image, manifest):
    records = []
    summary = None
    with log.open(encoding="utf-8") as stream:
        for line in stream:
            if MARKER in line:
                require(line.count(MARKER) == 1, "ambiguous record prefix")
                require(len(records) < manifest["records_per_image"], "too many matched records")
                records.append(json.loads(line.partition(MARKER)[2]))
            found = libtest_summary.parse_summary(line)
            if found is not None:
                require(summary is None, "ambiguous test harness summary")
                summary = found
    require(summary is not None and libtest_summary.passed_selection(summary, image["tests"]),
            "selected test count/status mismatch")
    require(len(records) == manifest["records_per_image"], "need exactly 66 complete matched records")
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
        json.loads(graph)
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--scratch-root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--fetch-missing", action="store_true")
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
        for image in manifest["images"]:
            worktree = session / image["name"]
            image_result = {"base": image["base"], "base_tree": image["base_tree"],
                            "patched_tree": image["patched_tree"], "patch_sha256": image["patch"]["sha256"],
                            "qualified": False}
            result[image["name"]] = image_result
            result["attempted_images"].append(image["name"])
            try:
                created.append(worktree)
                prepare(repo, worktree, image, manifest, args.fetch_missing)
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
                image_result["executed_test_image"] = snapshot
                log = args.output / f"{image['name']}-test.log"
                require(binary_snapshot(binary, worktree, target, host) == snapshot, "test executable drift before execution")
                image_result.update(logged_process(
                    [str(binary), manifest["selector"], "--test-threads=1", "--nocapture"],
                    worktree, env, log, lock,
                ))
                require(binary_snapshot(binary, worktree, target, host) == snapshot, "test executable drift after execution")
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
        require(set(groups) == {"old", "current"}, "both complete qualified record groups required")
        compare(groups["old"], groups["current"])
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
