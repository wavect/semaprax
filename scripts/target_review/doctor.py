"""Review one doctor observation or compare two reports from the same scope."""

import hashlib
import json
import re
import sys
from dataclasses import dataclass

ROLES = {"native": "clang", "web": "node", "contributor": "rust"}
FACTS = ("semaprax", "os", "arch", "release")
NO_PROFILE = "an explicit offline profile is required; use --profile <id>"
NOT_PROBED = "not probed: no admitted offline profile"
LIMIT = 65536


def require(ok, code="invalid-observation"):
    if not ok:
        raise Refused(code)


class Refused(ValueError):
    """Only these fixed reason codes cross the CLI boundary."""


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate-key")
        result[key] = value
    return result


def fields(obj, *names):
    require(type(obj) is dict and set(obj) == set(names))


def version(token):
    # Match the complete token checked by src/doctor/version_token.rs.
    prefix, _, build = token.partition("+")
    core, _, pre = prefix.partition("-")
    for group, numeric in ((pre, True), (build, False)):
        for part in group.split(".") if group else ():
            require(re.fullmatch(r"[a-zA-Z0-9-]+", part))
            require(
                not (
                    numeric
                    and part.isdecimal()
                    and len(part) > 1
                    and part.startswith("0")
                )
            )
    require("+" not in token or build)
    require("-" not in prefix or pre)
    parts = core.split(".")
    require(
        len(parts) == 3 and all(re.fullmatch(r"0|[1-9][0-9]{0,19}", x) for x in parts)
    )
    nums = tuple(map(int, parts))
    require(max(nums) < 2**64)
    return nums


def successful(tool, text):
    require(text == text.strip())
    if tool == "node":
        require(version(text.removeprefix("v"))[0] >= 22)
    elif tool == "rust":
        require(text.startswith("rustc ") and version(text.split()[1])[:2] >= (1, 88))
    else:
        # Keep the entire opaque display string. A displayed path or version
        # can itself contain parentheses and cannot identify an executable.
        require(re.fullmatch(r"(?:/|[A-Za-z]:[\\/]|\\\\).+? \(\S(?:.*\S)?\)", text))


def profile_scope(row):
    text = row["detail"]
    if row["status"] == "failed" and text == NO_PROFILE:
        return "missing", None
    observed = row["status"] == "ok"
    suffix = (
        "; checks describe this profile only"
        if observed
        else " is unavailable on this host"
    )
    match = re.fullmatch(
        r"offline profile `([a-z][a-z0-9-]{0,63})`" + re.escape(suffix), text
    )
    require(match, "invalid-profile")
    return ("observed" if observed else "unavailable"), match[1]


@dataclass(frozen=True)
class Observation:
    digest: str
    target: str
    scope: tuple
    profile: str
    tools: dict

    @property
    def status(self):
        return (
            "ok" if all(state == "ok" for state, _ in self.tools.values()) else "failed"
        )


def parse(raw):
    require(
        0 < len(raw) <= LIMIT
        and raw.endswith(b"\n")
        and raw.count(b"\n") == 1
        and b"\r" not in raw,
        "invalid-frame",
    )
    data = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
    fields(data, "schema", "target", "checks")
    require(data["schema"] == "semaprax.doctor.v1")
    target = data["target"]
    require(type(target) is str and (target == "all" or target in ROLES))
    roles = list(ROLES) if target == "all" else [target]
    ids = [*FACTS, "profile", *(ROLES[r] for r in roles)]
    checks = data["checks"]
    require(type(checks) is list and len(checks) == len(ids))
    by_id = {}
    for key, row in zip(ids, checks, strict=True):
        fields(row, "id", "required", "status", "detail")
        require(
            row["id"] == key
            and row["required"] is True
            and row["status"] in ("ok", "failed")
        )
        detail = row["detail"]
        require(type(detail) is str and detail.strip() and len(detail.encode()) <= 8192)
        require(not re.search(r"[\x00-\x1f\x7f-\x9f]", detail))
        by_id[key] = row
    require(all(by_id[k]["status"] == "ok" for k in FACTS))
    facts = tuple(by_id[k]["detail"] for k in FACTS)
    version(facts[0])
    require(all(re.fullmatch(r"[a-zA-Z0-9_.-]{1,64}", s) for s in facts[1:3]))
    require(facts[3] in ("debug", "release"))
    profile, selector = profile_scope(by_id["profile"])
    tools = {}
    for role in roles:
        tool = ROLES[role]
        check = by_id[tool]
        text = check["detail"]
        passed = check["status"] == "ok"
        if profile != "observed":
            require(not passed and text == NOT_PROBED, "inconsistent-observation")
            state = "unobserved"
        else:
            require(text != NOT_PROBED, "inconsistent-observation")
            if passed:
                successful(tool, text)
            state = "ok" if passed else "blocked"
        tools[role] = (state, text)
    return Observation(
        "sha256:" + hashlib.sha256(raw).hexdigest(),
        target,
        (*facts, target, selector),
        profile,
        tools,
    )


