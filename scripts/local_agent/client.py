"""One operator-selected Project, policy and compiler. Only stdin is delegated."""

import argparse
import json
import re
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "package_proposals")]
from snapshot import digest, encode, read, require, snapshot  # noqa: E402
from transport import Session  # noqa: E402
from workflow import run  # noqa: E402

FIXED = {
    "schema": "semaprax.workspace-host-policy.v7",
    "candidate_prepare": True,
    "diagnostics": True,
    "build_enabled": False,
    "git_commit": None,
    "frontend_cache": False,
    "candidate_archives": [],
    "semantic_cache": False,
    "semantic_cache_entry": None,
    "draft_archives": [],
    "read_batch_workers": None,
}
MAX_FRAME = 65536


def unique(items):
    result = dict(items)
    require(len(items) == len(result), "duplicate field")
    return result


def decode(raw):
    try:
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
        require(isinstance(value, dict), "expected object")
        encode(value)
    except (ValueError, RecursionError):
        raise ValueError("invalid JSON object") from None
    return value


def validate(policy):
    require(
        set(policy) == {"schema", "host", "editable", "max_output_bytes", "timeout_ms"}
        and policy["schema"] == "semaprax.local-agent-policy.v1",
        "unknown policy",
    )
    host = policy["host"]
    require(
        isinstance(host, dict)
        and "test_policy" in host
        and encode({k: v for k, v in host.items() if k != "test_policy"})
        == encode(FIXED),
        "host permissions refused",
    )
    limits = host["test_policy"]
    require(
        isinstance(limits, dict)
        and set(limits) == {"max_steps", "max_execution_bytes", "max_report_bytes"}
        and all(type(n) is int and n > 0 for n in limits.values()),
        "invalid test limits",
    )
    for field, cap in (("timeout_ms", 120000), ("max_output_bytes", 16 * 1024 * 1024)):
        n = policy[field]
        require(type(n) is int and 0 < n <= cap, "invalid session limit")
    targets = policy["editable"]
    require(
        isinstance(targets, list)
        and 1 <= len(targets) <= 64
        and all(
            isinstance(t, str) and re.fullmatch(r"[a-zA-Z0-9._-]{1,256}", t)
            for t in targets
        )
        and targets == sorted(set(targets)),
        "invalid target allowlist",
    )


def authorize(request, policy, pin):
    if request == {"operation": "inspect"}:
        return
    require(
        request.get("operation") in ("test", "cancel")
        and set(request)
        == {"operation", "target_id", "image_revision", "replacement", "policy_digest"},
        "operation or arguments refused",
    )
    require(request.pop("policy_digest") == pin, "policy changed")
    require(request["target_id"] in policy["editable"], "protected target")


def operate(args, frame):
    evidence = {
        "schema": "semaprax.local-agent-receipt.v1",
        "request_digest": digest(frame) if len(frame) <= MAX_FRAME else None,
        "published": False,
        "started": False,
        "settled": True,
    }
    session = None
    try:
        require(len(frame) <= MAX_FRAME, "request limit")
        request = decode(frame)
        require(
            all(
                p.is_absolute() and p.resolve(strict=True) == p
                for p in (args.compiler, args.policy, args.project)
            ),
            "path alias",
        )
        require(
            not args.policy.is_relative_to(args.project)
            and not args.compiler.is_relative_to(args.project),
            "protected path inside project",
        )
        raw = read(args.policy, MAX_FRAME)
        evidence["policy_digest"] = digest(raw)
        policy = decode(raw)
        validate(policy)
        authorize(request, policy, evidence["policy_digest"])
        scratch = Path(tempfile.gettempdir()).resolve(strict=True)
        require(not scratch.is_relative_to(args.project), "scratch inside project")
        with tempfile.TemporaryDirectory(dir=scratch, prefix="spx-agent-") as directory:
            root = Path(directory)
            project = root / "app"
            held = snapshot(args.project, project)
            evidence["tree_digest"] = held
            host = root / "host.json"
            host.write_bytes(encode(policy["host"]))
            session = Session(
                args.compiler,
                project / "semaprax.toml",
                host,
                timeout_ms=policy["timeout_ms"],
                max_output_bytes=policy["max_output_bytes"],
            )
            with session:
                result = run(session, request)
            require(session.settled, "unsettled process")
            require(
                snapshot(project) == held == snapshot(args.project), "project changed"
            )
            require(
                read(args.policy, MAX_FRAME) == raw
                and host.read_bytes() == encode(policy["host"]),
                "policy changed",
            )
            if result["operation"] == "inspect":
                for function in result["functions"]:
                    function["editable"] = function["id"] in policy["editable"]
        evidence["result"] = result
    except (
        OSError,
        RuntimeError,
        TypeError,
        KeyError,
        OverflowError,
        UnicodeError,
        json.JSONDecodeError,
    ):
        evidence["refused"] = "invalid input or host failure"
    except ValueError as exc:
        # Application errors are constants or stable compiler codes.
        evidence["refused"] = str(exc)
    if session is not None:
        evidence.update(
            started=session.started,
            settled=session.settled,
            output_bytes=session.output_bytes,
        )
    return evidence


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "project", "policy"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    # Read a single LF-delimited request. The operator owns the process and argv.
    receipt = operate(args, sys.stdin.buffer.readline(MAX_FRAME + 1))
    sys.stdout.buffer.write(encode(receipt))
    return int(
        "refused" in receipt
        or (
            receipt["result"]["operation"] == "test"
            and receipt["result"]["passed"] is not True
        )
    )


if __name__ == "__main__":
    sys.exit(main())
