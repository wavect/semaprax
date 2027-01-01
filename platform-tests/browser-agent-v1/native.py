#!/usr/bin/env python3
"""Native C11 comparison for the exact Proposal bytes of the browser test.

    python3 -IB native.py --compiler ABS --scratch DIR --transcripts DIR
                          [--browser-report FILE]

browser.mjs writes accepted.json and denied.json. This script passes those
bytes to the compiler's own decoder (`semaprax agent client --proposal`), then
writes their fields as literals into a generated test module beside an
unmodified copy of examples/browser-agent. `semaprax test --target native`
compiles each case to a C11 executable and reports the i64 that it printed, so
every decision below is an observed native result. The script needs a host C
compiler and only the Python standard library. It contacts no network.

--scratch must be absent or empty. The generated project stays there for review.
--browser-report takes the JSON that browser.mjs printed and requires its
recorded decisions to equal the native ones. Without it, native decisions are
checked only against the fixture's expected values.

Limits: the native cases call the four chat.* exports with literal inputs. They
do not run the browser host, its stream or settlement checks, a tool, a
provider, or the native Agent lifecycle runtime. Proposal decoding happens in
the compiler process, not in the native executable.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

EXAMPLE = Path(__file__).resolve().parents[2] / "examples" / "browser-agent"
AGENT_SOURCE = "src/agent.spx"
TEST_SOURCE = "src/tests.spx"
AGENT_ID = "everyday.v2.agent"
FIELD = f"{AGENT_ID}.type.proposal"
CASE_ID = f"{AGENT_ID}.tests"
# The task and tool outcomes that browser.mjs uses.
OBJECTIVE = b"Read one bounded observation."
BUDGET = 100
MAX_PROPOSAL_BYTES = 65_536
I64_MAX = 2**63 - 1
COMMAND_TIMEOUT_S = 900
CASE_TIMEOUT_MS = 30_000


class Failure(Exception):
    pass


def require(condition, message):
    if not condition:
        raise Failure(message)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def command(compiler, *arguments):
    return subprocess.run(
        [str(compiler), *map(str, arguments)],
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=COMMAND_TIMEOUT_S,
        check=False,
    )


def shown(result):
    text = result.stderr or result.stdout
    return f"exit {result.returncode}: {text.decode('utf-8', 'replace')[-2000:]}"


def client(compiler, root, *options, agent=AGENT_ID):
    return command(
        compiler, "agent", "client", root / "semaprax.toml", "--agent", agent, *options
    )


def contract_bytes(compiler, root):
    result = client(compiler, root)
    require(result.returncode == 0, f"agent client failed, {shown(result)}")
    return result.stdout


def require_refusal(label, result, *expected):
    """A refusal prints its diagnostic and no contract."""
    text = result.stderr.decode("utf-8", "replace")
    require(result.returncode == 1, f"{label} was not refused, {shown(result)}")
    require(result.stdout == b"", f"{label} printed a contract")
    for part in expected:
        require(part in text, f"{label} lacks {part}, {shown(result)}")
    return {"case": label, "code": expected[0]}


def render(digest, fields):
    """Canonical Proposal bytes for the fields used as native literals."""
    document = {
        "schema": "semaprax.agent-proposal.v1",
        "agent_id": AGENT_ID,
        "proposal_schema_digest": digest,
        "value": {
            "fields": {
                f"{FIELD}.budget": str(fields["budget"]),
                f"{FIELD}.urgent": fields["urgent"],
                f"{FIELD}.sequence": str(fields["sequence"]),
            }
        },
    }
    return (json.dumps(document, separators=(",", ":")) + "\n").encode("utf-8")


def read_proposal(compiler, path, contract, digest):
    """Decode with the compiler, then read the same bytes as typed literals."""
    data = path.read_bytes()
    require(0 < len(data) <= MAX_PROPOSAL_BYTES, f"{path.name} has an invalid size")
    decoded = client(compiler, EXAMPLE, "--proposal", path)
    require(decoded.returncode == 0, f"{path.name} was not decoded, {shown(decoded)}")
    require(decoded.stdout == contract, f"decoding {path.name} changed the contract")
    values = json.loads(data)["value"]["fields"]
    fields = {
        "budget": int(values[f"{FIELD}.budget"]),
        "urgent": values[f"{FIELD}.urgent"],
        "sequence": int(values[f"{FIELD}.sequence"]),
    }
    require(type(fields["urgent"]) is bool, f"{path.name} urgent is not a bool")
    # The chat.* exports take sequence as i64, as the browser host passes it.
    require(fields["sequence"] <= I64_MAX, f"{path.name} sequence exceeds i64")
    # Ties the literals to the whole transcript, not only to the fields read.
    require(render(digest, fields) == data, f"{path.name} differs from its native literals")
    require(path.read_bytes() == data, f"{path.name} changed while it was decoded")
    return data, fields


def refusals(compiler, scratch, accepted, fields, digest):
    """Every document here is one edit away from the accepted transcript."""
    stale = "sha256:" + "0" * 64
    require(stale != digest, "the schema digest is the stale fixture")
    number = accepted.replace(
        f'"{FIELD}.budget":"{fields["budget"]}"'.encode(),
        f'"{FIELD}.budget":{fields["budget"]}'.encode(),
    )
    documents = [
        ("missing_line_feed", accepted[:-1], ("SPX-G550",)),
        ("malformed_json", accepted[:-2] + b"\n", ("SPX-G550",)),
        ("number_instead_of_string", number, ("SPX-G551", "value.representation")),
        ("stale_schema_digest", render(stale, fields), ("SPX-G551", "proposal_schema_digest")),
        (
            "stale_agent_identity",
            accepted.replace(
                f'"agent_id":"{AGENT_ID}"'.encode(), b'"agent_id":"everyday.v1.agent"'
            ),
            ("SPX-G551", "agent_id"),
        ),
    ]
    directory = scratch / "refused"
    directory.mkdir()
    rows = []
    for label, data, expected in documents:
        require(data != accepted, f"{label} did not change the transcript")
        path = directory / f"{label}.json"
        path.write_bytes(data)
        rows.append(
            require_refusal(label, client(compiler, EXAMPLE, "--proposal", path), *expected)
        )
    absent = client(compiler, EXAMPLE, agent="everyday.v2.absent")
    rows.append(require_refusal("undeclared_agent", absent, "SPX-G582"))
    return rows


def byte_array(data):
    return "[" + ", ".join(f"{byte}u8" for byte in data) + "]"


def proposal_arguments(fields):
    return f"{fields['budget']}, {str(fields['urgent']).lower()}, {fields['sequence']}"


def native_cases(accepted, denied):
    """(name, expected i64, outcome bytes or None, call) for each native root."""
    text = "array_as_slice(objective)"
    yes = proposal_arguments(accepted)
    no = proposal_arguments(denied)
    cases = [("initialize", 1, None, f"initialize({text}, {BUDGET})")]
    for turn, step in ((1, 2), (2, 0)):
        outcome = f"observation {turn}".encode()
        state = f"{text}, {BUDGET}, {turn}"
        cases += [
            (f"observe_{turn}", turn, None, f"observe({state})"),
            (f"accepted_{turn}", accepted["budget"], None, f"authorize({state}, {yes})"),
            (f"reduce_{turn}", step, outcome, f"reduce({state}, {yes}, array_as_slice(outcome), 0)"),
        ]
    cases.append(("denied_1", -1, None, f"authorize({text}, {BUDGET}, 1, {no})"))
    return cases


def driver_source(cases):
    """Canonical source: an authenticated Project refuses any other layout."""
    lines = [f"module {CASE_ID};"]
    for name in ("authorize", "initialize", "observe", "reduce"):
        lines.append(
            f'use function @id("chat.{name}") from everyday.v2.agent.lifecycle as {name};'
        )
    for name, _, outcome, call in cases:
        lines += ["", f'@id("{CASE_ID}.{name}")', f"fn test_{name}() -> i64", "{"]
        lines.append(f"    let objective = {byte_array(OBJECTIVE)};")
        if outcome is not None:
            lines.append(f"    let outcome = {byte_array(outcome)};")
        lines += [f"    {call}", "}"]
    lines += ["", f'@id("{CASE_ID}.main")', "fn main() -> i64", "{", "    0", "}"]
    return "\n".join(lines) + "\n"


def run_native(compiler, project, cases):
    """Return the i64 each native executable printed. Nonzero values are normal
    decisions here, so the command's own pass or fail verdict is not used."""
    result = command(
        compiler, "test", "--manifest-path", project / "semaprax.toml",
        "--target", "native", "--json", "--native-timeout-ms", CASE_TIMEOUT_MS,
    )
    try:
        report = json.loads(result.stdout)
    except ValueError:
        raise Failure(f"native test gave no report, {shown(result)}") from None
    require(
        isinstance(report, dict)
        and report.get("schema") == "semaprax.native-test.v1"
        and report.get("target") == "native",
        f"unexpected native report, {shown(result)}",
    )
    rows = {row["stable_id"]: row for row in report["cases"]}
    expected_ids = {f"{CASE_ID}.main", *(f"{CASE_ID}.{case[0]}" for case in cases)}
    require(len(report["cases"]) == len(rows), "the native report repeats a case")
    require(set(rows) == expected_ids, "the native report has other cases")
    for stable_id, row in rows.items():
        printed = f"{row['result']}\n"
        require(
            type(row["result"]) is int and row["exit_code"] == 0
            and row["stdout"] == printed and row["stderr"] == "",
            f"{stable_id}: {row['outcome']}",
        )
    require(rows[f"{CASE_ID}.main"]["result"] == 0, "the native main failed")
    observed = {case[0]: rows[f"{CASE_ID}.{case[0]}"]["result"] for case in cases}
    for name, expected, _, _ in cases:
        require(
            observed[name] == expected, f"{name}: native {observed[name]}, expected {expected}"
        )
    return observed


