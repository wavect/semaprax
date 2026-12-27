"""Shared offline helpers for isolated, matched agent benchmark campaigns.

This module deliberately has no benchmark-oracle imports.  Each benchmark
supplies its own public seed-file list and independently owned acceptance
adapter, so loading one campaign cannot shadow another campaign's ``oracle``.
"""

from __future__ import annotations

from contextlib import ExitStack
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any, Callable, Iterable

USAGE_FIELDS = (
    "input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens",
)
CACHE_TTL_USAGE_FIELDS = (
    "cache_creation_ephemeral_5m_input_tokens", "cache_creation_ephemeral_1h_input_tokens",
)
ALL_USAGE_FIELDS = (*USAGE_FIELDS, *CACHE_TTL_USAGE_FIELDS)
PRICE_USD_PER_MTOK = {
    "input": 2.0, "cache_write_5m": 2.5, "cache_write_1h": 4.0,
    "cache_read": 0.2, "output": 10.0,
}
ARCHIVE_EXCLUDED_DIRS = {"node_modules", ".cache", "__pycache__", ".pytest_cache"}
MAX_LOG_BYTES = 1_000_000
TOKENIZER_PACKAGE = "@anthropic-ai/tokenizer"
TOKENIZER_VERSION = "0.0.4"
TOKENIZER_ENCODING = "package-bundled Claude BPE (`claude.json`), NFKC-normalized by countTokens"
AUTHORED_SUFFIXES = {
    ".spx", ".ts", ".tsx", ".js", ".mjs", ".cjs", ".py", ".sh", ".rs", ".json", ".jsonc",
    ".toml", ".yaml", ".yml", ".md", ".txt", ".lock", ".ini", ".cfg", ".conf", ".xml",
    ".properties", ".html", ".css",
}
AUTHORED_SPECIAL_NAMES = {".gitignore", "Makefile"}
AUTHORED_EXCLUDED_DIRS = {
    ".git", ".cache", ".mypy_cache", ".pytest_cache", ".ruff_cache", ".semaprax", ".spx-cache",
    "__pycache__", "acceptance-fixtures", "build", "coverage", "dist", "generated", "gen",
    "node_modules", "out", "target",
}
TOKENIZE_SCRIPT = r"""
const fs = require('node:fs');
const path = require('node:path');
const { createRequire } = require('node:module');
const root = process.argv[1];
const fromRoot = createRequire(path.join(root, '__codex_tokenizer__.js'));
const pkg = fromRoot('@anthropic-ai/tokenizer/package.json');
const { countTokens } = fromRoot('@anthropic-ai/tokenizer');
const request = JSON.parse(fs.readFileSync(0, 'utf8'));
const counts = request.map(file => ({path: file.path, tokens: countTokens(file.content)}));
process.stdout.write(JSON.stringify({version: pkg.version, counts}) + '\n');
"""


def bounded_text(value: bytes | str) -> str:
    """Keep the rendered UTF-8 log, including its truncation marker, within the cap."""
    head = value[:MAX_LOG_BYTES + 1]
    if isinstance(head, bytes):
        head = head.decode("utf-8", errors="replace")
    encoded = head.encode("utf-8")
    if len(encoded) <= MAX_LOG_BYTES:
        return head
    marker = "\n[truncated by campaign harness]\n"
    prefix = encoded[:MAX_LOG_BYTES - len(marker)]
    return prefix.decode("utf-8", errors="ignore") + marker


def digest(path: Path) -> str:
    value = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            value.update(chunk)
    return value.hexdigest()


def harness_source_inventory(repo: Path, relative_files: Iterable[str], *,
                             pinned: dict[str, str] | None = None) -> dict[str, str]:
    """Hash the harness source closure, retaining any revision-pinned file digests."""
    root = repo.resolve(strict=True)
    inventory = {}
    for relative in relative_files:
        if Path(relative).is_absolute() or ".." in Path(relative).parts:
            raise ValueError(f"campaign harness source escapes repository: {relative}")
        if pinned and relative in pinned:
            inventory[relative] = pinned[relative]
            continue
        source = root / relative
        if source.is_symlink() or not source.is_file():
            raise ValueError(f"campaign harness source is not a regular file: {relative}")
        try:
            source.resolve(strict=True).relative_to(root)
        except ValueError as error:
            raise ValueError(f"campaign harness source escapes repository: {relative}") from error
        inventory[relative] = digest(source)
    return inventory


def snapshot_harness_sources(artifacts: Path, current: dict[str, str], expected: dict[str, str],
                             read_source: Callable[[str], bytes], spec_path: str,
                             frozen_spec_sha256: str) -> dict[str, Any]:
    """Copy the planned files and recheck the complete snapshot before writing its manifest."""
    if current != expected:
        raise ValueError("campaign harness source changed after the immutable plan")
    destination = artifacts / "harness-source"
    try:
        destination.mkdir(parents=True)
    except FileExistsError as error:
        raise ValueError("campaign harness source snapshot must be new") from error
    with ExitStack() as cleanup:
        cleanup.callback(shutil.rmtree, destination)
        for relative, wanted in current.items():
            contents = read_source(relative)
            if hashlib.sha256(contents).hexdigest() != wanted:
                raise ValueError(f"campaign harness source changed while snapshotting: {relative}")
            target = destination / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(contents)
        for relative, wanted in current.items():
            if digest(destination / relative) != wanted:
                raise ValueError(f"campaign harness source snapshot hash differs: {relative}")
        snapshot = {
            "schema": "semaprax.codex-harness-source-snapshot.v1",
            "path": "harness-source",
            "files_sha256": current,
            "frozen_spec": {"path": spec_path, "sha256": frozen_spec_sha256, "source": "seed_files_sha256"},
        }
        (destination / "manifest.json").write_text(json.dumps(snapshot, indent=2, sort_keys=True) + "\n")
        cleanup.pop_all()
    return snapshot


