#!/usr/bin/env python3
"""Validate a closed, read-only Kernel-0 accepted-revision record for #328.

The gate never executes receipt commands. It only validates one canonical JSON
record and compares declared tracked source blobs at immutable Git commits.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

SCHEMA = "semaprax.kernel-zero-accepted-revision.v1"
HEX = re.compile(r"[0-9a-f]{40}")
RECEIPTS = ("lean-proof", "renderer-authority", "bootstrap-artifact", "scalar-targets-recovery", "differential-corpus", "owned-handoff", "baseline-preservation")
INVENTORY_FIELDS = ("selector", "harness", "profile_sources", "fixtures", "generated_inputs", "cargo_lock")


class Refusal(Exception):
    def __init__(self, code: str, detail: str) -> None:
        super().__init__(f"{code}: {detail}")


def fail(code: str, detail: str) -> None:
    raise Refusal(code, detail)


def exact_keys(value: dict[str, Any], keys: tuple[str, ...], where: str) -> None:
    if set(value) != set(keys):
        fail("SPX-K328-KEYS", f"{where} must contain exactly {', '.join(keys)}")


def text(value: Any, where: str) -> str:
    if not isinstance(value, str) or not value or any(ord(c) < 32 for c in value):
        fail("SPX-K328-TEXT", f"{where} must be nonempty control-free text")
    return value


def revision(value: Any, where: str) -> str:
    value = text(value, where)
    if not HEX.fullmatch(value):
        fail("SPX-K328-REVISION", f"{where} must be a 40-lower-hex commit")
    return value


def source_path(value: Any, where: str) -> str:
    value = text(value, where)
    candidate = Path(value)
    if candidate.is_absolute() or ".." in candidate.parts or value.startswith(".git/") or value == "." or value.endswith("/"):
        fail("SPX-K328-PATH", f"{where} must be a repository-relative file path")
    return value


def git(repository: Path, *arguments: str) -> str:
    completed = subprocess.run(("git", *arguments), cwd=repository, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
    if completed.returncode:
        fail("SPX-K328-GIT", completed.stderr.decode("utf-8", "replace").strip() or f"git {' '.join(arguments)} failed")
    return completed.stdout.decode("ascii", "strict").strip()


def commit(repository: Path, value: str, where: str) -> str:
    resolved = git(repository, "rev-parse", "--verify", f"{value}^{{commit}}")
    if resolved != value:
        fail("SPX-K328-REVISION", f"{where} did not resolve to its exact commit")
    return resolved


def tools(value: Any, where: str) -> None:
    if not isinstance(value, dict):
        fail("SPX-K328-TOOLS", f"{where} must be an object")
    for name, version in value.items():
        text(name, f"{where} tool")
        text(version, f"{where} version")


def inventory(value: Any, where: str) -> list[str]:
    if not isinstance(value, dict):
        fail("SPX-K328-INVENTORY", f"{where} must be an object")
    exact_keys(value, INVENTORY_FIELDS, where)
    paths: list[str] = []
    for field in INVENTORY_FIELDS:
        entries = value[field]
        if not isinstance(entries, list) or not entries:
            fail("SPX-K328-INVENTORY", f"{where}.{field} must be a nonempty path list")
        accepted = [source_path(item, f"{where}.{field}") for item in entries]
        if accepted != sorted(set(accepted)):
            fail("SPX-K328-INVENTORY", f"{where}.{field} paths must be sorted and unique")
        paths.extend(accepted)
    if value["cargo_lock"] != ["Cargo.lock"]:
        fail("SPX-K328-INVENTORY", f"{where}.cargo_lock must be exactly Cargo.lock")
    if len(paths) != len(set(paths)):
        fail("SPX-K328-INVENTORY", f"{where} paths must not overlap across categories")
    return paths


def tracked_blobs(repository: Path, revision: str, paths: list[str], where: str) -> dict[bytes, tuple[bytes, bytes]]:
    # Read literal names, including pathspec metacharacters, in one tree walk.
    # Bind by exact path rather than relying on Git's tree traversal order.
    tree = subprocess.run(
        ("git", "--literal-pathspecs", "ls-tree", "-z", "--full-tree", revision, "--", *paths),
        cwd=repository, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, check=False,
    )
    if tree.returncode or (tree.stdout and not tree.stdout.endswith(b"\0")):
        fail("SPX-K328-GIT", f"{where} tree lookup failed")
    entries = {}
    for row in tree.stdout.split(b"\0")[:-1]:
        header, _, name = row.partition(b"\t")
        match = re.fullmatch(rb"(100644|100755) blob ([0-9a-f]{40})", header)
        if not match or not name or name in entries:
            fail("SPX-K328-SUBJECT", f"{where} must be a regular tracked file")
        entries[name] = (match[1], match[2])
    if set(entries) != {path.encode("utf-8") for path in paths}:
        fail("SPX-K328-GIT", f"{where} missing an exact tracked path")

    # A tree entry alone does not establish that the referenced blob exists.
    objects = subprocess.run(
        ("git", "cat-file", "--batch-check=%(objecttype)"), cwd=repository,
        input=b"".join(oid + b"\n" for _, oid in entries.values()),
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False,
    )
    if objects.returncode or objects.stdout != b"blob\n" * len(entries):
        fail("SPX-K328-GIT", f"{where} blob lookup failed")
    return entries


def validate_receipt(repository: Path, candidate: str, value: Any) -> str:
    if not isinstance(value, dict):
        fail("SPX-K328-RECEIPT", "receipt must be an object")
    identifier = text(value.get("id"), "receipt.id")
    state = text(value.get("state"), f"receipt {identifier}.state")
    if state == "pending":
        exact_keys(value, ("id", "state"), f"receipt {identifier}")
        return state
    if state == "waived":
        exact_keys(value, ("authority", "id", "reason", "scope", "state"), f"receipt {identifier}")
        if identifier != "baseline-preservation" or value["authority"] != "user" or value["scope"] != "local-full-profile-delegated-to-hosted-ci":
            fail("SPX-K328-WAIVER", "only the user's local full-profile baseline waiver is admitted")
        text(value["reason"], f"receipt {identifier}.reason")
        # A waiver is an explicit review input, never a passing test receipt.
        # This validator checks the declaration, not who authorized it.
        return state
    common = ("command", "execution_revision", "id", "passed", "state", "tool_versions")
    if state == "executed":
        exact_keys(value, common, f"receipt {identifier}")
    elif state == "reconciled":
        exact_keys(value, ("command", "execution_revision", "id", "inventory", "passed", "state", "tool_versions"), f"receipt {identifier}")
    else:
        fail("SPX-K328-STATE", f"receipt {identifier} has unsupported state {state!r}")
    if value["passed"] is not True:
        fail("SPX-K328-RESULT", f"receipt {identifier} did not pass")
    execution = commit(repository, revision(value["execution_revision"], f"receipt {identifier}.execution_revision"), f"receipt {identifier}.execution_revision")
    text(value["command"], f"receipt {identifier}.command")
    tools(value["tool_versions"], f"receipt {identifier}.tool_versions")
    if state == "executed":
        if execution != candidate:
            fail("SPX-K328-BINDING", f"receipt {identifier} was not executed at candidate_revision")
        return state
    paths = inventory(value["inventory"], f"receipt {identifier}.inventory")
    before = tracked_blobs(repository, execution, paths, f"receipt {identifier} execution subject")
    after = before if execution == candidate else tracked_blobs(
        repository, candidate, paths, f"receipt {identifier} candidate subject"
    )
    if before != after:
        fail("SPX-K328-DRIFT", f"receipt {identifier} declared subject changed")
    return state


def validate(record: Any, repository: Path) -> dict[str, Any]:
    if not isinstance(record, dict):
        fail("SPX-K328-RECORD", "record must be an object")
    exact_keys(record, ("candidate_revision", "outcome", "reason", "receipts", "schema"), "record")
    if record["schema"] != SCHEMA:
        fail("SPX-K328-SCHEMA", "record schema is not accepted-revision v1")
    candidate = commit(repository, revision(record["candidate_revision"], "candidate_revision"), "candidate_revision")
    if not isinstance(record["receipts"], list) or len(record["receipts"]) != len(RECEIPTS):
        fail("SPX-K328-INVENTORY", "record must contain every required receipt once")
    identifiers = tuple(text(item.get("id"), "receipt.id") if isinstance(item, dict) else "" for item in record["receipts"])
    if identifiers != RECEIPTS:
        fail("SPX-K328-INVENTORY", "receipts must use the fixed ordered inventory")
    states = [validate_receipt(repository, candidate, item) for item in record["receipts"]]
    outcome, reason = text(record["outcome"], "outcome"), text(record["reason"], "reason")
    if outcome == "validation-incomplete" and "pending" in states:
        return {"candidate_revision": candidate, "outcome": outcome, "reason": reason, "states": states}
    if outcome == "rung-1-retained" and "pending" not in states:
        return {"candidate_revision": candidate, "outcome": outcome, "reason": reason, "states": states}
    fail("SPX-K328-OUTCOME", "outcome does not match the receipt states; rung-2 promotion needs separate review")


def read_record(path: Path) -> Any:
    try:
        raw = path.read_bytes()
        value = json.loads(raw)
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        fail("SPX-K328-RECORD", f"cannot parse record: {error}")
    canonical = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode() + b"\n"
    if raw != canonical:
        fail("SPX-K328-CANONICAL", "record must be canonical JSON with one trailing LF")
    return value


class GateTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory(prefix="semaprax-k328-")
        self.repo = Path(self.temp.name)
        for command in (("git", "init", "-q"), ("git", "config", "user.email", "gate@example.invalid"), ("git", "config", "user.name", "gate")):
            subprocess.run(command, cwd=self.repo, check=True)
        for path in ("Cargo.lock", "fixture.txt", "generated.txt", "harness.py", "profile.spx", "selector.rs"):
            (self.repo / path).write_text(path + "\n", encoding="utf-8")
        subprocess.run(("git", "add", "."), cwd=self.repo, check=True)
        subprocess.run(("git", "commit", "-qm", "subject"), cwd=self.repo, check=True)
        self.head = git(self.repo, "rev-parse", "HEAD")

    def tearDown(self) -> None:
        self.temp.cleanup()

    def record(self) -> dict[str, Any]:
        receipts: list[dict[str, Any]] = [{"id": identifier, "state": "pending"} for identifier in RECEIPTS]
        receipts[0] = {"command": "scripts/kernel0-lean-gate.py", "execution_revision": self.head, "id": "lean-proof", "inventory": {"cargo_lock": ["Cargo.lock"], "fixtures": ["fixture.txt"], "generated_inputs": ["generated.txt"], "harness": ["harness.py"], "profile_sources": ["profile.spx"], "selector": ["selector.rs"]}, "passed": True, "state": "reconciled", "tool_versions": {"lean": "4.34.0"}}
        return {"candidate_revision": self.head, "outcome": "validation-incomplete", "reason": "remaining receipts are pending", "receipts": receipts, "schema": SCHEMA}

    def test_accepts_exact_reconciliation_with_complete_pending_inventory(self) -> None:
        self.assertEqual(validate(self.record(), self.repo)["states"][0], "reconciled")

    def test_wide_inventory_uses_two_git_reads_per_distinct_tree(self) -> None:
        record = self.record()
        fixtures = ["nested/file %03d.txt" % n for n in range(128)]
        fixtures += ["nested/[ab].txt", "nested/a.txt", "nested/µ.txt"]
        (self.repo / "nested").mkdir()
        for path in fixtures:
            (self.repo / path).write_text(path, encoding="utf-8")
        git(self.repo, "add", "nested")
        git(self.repo, "commit", "-qm", "wide inventory")
        execution = git(self.repo, "rev-parse", "HEAD")
        record["receipts"][0]["inventory"]["fixtures"] = sorted(fixtures)
        record["receipts"][0]["execution_revision"] = execution
        # A change outside the literal inventory must not invalidate a receipt.
        (self.repo / "nested/b.txt").write_text("unrelated", encoding="utf-8")
        git(self.repo, "add", "nested")
        git(self.repo, "commit", "-qm", "unrelated")
        for candidate, reads in [(execution, 2), (git(self.repo, "rev-parse", "HEAD"), 4)]:
            record["candidate_revision"] = candidate
            with patch.object(subprocess, "run", wraps=subprocess.run) as run:
                self.assertEqual(validate(record, self.repo)["states"][0], "reconciled")
            # Plus the two commit identity checks, independent of path count.
            self.assertEqual(run.call_count, reads + 2)

    def test_refuses_missing_file_directory_and_mode_drift(self) -> None:
        (self.repo / "dir").mkdir()
        (self.repo / "dir/inner").write_text("inner", encoding="utf-8")
        git(self.repo, "add", "dir")
        git(self.repo, "update-index", "--chmod=+x", "fixture.txt")
        git(self.repo, "commit", "-qm", "mode and directory")
        record = self.record()
        record["candidate_revision"] = git(self.repo, "rev-parse", "HEAD")
        with self.assertRaisesRegex(Refusal, "SPX-K328-DRIFT"):
            validate(record, self.repo)
        record["receipts"][0]["execution_revision"] = record["candidate_revision"]
        self.assertEqual(validate(record, self.repo)["states"][0], "reconciled")
        for name, code in [("dir", "SPX-K328-SUBJECT"), ("absent", "SPX-K328-GIT")]:
            record["receipts"][0]["inventory"]["fixtures"] = [name]
            with self.assertRaisesRegex(Refusal, code):
                validate(record, self.repo)

    def test_refuses_incomplete_or_unavailable_blob_batch(self) -> None:
        run = subprocess.run
        for output in (b"blob\n" * 5, b"blob\n" * 7, b"blob\n" * 5 + b"deadbeef missing\n"):
            def unavailable(command, **kwargs):
                if command[1] == "cat-file":
                    return subprocess.CompletedProcess(command, 0, stdout=output)
                return run(command, **kwargs)

            with patch.object(subprocess, "run", unavailable):
                with self.assertRaisesRegex(Refusal, "SPX-K328-GIT"):
                    validate(self.record(), self.repo)

    def test_explicit_baseline_waiver_does_not_claim_execution(self) -> None:
        record = self.record()
        record["receipts"] = [
            {"command": "focused selector", "execution_revision": self.head,
             "id": identifier, "passed": True, "state": "executed", "tool_versions": {}}
            for identifier in RECEIPTS
        ]
        record["receipts"][-1] = {
            "authority": "user", "id": "baseline-preservation",
            "reason": "User delegates the full profile to hosted CI.",
            "scope": "local-full-profile-delegated-to-hosted-ci", "state": "waived",
        }
        record["outcome"] = "rung-1-retained"
        self.assertEqual(validate(record, self.repo)["states"][-1], "waived")
        record["receipts"][-1]["passed"] = True
        with self.assertRaisesRegex(Refusal, "SPX-K328-KEYS"):
            validate(record, self.repo)

    def test_baseline_waiver_cannot_waive_a_focused_gate(self) -> None:
        record = self.record()
        record["receipts"][0] = {
            "authority": "user", "id": "lean-proof", "reason": "not run",
            "scope": "local-full-profile-delegated-to-hosted-ci", "state": "waived",
        }
        with self.assertRaisesRegex(Refusal, "SPX-K328-WAIVER"):
            validate(record, self.repo)

    def test_baseline_waiver_does_not_hide_pending_focused_gates(self) -> None:
        record = self.record()
        record["receipts"][-1] = {
            "authority": "user", "id": "baseline-preservation", "reason": "delegated",
            "scope": "local-full-profile-delegated-to-hosted-ci", "state": "waived",
        }
        record["outcome"] = "rung-1-retained"
        with self.assertRaisesRegex(Refusal, "SPX-K328-OUTCOME"):
            validate(record, self.repo)

    def test_refuses_declared_subject_drift(self) -> None:
        record = self.record()
        (self.repo / "fixture.txt").write_text("changed\n", encoding="utf-8")
        subprocess.run(("git", "add", "fixture.txt"), cwd=self.repo, check=True)
        subprocess.run(("git", "commit", "-qm", "drift"), cwd=self.repo, check=True)
        record["candidate_revision"] = git(self.repo, "rev-parse", "HEAD")
        with self.assertRaisesRegex(Refusal, "SPX-K328-DRIFT"):
            validate(record, self.repo)

    def test_refuses_missing_required_receipt(self) -> None:
        record = self.record()
        record["receipts"].pop()
        with self.assertRaisesRegex(Refusal, "SPX-K328-INVENTORY"):
            validate(record, self.repo)

    def test_refuses_symlink_in_declared_subject(self) -> None:
        record = self.record()
        target = subprocess.run(
            ("git", "hash-object", "-w", "--stdin"), cwd=self.repo,
            input=b"harness.py", stdout=subprocess.PIPE, check=True,
        ).stdout.decode("ascii").strip()
        subprocess.run(
            ("git", "update-index", "--add", "--cacheinfo", f"120000,{target},fixture.txt"),
            cwd=self.repo, check=True,
        )
        subprocess.run(("git", "commit", "-qm", "symlink subject"), cwd=self.repo, check=True)
        record["candidate_revision"] = git(self.repo, "rev-parse", "HEAD")
        record["receipts"][0]["execution_revision"] = record["candidate_revision"]
        with self.assertRaisesRegex(Refusal, "SPX-K328-SUBJECT"):
            validate(record, self.repo)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--record", type=Path)
    parser.add_argument("--repository", type=Path, default=Path.cwd())
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        if args.record is not None:
            parser.error("--self-test does not accept --record")
        return 0 if unittest.main(argv=[sys.argv[0]], exit=False).result.wasSuccessful() else 1
    if args.record is None:
        parser.error("--record is required unless --self-test is selected")
    try:
        report = validate(read_record(args.record), args.repository.resolve())
    except Refusal as error:
        print(error, file=sys.stderr)
        return 1
    print(json.dumps(report, sort_keys=True, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