def decision(observed, turn, fields, granted, step):
    """The row shape that the browser host records. Integers are strings."""
    return {
        "turn": turn,
        "epoch": str(observed[f"observe_{turn}"]),
        "proposal": {
            "budget": str(fields["budget"]),
            "urgent": fields["urgent"],
            "sequence": str(fields["sequence"]),
        },
        "granted": str(observed[granted]),
        "step": None if step is None else str(observed[step]),
    }


def compare_browser(path, decisions):
    report = json.loads(path.read_bytes())
    require(
        report.get("schema") == "semaprax.browser-agent-browser-test.v1"
        and report.get("status") == "passed",
        "the browser report did not pass",
    )
    task = {"objective": OBJECTIVE.decode(), "budget": str(BUDGET)}
    require(report["transcripts"]["task"] == task, "the browser used another task")
    recorded = {row["name"]: row["decisions"] for row in report["cases"]}
    for transcript, case in (("accepted", "two_turns"), ("denied", "over_budget_denied")):
        require(
            recorded.get(case) == decisions[transcript],
            f"{case}: browser and native decisions differ",
        )


def parse_arguments():
    parser = argparse.ArgumentParser(description="Native browser-agent comparison")
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--transcripts", required=True, type=Path)
    parser.add_argument("--browser-report", type=Path)
    options = parser.parse_args()
    if not options.compiler.is_absolute():
        parser.error("--compiler must be an absolute path")
    if not (options.compiler.is_file() and os.access(options.compiler, os.X_OK)):
        parser.error("--compiler must name an executable file")
    return options