def require_compiler_binding(settings: dict[str, Any], semaprax_bin: Path) -> None:
    """Recheck the planned compiler before preparing or dispatching paid work."""
    expected = settings.get("source_binary_sha256")
    if (not isinstance(expected, str) or len(expected) != 64
            or any(character not in "0123456789abcdef" for character in expected)):
        raise ValueError("campaign plan must bind a lowercase SHA-256 compiler binary hash")
    binary = semaprax_bin.expanduser().resolve(strict=True)
    if not binary.is_file() or digest(binary) != expected:
        raise ValueError("compiler binary differs from the immutable campaign plan")
    qualification = settings.get("qualification", {})
    if not isinstance(qualification, dict):
        raise ValueError("campaign qualification metadata must be an object")
    if any(key in qualification for key in ("compiler_source_commit", "compiler_binary_sha256")):
        source = qualification.get("compiler_source_commit")
        if (not isinstance(source, str) or not source
                or source != settings.get("compiler_source_commit")
                or qualification.get("compiler_binary_sha256") != expected):
            raise ValueError("requested compiler source or binary differs from qualification evidence")


def tokenizer_metadata(tokenizer_dir: str | Path | None) -> dict[str, Any] | None:
    if tokenizer_dir is None:
        return None
    root = Path(tokenizer_dir).expanduser().resolve(strict=True)
    package_root = root / "node_modules" / "@anthropic-ai" / "tokenizer"
    tiktoken_root = root / "node_modules" / "tiktoken"
    package_json, tiktoken_json = package_root / "package.json", tiktoken_root / "package.json"
    if not root.is_dir() or not package_json.is_file() or not tiktoken_json.is_file():
        raise ValueError("tokenizer-dir must contain @anthropic-ai/tokenizer and its tiktoken dependency")
    package = json.loads(package_json.read_text(encoding="utf-8"))
    dependency = json.loads(tiktoken_json.read_text(encoding="utf-8"))
    if package.get("name") != TOKENIZER_PACKAGE or package.get("version") != TOKENIZER_VERSION:
        raise ValueError(f"tokenizer-dir must contain {TOKENIZER_PACKAGE}@{TOKENIZER_VERSION}")
    node = shutil.which("node")
    if not node:
        raise ValueError("Node.js is required to use tokenizer-dir")
    node_version = subprocess.run([node, "--version"], text=True, capture_output=True, check=False)
    fingerprint = hashlib.sha256()
    for name, directory in (("anthropic-tokenizer", package_root), ("tiktoken", tiktoken_root)):
        for path in sorted(p for p in directory.rglob("*") if p.is_file() and not p.is_symlink()):
            relative = f"{name}/{path.relative_to(directory).as_posix()}"
            fingerprint.update(relative.encode("utf-8") + b"\0")
            with path.open("rb") as source:
                for chunk in iter(lambda: source.read(1024 * 1024), b""):
                    fingerprint.update(chunk)
    return {
        "package": TOKENIZER_PACKAGE, "version": package.get("version"), "dependency": "tiktoken",
        "dependency_version": dependency.get("version"), "encoding_identity": TOKENIZER_ENCODING,
        "claim": "legacy-Claude tokenizer proxy; not exact current-model or billing tokenization",
        "runtime": "node", "runtime_version": node_version.stdout.strip() if node_version.returncode == 0 else None,
        "tokenizer_dir": str(root), "fingerprint_sha256": fingerprint.hexdigest(),
    }


def codex_sessions_root() -> Path:
    """Follow the CLI's existing configured home; never replace account state."""
    configured = os.environ.get("CODEX_HOME")
    home = Path(configured).expanduser() if configured else Path.home() / ".codex"
    return (home / "sessions").resolve()


def _redact_rollout(value: Any) -> Any:
    if isinstance(value, dict):
        return {key: _redact_rollout(item) for key, item in value.items()
                if key.lower() not in {"creator_user", "creator_user_id", "creator_account_id",
                                      "account_id", "user_id", "email"}}
    if isinstance(value, list):
        return [_redact_rollout(item) for item in value]
    return value