def change(tool, previous, current):
    was, old = previous
    state, new = current
    if state == "unobserved":
        return "unobserved"
    if was == "unobserved":
        return "observed"
    if state != was:
        return "recovered" if state == "ok" else "newly-blocked"
    if old == new:
        return "unchanged"
    if state == "ok":
        if tool == "clang" and old.partition(" (")[0] != new.partition(" (")[0]:
            return "observation-drift"
        return "version-drift"
    return "failure-drift"


def review(now, previous=None):
    rows = []
    report = dict(
        schema="semaprax.target-review.v1",
        authority="none",
        source=now.digest,
        target=now.target,
        status=now.status,
        profile=now.profile,
        targets=rows,
    )
    if previous:
        require(now.scope == previous.scope, "scope-mismatch")
        report.update(previous=previous.digest, previousStatus=previous.status)
    for role, observation in now.tools.items():
        state, _ = observation
        if state == "unobserved":
            action = "provide-profile" if now.profile == "missing" else "check-profile"
        else:
            action = "review-tool" if state == "blocked" else "none"
        row = dict(target=role, tool=ROLES[role], state=state, action=action)
        if previous:
            row["change"] = change(ROLES[role], previous.tools[role], observation)
        rows.append(row)
    return report


def render(report, lines):
    if not lines:
        return (json.dumps(report, separators=(",", ":")) + "\n").encode()
    header = " ".join(report[k] for k in ("target", "status", "profile", "source"))
    rows = [header]
    if "previous" in report:
        rows.append("previous " + report["previousStatus"] + " " + report["previous"])
    for row in report["targets"]:
        fields = [row[key] for key in ("target", "tool", "state", "action")]
        if "change" in row:
            fields.append(row["change"])
        rows.append(" ".join(fields))
    return ("\n".join(rows) + "\n").encode()


def run(argv, reader):
    args = iter(argv)
    seen = set()
    budget = 4096
    for arg in args:
        require(
            arg in ("--lines", "--max-bytes", "--compare") and arg not in seen,
            "invalid-options",
        )
        seen.add(arg)
        if arg == "--max-bytes":
            raw = next(args, "")
            require(
                re.fullmatch("[1-9][0-9]{0,3}", raw) and int(raw) <= 4096,
                "invalid-options",
            )
            budget = int(raw)
    previous = parse(reader.readline(LIMIT + 1)) if "--compare" in seen else None
    now = parse(reader.readline(LIMIT + 1))
    require(not reader.read(1), "unexpected-input")
    output = render(review(now, previous), "--lines" in seen)
    require(len(output) <= budget, "budget-exceeded")
    return int(now.status != "ok"), output


def main():
    if sys.argv[1:] == ["--help"]:
        print("doctor.py [--compare] [--lines] [--max-bytes 1..4096] < doctor.jsonl")
        return 0
    try:
        status, output = run(sys.argv[1:], sys.stdin.buffer)
    except Refused as exc:
        print(str(exc), file=sys.stderr)
        return 2
    except (ValueError, RecursionError, OSError):
        print("invalid-input", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(output)
    return status


if __name__ == "__main__":
    sys.exit(main())