def compare(options):
    compiler = options.compiler
    # The compiler refuses symlinked Project paths, and macOS links /tmp.
    scratch = options.scratch.resolve()
    transcripts = options.transcripts.resolve()
    scratch.mkdir(parents=True, exist_ok=True)
    require(not any(scratch.iterdir()), "the scratch directory must be empty")

    manifest = (EXAMPLE / "semaprax.toml").read_bytes()
    agent = (EXAMPLE / AGENT_SOURCE).read_bytes()
    contract = contract_bytes(compiler, EXAMPLE)
    value = json.loads(contract)
    require(value["schema"] == "semaprax.browser-agent-contract.v1", "unknown contract schema")
    require(value["definition"]["agent_id"] == AGENT_ID, "the contract names another agent")
    digest = value["structured"]["properties"]["proposal_schema_digest"]["const"]

    accepted_bytes, accepted = read_proposal(
        compiler, transcripts / "accepted.json", contract, digest
    )
    denied_bytes, denied = read_proposal(compiler, transcripts / "denied.json", contract, digest)
    refused = refusals(compiler, scratch, accepted_bytes, accepted, digest)

    # Same manifest, paths and agent module. Only the test module is replaced.
    project = scratch / "project"
    (project / "src").mkdir(parents=True)
    (project / "semaprax.toml").write_bytes(manifest)
    (project / AGENT_SOURCE).write_bytes(agent)
    cases = native_cases(accepted, denied)
    driver = driver_source(cases).encode("utf-8")
    (project / TEST_SOURCE).write_bytes(driver)
    require(
        contract_bytes(compiler, project) == contract,
        "the native project has another Agent contract",
    )
    observed = run_native(compiler, project, cases)

    for path, expected in (
        (EXAMPLE / "semaprax.toml", manifest),
        (EXAMPLE / AGENT_SOURCE, agent),
        (project / "semaprax.toml", manifest),
        (project / AGENT_SOURCE, agent),
        (project / TEST_SOURCE, driver),
        (transcripts / "accepted.json", accepted_bytes),
        (transcripts / "denied.json", denied_bytes),
    ):
        require(path.read_bytes() == expected, f"{path} changed during the test")

    decisions = {
        "accepted": [
            decision(observed, turn, accepted, f"accepted_{turn}", f"reduce_{turn}")
            for turn in (1, 2)
        ],
        "denied": [decision(observed, 1, denied, "denied_1", None)],
    }
    if options.browser_report:
        compare_browser(options.browser_report, decisions)
    return {
        "schema": "semaprax.browser-agent-native-test.v1",
        "status": "passed",
        "compared_with": "browser report" if options.browser_report else "fixture expectations",
        "sha256": {
            "agent_source": sha256(agent),
            "contract": sha256(contract),
            "accepted": sha256(accepted_bytes),
            "denied": sha256(denied_bytes),
            "driver": sha256(driver),
        },
        "native_results": observed,
        "decisions": decisions,
        "refused": refused,
        "nonclaims": [
            "proposals are decoded by the compiler process, not the native executable",
            "the browser host, stream, settlement, tool and provider are not run natively",
            "the native Agent lifecycle runtime is not run",
            "no live provider was contacted",
        ],
    }


def main():
    options = parse_arguments()
    try:
        report = compare(options)
    except (
        Failure, OSError, ValueError, KeyError, TypeError, AttributeError,
        subprocess.TimeoutExpired,
    ) as error:
        report = {
            "schema": "semaprax.browser-agent-native-test.v1",
            "status": "failed",
            "error": f"{type(error).__name__}: {error}",
        }
    print(json.dumps(report, separators=(",", ":")))
    return 0 if report["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