def copy_task_rollout(thread_ids: list[str], workspace: Path, destination: Path,
                      sessions_root: Path | None = None) -> Path | None:
    """Copy the redacted rollout only after the full stream authenticates its ID and cwd."""
    if len(thread_ids) != 1 or not re.fullmatch(r"[0-9a-f-]{36}", thread_ids[0]):
        return None
    thread = thread_ids[0]
    root = sessions_root if sessions_root is not None else codex_sessions_root()
    matches = list(root.rglob(f"*{thread}.jsonl"))
    if len(matches) != 1:
        return None

    # A later duplicate metadata row or malformed JSON invalidates the entire copy.
    saw_meta = False
    with (matches[0].open(encoding="utf-8") as source,
          tempfile.TemporaryFile(mode="w+", encoding="utf-8") as staged):
        try:
            for line in source:
                record = json.loads(line)
                if isinstance(record, dict) and record.get("type") == "session_meta":
                    meta = record.get("payload")
                    if (saw_meta or not isinstance(meta, dict) or meta.get("id") != thread
                            or not isinstance(meta.get("cwd"), str)
                            or Path(meta["cwd"]).resolve() != workspace.resolve()):
                        return None
                    saw_meta = True
                staged.write(json.dumps(_redact_rollout(record), sort_keys=True) + "\n")
        except (json.JSONDecodeError, UnicodeDecodeError):
            return None
        if not saw_meta:
            return None
        staged.seek(0)
        with destination.open("w", encoding="utf-8") as output:
            shutil.copyfileobj(staged, output, length=64 * 1024)
    return destination


def require_authored_source_tokenizer(settings: dict[str, Any]) -> None:
    """A scored launch must retain a declared, unchanged final-file proxy."""
    declared = settings.get("authored_source_tokenizer")
    if (not isinstance(declared, dict)
            or declared.get("package") != TOKENIZER_PACKAGE
            or declared.get("version") != TOKENIZER_VERSION
            or declared.get("encoding_identity") != TOKENIZER_ENCODING
            or not isinstance(declared.get("tokenizer_dir"), str)
            or not isinstance(declared.get("fingerprint_sha256"), str)
            or re.fullmatch(r"[0-9a-f]{64}", declared["fingerprint_sha256"]) is None):
        raise ValueError("scored trial requires a declared pinned authored-source tokenizer; pass --tokenizer-dir")
    actual = tokenizer_metadata(declared["tokenizer_dir"])
    if actual != declared:
        raise ValueError("authored-source tokenizer differs from its pinned declaration")
    # Exercise the pinned local runtime/data before spending on a scored task.
    probe = tokenize_texts([{"path": "readiness-probe.txt", "content": "tokenizer readiness"}], declared)
    if len(probe) != 1 or type(probe[0]) is not int or probe[0] < 0:
        raise RuntimeError("authored-source tokenizer readiness returned invalid token counts")


def tokenize_texts(texts: list[dict[str, str]], metadata: dict[str, Any]) -> list[int]:
    completed = subprocess.run(
        [shutil.which("node") or "node", "-e", TOKENIZE_SCRIPT, metadata["tokenizer_dir"]],
        input=json.dumps(texts, ensure_ascii=False), text=True, capture_output=True, check=False,
        env={"PATH": __import__("os").environ.get("PATH", "")}, timeout=60,
    )
    if completed.returncode:
        raise RuntimeError(f"offline tokenizer failed: {bounded_text(completed.stderr)}")
    response = json.loads(completed.stdout)
    counts = response.get("counts")
    values = [item.get("tokens") for item in counts] if isinstance(counts, list) else []
    if response.get("version") != metadata["version"]:
        raise RuntimeError("tokenizer runtime version differs from pinned metadata")
    if len(values) != len(texts) or not all(isinstance(value, int) and value >= 0 for value in values):
        raise RuntimeError("offline tokenizer returned invalid token counts")
    return values


def is_authored_source_path(path: Path, additional_suffixes: frozenset[str]) -> bool:
    suffix = path.suffix.lower()
    if suffix in {".c", ".h"}:
        return False
    if suffix not in AUTHORED_SUFFIXES and suffix not in additional_suffixes and path.name not in AUTHORED_SPECIAL_NAMES:
        return False
    return suffix not in {".js", ".mjs", ".cjs"} or not any(
        path.with_suffix(extension).is_file() for extension in (".ts", ".tsx", *sorted(additional_suffixes))
    )


def authored_source_metrics(candidate: Path, metadata: dict[str, Any] | None, *,
                            exclude_verified_node_modules: bool = False,
                            additional_suffixes: frozenset[str] = frozenset()) -> dict[str, Any]:
    if metadata is None:
        return {"status": "unmeasured", "total_tokens": None, "files": [], "tokenizer": None}
    excluded_directories = AUTHORED_EXCLUDED_DIRS
    if exclude_verified_node_modules:
        excluded_directories = excluded_directories - {"node_modules", ".cache"}
    paths = []
    for directory, names, filenames in os.walk(candidate, followlinks=False):
        root = Path(directory)
        names[:] = [name for name in names if name not in excluded_directories]
        if exclude_verified_node_modules and root == candidate:
            names[:] = [name for name in names if name != "node_modules"]
            filenames = [name for name in filenames if name != "node_modules"]
        for name in filenames:
            path = root / name
            if not path.is_symlink() and path.is_file() and is_authored_source_path(path, additional_suffixes):
                paths.append(path)

    files, texts = [], []
    for path in sorted(paths):
        relative = path.relative_to(candidate).as_posix()
        raw = path.read_bytes()
        files.append({"path": relative, "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()})
        # read_text used universal newlines. Keep those tokenizer inputs while
        # binding the receipt's length and hash to the exact bytes just read.
        content = raw.decode("utf-8").replace("\r\n", "\n").replace("\r", "\n")
        del raw
        texts.append({"path": relative, "content": content})
    counts = tokenize_texts(texts, metadata)
    for row, count in zip(files, counts):
        row["tokens"] = count
    if exclude_verified_node_modules:
        excluded_directories = set(excluded_directories) | {"node_modules (receipt-verified root only)"}
    return {
        "status": "measured_proxy", "scope": "final_candidate_source_inventory_only; not cumulative authored edits or provider output",
        "total_tokens": sum(counts), "files": files, "excluded_directories": sorted(excluded_directories),
        "excluded_generated_extensions": [".c", ".h", "non-text/binary files"], "tokenizer": metadata,
    }


def archive_candidate(candidate: Path, archive: Path, *,
                      exclude_verified_node_modules: bool = False) -> tuple[dict[str, str], list[str]]:
    """Copy authored candidate files, excluding only dependency/cache directories."""
    excluded_paths: list[str] = []

    def ignore(directory: str, names: list[str]) -> set[str]:
        ignored = set()
        for name in names:
            path = Path(directory) / name
            relative = path.relative_to(candidate).as_posix()
            excluded = ARCHIVE_EXCLUDED_DIRS - ({"node_modules", ".cache"} if exclude_verified_node_modules else set())
            if ((name in excluded or (exclude_verified_node_modules and relative == "node_modules"))
                    and (path.is_dir() or path.is_symlink())):
                excluded_paths.append(path.relative_to(candidate).as_posix())
                ignored.add(name)
        return ignored

    if candidate.exists():
        shutil.copytree(candidate, archive, ignore=ignore)
    else:
        archive.mkdir(parents=True)
    hashes = {
        str(path.relative_to(archive)): digest(path)
        for path in sorted(archive.rglob("*")) if path.is_file()
    }
    return hashes, sorted(excluded_paths)


def create_seed_repository(
    source_repo: Path, source_commit: str, seed_repo: Path, seed_files: Iterable[str],
) -> dict[str, Any]:
    """Export exactly pinned public inputs into a fresh parentless Git repository."""
    expected = [path.lstrip("/") for path in seed_files]
    seed_repo.mkdir(parents=True)
    source_bytes: dict[str, bytes] = {}
    for relative in expected:
        exported = subprocess.run(
            ["git", "show", f"{source_commit}:{relative}"], cwd=source_repo,
            capture_output=True, check=False,
        )
        if exported.returncode:
            raise ValueError(f"pinned commit does not contain required benchmark file: {relative}")
        source_bytes[relative] = exported.stdout

    def git(*arguments: str) -> str:
        result = subprocess.run(
            ["git", *arguments], cwd=seed_repo, text=True, capture_output=True, check=False,
        )
        if result.returncode:
            raise RuntimeError(f"seed repository git {arguments[0]} failed: {bounded_text(result.stderr)}")
        return result.stdout.strip()

    git("init", "--quiet", "--template=")
    source_hashes: dict[str, str] = {}
    for relative, content in source_bytes.items():
        path = seed_repo / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
        source_hashes[relative] = hashlib.sha256(content).hexdigest()
    git("add", "--", *expected)
    commit = subprocess.run(
        ["git", "-c", "user.name=SEMAPRAX Benchmark", "-c", "user.email=benchmark@example.invalid",
         "-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "Pinned public benchmark inputs"],
        cwd=seed_repo, text=True, capture_output=True, check=False,
    )
    if commit.returncode:
        raise RuntimeError(f"seed repository commit failed: {bounded_text(commit.stderr)}")
    seed_commit = git("rev-parse", "HEAD")
    tree = git("ls-tree", "-r", "--name-only", "HEAD").splitlines()
    parents = git("rev-list", "--parents", "-n", "1", "HEAD").split()
    if tree != expected or parents != [seed_commit]:
        raise RuntimeError("fresh seed repository contains unexpected files or commit history")
    return {
        "source_repository_commit": source_commit,
        "source_files_sha256": source_hashes,
        "seed_repository_commit": seed_commit,
        "seed_files_sha256": source_hashes,
        "seed_repository": str(seed_repo),
    }


def _usage_values(usage: Any) -> dict[str, int | None]:
    if not isinstance(usage, dict):
        return {name: None for name in ALL_USAGE_FIELDS}
    aliases = {
        "input_tokens": ("input_tokens", "inputTokens"),
        "cache_creation_input_tokens": ("cache_creation_input_tokens", "cacheCreationInputTokens"),
        "cache_read_input_tokens": ("cache_read_input_tokens", "cacheReadInputTokens"),
        "output_tokens": ("output_tokens", "outputTokens"),
        "cache_creation_ephemeral_5m_input_tokens": (
            "cache_creation_ephemeral_5m_input_tokens", "ephemeral_5m_input_tokens", "ephemeral5mInputTokens",
        ),
        "cache_creation_ephemeral_1h_input_tokens": (
            "cache_creation_ephemeral_1h_input_tokens", "ephemeral_1h_input_tokens", "ephemeral1hInputTokens",
        ),
    }
    values = {field: next((usage[key] for key in keys if key in usage), None) for field, keys in aliases.items()}
    nested = usage.get("cache_creation", usage.get("cacheCreation"))
    if isinstance(nested, dict):
        for field, key in (
            ("cache_creation_ephemeral_5m_input_tokens", "ephemeral_5m_input_tokens"),
            ("cache_creation_ephemeral_1h_input_tokens", "ephemeral_1h_input_tokens"),
        ):
            if values[field] is None and key in nested:
                values[field] = nested[key]
    return {
        name: int(values[name])
        if isinstance(values[name], int) and not isinstance(values[name], bool) and values[name] >= 0 else None
        for name in ALL_USAGE_FIELDS
    }


def _sum_usage(rows: list[dict[str, int | None]]) -> dict[str, int | None]:
    # A known subtotal is not a complete receipt. Missing one message bucket
    # keeps that bucket unavailable until an independent final total supplies it.
    return {
        name: sum(row[name] for row in rows)
        if rows and all(row.get(name) is not None for row in rows) else None
        for name in ALL_USAGE_FIELDS
    }


def input_tokens_total(usage: dict[str, int | None]) -> int | None:
    values = [usage.get(field) for field in USAGE_FIELDS[:3]]
    return sum(values) if all(value is not None for value in values) else None


def legacy_net_input_metrics(turn_usage: list[dict[str, int | None]]) -> dict[str, int | None]:
    baseline = input_tokens_total(turn_usage[0]) if turn_usage else None
    required = USAGE_FIELDS[:3]
    complete = bool(turn_usage) and all(all(turn.get(field) is not None for field in required) for turn in turn_usage)
    per_turn_sum = sum(sum(turn[field] for field in required) for turn in turn_usage) if complete else None
    subtracted = baseline * len(turn_usage) if baseline is not None else None
    return {
        "first_turn_input_plus_cache_tokens": baseline,
        "per_turn_input_plus_cache_tokens_sum": per_turn_sum,
        "baseline_tokens_subtracted": subtracted,
        "net_input_tokens": per_turn_sum - subtracted if per_turn_sum is not None and subtracted is not None else None,
    }


def _claude_events(path: Path) -> Iterable[dict[str, Any] | None]:
    """Yield object records and mark malformed lines. Other JSON values carry no usage."""
    with path.open(encoding="utf-8", errors="replace") as stream:
        for line in stream:
            try:
                event = json.loads(line)
            except json.JSONDecodeError:
                yield None
            else:
                if isinstance(event, dict):
                    yield event


# The harness asks both arms for this script, so its first success is the same
# event in each language. It must be the last command whose status is reported:
# a pipe, `;` or `||` after it hides a failure.
_RUNS_OWN_TESTS = re.compile(r"""\s*(?:\w+=\S*\s+)*(?:(?:/\S*/)?(?:ba|z|da)?sh\s+(?:-\w+\s+)*)?[^\s;|&]*test\.sh["']?(?=\s|$)""")
FIRST_PASS_DEFINITION = (
    "the first call of the candidate's own test.sh that the provider reports without an error; a call whose "
    "status a later command hides is not judged and is counted in hidden_status_runs. The tests are the "
    "author's, so a pass is not acceptance"
)


def own_test_run(command: str) -> str | None:
    """`judged` when the call's status is that of test.sh, `hidden` when it is not, `None` without a run."""
    # A redirection such as `2>&1` or `&>log` is no separator.
    plain = re.sub(r"\d*>&\d|&>>?", ">", command)
    found = before = None
    for part in re.finditer(r"([^;|&\n]*)(&&|\|\||[;|&\n]|$)", plain):
        if _RUNS_OWN_TESTS.match(part[1]):
            # After `||` the script may not have run at all.
            found = "hidden" if before == "||" else "judged"
        before = part[2]
        # After `&&` the whole call succeeds only when the script did.
        if found == "judged" and part[2] not in ("&&", "") and plain[part.end():].strip():
            found = "hidden"
        if found == "judged" and part[2] == "&":
            found = "hidden"
    return found


def first_pass(path: Path) -> dict[str, Any]:
    """Model turns up to the first pass of the candidate's own tests, and the tokens on both sides of it."""
    order: list[str] = []
    usage: dict[str, dict[str, int | None]] = {}
    runs: dict[str, int] = {}
    hidden = failed = 0
    passed = None
    for event in _claude_events(path):
        message = event.get("message") if event else None
        if not isinstance(message, dict):
            continue
        blocks = message.get("content")
        blocks = [block for block in blocks if isinstance(block, dict)] if isinstance(blocks, list) else []
        if event.get("type") == "assistant" and isinstance(message.get("id"), str):
            identity = message["id"]
            if identity not in usage:
                order.append(identity)
                usage[identity] = dict.fromkeys(ALL_USAGE_FIELDS)
            usage[identity].update((name, value) for name, value in _usage_values(message.get("usage")).items()
                                   if value is not None)
            for block in blocks:
                command = block.get("input", {}).get("command") if isinstance(block.get("input"), dict) else None
                if block.get("type") != "tool_use" or not isinstance(command, str):
                    continue
                run = own_test_run(command)
                if run == "judged" and isinstance(block.get("id"), str):
                    runs[block["id"]] = order.index(identity) + 1
                elif run == "hidden" and passed is None:
                    hidden += 1
        elif event.get("type") == "user" and passed is None:
            for block in blocks:
                turn = runs.pop(block.get("tool_use_id"), None) if block.get("type") == "tool_result" else None
                if turn is None:
                    continue
                if block.get("is_error"):
                    failed += 1
                else:
                    passed = turn
                    break

    def spent(turns: list[str]) -> dict[str, int | None]:
        total = _sum_usage([usage[identity] for identity in turns])
        return {"input_plus_cache_tokens": input_tokens_total(total), "output_tokens": total["output_tokens"]}

    return {
        "definition": FIRST_PASS_DEFINITION,
        "turns_to_first_pass": passed,
        "turns_after_first_pass": len(order) - passed if passed is not None else None,
        "failed_runs_before_first_pass": failed,
        "hidden_status_runs_before_first_pass": hidden,
        "through_first_pass": spent(order[:passed]) if passed is not None else None,
        "after_first_pass": spent(order[passed:]) if passed is not None else None,
    }


def first_pass_summary(rows: list[dict[str, Any]]) -> dict[str, Any]:
    """The per-attempt values of one arm; an attempt without a judged pass stays `null`."""
    observed = [row.get("observed", {}).get("first_pass") or {} for row in rows]

    def tokens(side: str, name: str) -> list[int | None]:
        return [(item.get(side) or {}).get(name) for item in observed]

    turns = [item.get("turns_to_first_pass") for item in observed]
    return {
        "first_pass_definition": FIRST_PASS_DEFINITION,
        "turns_to_first_pass_per_attempt": turns,
        "attempts_without_first_pass": sum(turn is None for turn in turns),
        "input_plus_cache_tokens_through_first_pass_per_attempt": tokens("through_first_pass", "input_plus_cache_tokens"),
        "output_tokens_through_first_pass_per_attempt": tokens("through_first_pass", "output_tokens"),
        "input_plus_cache_tokens_after_first_pass_per_attempt": tokens("after_first_pass", "input_plus_cache_tokens"),
        "output_tokens_after_first_pass_per_attempt": tokens("after_first_pass", "output_tokens"),
    }


def stream_usage(path: Path, model_preference: str) -> dict[str, Any]:
    """Parse Claude stream JSONL, deduplicate message updates, preserve final totals."""
    raw_usage_by_id: dict[str, dict[str, int | None]] = {}
    updates: dict[str, int] = {}
    texts: dict[str, str] = {}
    message_models: set[str] = set()
    model_usage_models: set[str] = set()
    visible = ""
    tool_use_ids: set[str] = set()
    tool_use_without_id = 0
    result_event: dict[str, Any] | None = None
    invalid = 0
    for event in _claude_events(path):
        if event is None:
            invalid += 1
            continue
        if event.get("type") == "assistant":
            message = event.get("message")
            if isinstance(message, dict):
                model = message.get("model")
                if isinstance(model, str):
                    message_models.add(model)
                identity = message.get("id")
                if isinstance(identity, str) and identity not in raw_usage_by_id:
                    raw_usage_by_id[identity] = dict.fromkeys((*ALL_USAGE_FIELDS, "thinking_tokens"))
                usage = message.get("usage")
                if isinstance(identity, str) and isinstance(usage, dict):
                    receipt = raw_usage_by_id[identity]
                    receipt.update((name, value) for name, value in _usage_values(usage).items()
                                   if value is not None)
                    thinking = usage.get("thinking_tokens")
                    if type(thinking) is int and thinking >= 0:
                        receipt["thinking_tokens"] = thinking
                    updates[identity] = updates.get(identity, 0) + 1
                message_text = ""
                for block in message.get("content", []):
                    if isinstance(block, dict):
                        if block.get("type") == "text":
                            message_text += str(block.get("text", "")) + "\n"
                        elif block.get("type") == "tool_use":
                            tool_identity = block.get("id")
                            if isinstance(tool_identity, str):
                                tool_use_ids.add(tool_identity)
                            else:
                                tool_use_without_id += 1
                if isinstance(identity, str):
                    texts[identity] = message_text
                else:
                    visible += message_text
        if event.get("type") == "result":
            result_event = event
            model_usage = event.get("modelUsage")
            if isinstance(model_usage, dict):
                model_usage_models.update(str(model) for model in model_usage)
    # The historical per-turn totals use the four primary buckets. Preserve
    # TTL and thinking counts separately in each complete provider receipt.
    turns = [{name: receipt[name] for name in USAGE_FIELDS} for receipt in raw_usage_by_id.values()]
    totals = _sum_usage(turns)
    legacy_net = legacy_net_input_metrics(turns)
    first = turns[0] if turns else dict.fromkeys(ALL_USAGE_FIELDS)
    provider_usage = _usage_values(result_event.get("usage")) if isinstance(result_event, dict) else None
    final = provider_usage if provider_usage and any(value is not None for value in provider_usage.values()) else None
    model_totals = None
    final_total_discrepancies = {}
    if isinstance(result_event, dict):
        model_usage = result_event.get("modelUsage")
        if isinstance(model_usage, dict) and model_usage:
            # All model buckets belong to this receipt. Selecting only the
            # requested model would discard fallback/subagent usage.
            model_totals = _sum_usage([_usage_values(usage) for usage in model_usage.values()])
            if any(value is not None for value in model_totals.values()):
                final = model_totals
        if final is not None and provider_usage is not None:
            # Retain both provider projections. Without a reconciliation receipt,
            # conflicting totals are unavailable rather than choosing a favorite.
            for name in ALL_USAGE_FIELDS:
                if provider_usage[name] is not None and final[name] is not None and provider_usage[name] != final[name]:
                    final_total_discrepancies[name] = {"provider_result": provider_usage[name], "all_model_usage": final[name]}
            final = {name: None if name in final_total_discrepancies else
                     provider_usage[name] if provider_usage[name] is not None else final[name]
                     for name in ALL_USAGE_FIELDS}
    discrepancies: dict[str, Any] = {}
    if final is not None:
        for name in ALL_USAGE_FIELDS:
            if totals[name] is not None and final[name] is not None and totals[name] != final[name]:
                discrepancies[name] = {"per_turn_sum": totals[name], "final_result": final[name]}
        totals = {name: None if name in final_total_discrepancies else
                  final[name] if final[name] is not None else totals[name] for name in ALL_USAGE_FIELDS}
    cost = result_event.get("total_cost_usd") if isinstance(result_event, dict) else None
    if not valid_cost(cost):
        cost = None
    provider_turns = result_event.get("num_turns") if isinstance(result_event, dict) else None
    if isinstance(provider_turns, bool) or not isinstance(provider_turns, int) or provider_turns < 0:
        provider_turns = None
    return {
        "models_observed": sorted(message_models or model_usage_models),
        "assistant_message_models_observed": sorted(message_models),
        "model_usage_keys_observed": sorted(model_usage_models),
        "pricing_model_identities_observed": sorted(message_models | model_usage_models),
        "turns_with_usage": len(turns),
        "turn_usage_by_message": [
            {"message_id": identity, "usage": values}
            for identity, values in raw_usage_by_id.items()
        ],
        "turns_with_usage_definition": "observed deduplicated assistant message IDs, including unavailable usage; not tool calls or the provider's session turn count",
        "provider_reported_session_turns": provider_turns,
        "first_pass": first_pass(path),
        "legacy_net_input": legacy_net,
        "legacy_net_input_definition": (
            "sum of deduplicated per-turn input/cache-write/cache-read minus first-turn input/cache total multiplied by turn count; "
            "reproduces historical operational convention, not task-only model input"
        ),
        "usage": totals,
        "usage_totals_source": "final_result_with_per_turn_fallback" if final else "per_turn_deduplicated",
        "provider_reported_api_equivalent_total_cost_usd": cost,
        "provider_reported_api_equivalent_cost_note": (
            "result.total_cost_usd from the provider stream, when supplied; not a receipt or account-billed amount"
        ),
        "model_usage_totals": model_totals,
        "provider_result_usage": provider_usage,
        "final_total_discrepancies": final_total_discrepancies,
        "usage_updates_per_message": updates,
        "usage_discrepancies": discrepancies,
        "first_turn_usage": first,
        "fixed_context_tokens_in_this_session": None,
        "fixed_context_note": "Not isolated within this transcript; calibration is a separate proxy.",
        "visible_output_bytes": len((visible + "".join(texts.values())).encode("utf-8")),
        "tool_use_events": len(tool_use_ids) + tool_use_without_id,
        "provider_output_tokens": totals["output_tokens"],
        "result_event": result_event,
        "invalid_stream_lines": invalid,
    }


def cache_write_pricing(usage: dict[str, int | None]) -> dict[str, Any]:
    total = usage.get("cache_creation_input_tokens")
    five, hour = (usage.get(field) for field in CACHE_TTL_USAGE_FIELDS)
    if total is None and five is not None and hour is not None:
        total = five + hour
    if total is None:
        return {"basis": "unavailable", "five_minute_tokens": None, "one_hour_tokens": None}
    if five is not None and hour is not None:
        if five + hour != total:
            return {"basis": "inconsistent_provider_ttl_breakdown", "five_minute_tokens": five,
                    "one_hour_tokens": hour}
        return {"basis": "provider_ttl_breakdown", "five_minute_tokens": five, "one_hour_tokens": hour}
    if five is not None:
        if five > total:
            return {"basis": "inconsistent_provider_ttl_breakdown", "five_minute_tokens": five,
                    "one_hour_tokens": None}
        return {"basis": "provider_ttl_breakdown_and_total", "five_minute_tokens": five,
                "one_hour_tokens": total-five}
    if hour is not None:
        if hour > total:
            return {"basis": "inconsistent_provider_ttl_breakdown", "five_minute_tokens": None,
                    "one_hour_tokens": hour}
        return {"basis": "provider_ttl_breakdown_and_total", "five_minute_tokens": total-hour,
                "one_hour_tokens": hour}
    return {"basis": "assumed_all_cache_writes_5m", "five_minute_tokens": total, "one_hour_tokens": 0}


def valid_cost(value: Any) -> bool:
    # Reject booleans and integers too large for the floating-point ledger.
    return type(value) in (int, float) and 0 <= value <= sys.float_info.max


def validate_budget(cap: Any) -> None:
    if cap is not None and (not valid_cost(cap) or cap == 0):
        raise ValueError("max-budget-usd must be positive and finite when supplied")


def validate_prices(prices: Any) -> None:
    if (not isinstance(prices, dict) or set(prices) != set(PRICE_USD_PER_MTOK)
            or not all(valid_cost(rate) for rate in prices.values())):
        raise ValueError("rate card must provide finite nonnegative prices for every usage bucket")


def validate_campaign_costs(settings: dict[str, Any]) -> None:
    validate_budget(settings.get("max_budget_usd"))
    if "price_book" in settings:
        book = settings["price_book"]
        validate_prices(book.get("per_million_tokens") if isinstance(book, dict) else None)
    else:
        validate_prices(PRICE_USD_PER_MTOK)


def cost_sum(values: list[float]) -> float:
    if not all(valid_cost(value) for value in values):
        raise ValueError("costs must be finite and nonnegative")
    try:
        total = sum(values)
    except OverflowError as error:
        raise ValueError("cost total must be finite") from error
    if not valid_cost(total):
        raise ValueError("cost total must be finite")
    return total


def rate_card_estimate_details(
    usage: dict[str, int | None],
    per_million_prices: dict[str, float] | None = None,
    *, model_usage_keys: list[str] | None = None,
) -> dict[str, Any]:
    prices = PRICE_USD_PER_MTOK if per_million_prices is None else per_million_prices
    validate_prices(prices)
    cache = cache_write_pricing(usage)
    if model_usage_keys is not None and len(model_usage_keys) > 1:
        # Totals still describe every model in the receipt, but one model's
        # rate card cannot price an unpartitioned mixed-model aggregate.
        return {"usd": None, "cache_write_pricing": cache}
    required = ("input_tokens", "cache_read_input_tokens", "output_tokens")
    known = cache["basis"] not in {"unavailable", "inconsistent_provider_ttl_breakdown"}
    if not all(usage.get(key) is not None for key in required) or not known:
        return {"usd": None, "cache_write_pricing": cache}
    try:
        amount = (
            usage["input_tokens"] * prices["input"]
            + cache["five_minute_tokens"] * prices["cache_write_5m"]
            + cache["one_hour_tokens"] * prices["cache_write_1h"]
            + usage["cache_read_input_tokens"] * prices["cache_read"]
            + usage["output_tokens"] * prices["output"]
        ) / 1_000_000
    except OverflowError as error:
        raise ValueError("estimated cost must be finite") from error
    if not valid_cost(amount):
        raise ValueError("estimated cost must be finite and nonnegative")
    return {"usd": round(amount, 6), "cache_write_pricing": cache}


def observed_model_matches(observed: Any, expected_observed_id: Any) -> bool:
    return isinstance(expected_observed_id, str) and observed == [expected_observed_id]


def claude_command(settings: dict[str, Any], prompt: str) -> list[str]:
    validate_campaign_costs(settings)
    command = [
        "claude", "--print", "--output-format", "stream-json", "--verbose", "--model", settings["model"],
        "--effort", settings["effort"], "--no-session-persistence", "--permission-mode", "acceptEdits",
        "--permission-prompts", "none", "--restricted", "--strict-mcp-config", "--tools",
        "Bash,Read,Edit,Write,Glob,Grep", "--allowedTools", "Bash,Read,Edit,Write,Glob,Grep",
    ]
    if settings.get("max_budget_usd") is not None:
        command.extend(["--max-budget-usd", str(settings["max_budget_usd"])])
    return [*command, "--", prompt]


def add_seed_worktree(seed_repo: Path, workspace: Path, seed_commit: str, seed_files: Iterable[str]) -> str | None:
    added = subprocess.run(["git", "worktree", "add", "--detach", str(workspace), seed_commit],
                           cwd=seed_repo, text=True, capture_output=True, check=False)
    if added.returncode:
        return f"worktree creation failed: {bounded_text(added.stderr)}"
    tracked = subprocess.run(["git", "ls-files"], cwd=workspace, text=True, capture_output=True, check=False)
    if tracked.returncode:
        return f"minimal seed inventory check failed: {bounded_text(tracked.stderr)}"
    visible = sorted(str(path.relative_to(workspace)) for path in workspace.rglob("*")
                     if path.is_file() and ".git" not in path.parts)
    expected = sorted(path.lstrip("/") for path in seed_files)
    tracked_paths = sorted(tracked.stdout.splitlines())
    return None if visible == expected and tracked_paths == expected else (
        f"minimal seed checkout exposed unexpected files: visible={visible}, tracked={tracked_paths}"
    )


def run_claude(command: list[str], workspace: Path, env: dict[str, str], stream_path: Path,
               stderr_path: Path, timeout_seconds: int) -> dict[str, Any]:
    started, timed_out = time.monotonic(), False
    try:
        with stream_path.open("wb") as output, stderr_path.open("wb") as errors:
            process = subprocess.Popen(command, cwd=workspace, stdout=output, stderr=errors, env=env)
            try:
                exit_code = process.wait(timeout=timeout_seconds)
            except subprocess.TimeoutExpired:
                timed_out = True
                process.terminate()
                try:
                    exit_code = process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    exit_code = process.wait()
        failure = None
    except OSError as error:
        exit_code, failure = None, str(error)
    return {"process_exit_code": exit_code, "timed_out": timed_out,
            "elapsed_seconds": round(time.monotonic() - started, 3), "failure": failure}


def save_json(path: Path, value: Any) -> None:
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    temporary.replace(path)
