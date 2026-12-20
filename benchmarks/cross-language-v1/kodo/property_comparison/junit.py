"""Independently replay and measure the live JUnit property witness view."""

import argparse
import json
import os
import re
from pathlib import Path
import sys
import tempfile
import xml.etree.ElementTree as ET

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parents[1] / "repair_context"))
from run import digest, file_digest, invoke, require, source_digest  # noqa: E402

MAX_XML = 65536


def expected_status(obs):
    require(type(obs) is dict, "observation")
    if obs.get("outcome") == "counterexample":
        require(
            type(obs.get("ensures_index")) is int and obs["ensures_index"] >= 0,
            "counterexample clause",
        )
        for key in ("original", "reduced"):
            value = obs.get(key)
            require(
                type(value) is dict
                and type(value.get("arguments")) is list
                and type(value.get("result")) is str,
                "counterexample values",
            )
            require(
                all(
                    type(arg) is dict
                    and set(arg) == {"name", "value"}
                    and type(arg["name"]) is str
                    and type(arg["value"]) is str
                    for arg in value["arguments"]
                ),
                "counterexample arguments",
            )
        return 3, "counterexample", "failure"
    if (
        obs.get("outcome") == "no_counterexample_observed"
        and type(obs.get("passed")) is int
        and obs["passed"] > 0
        and type(obs.get("runtime")) is int
        and obs["runtime"] == 0
        and type(obs.get("ensures")) is int
        and obs["ensures"] > 0
    ):
        return 0, "sampled", "system-out"
    require(
        obs.get("outcome") in ("no_counterexample_observed", "deferred"),
        "unknown observation",
    )
    return 4, "inconclusive", "error"


def inspect_xml(wire, report):
    require(
        type(wire) is bytes
        and 0 < len(wire) <= MAX_XML
        and wire.endswith(b"\n")
        and wire.startswith(b'<?xml version="1.0" encoding="UTF-8"?>\n'),
        "XML framing",
    )
    require(
        b"<!" not in wire
        and b"<?" not in wire[len(b'<?xml version="1.0" encoding="UTF-8"?>') :],
        "XML declarations",
    )
    try:
        root = ET.fromstring(wire)
    except (ET.ParseError, ValueError) as error:
        raise ValueError("invalid XML") from error
    require(
        type(report) is dict
        and report.get("schema") == "semaprax.property-witness.v1"
        and report.get("authority") == "none",
        "report identity",
    )
    require(
        type(report.get("stable_id")) is str
        and bool(report["stable_id"])
        and type(report.get("seed")) is str
        and report["seed"].isdigit(),
        "report metadata",
    )
    require(
        all(
            type(report.get(k)) is str
            and re.fullmatch(r"sha256:[0-9a-f]{64}", report[k])
            for k in ("revision", "source_sha256")
        ),
        "report digests",
    )
    require(
        all(
            type(report.get(k)) is int and report[k] >= 0
            for k in ("max_cases", "max_probes", "steps")
        ),
        "report budgets",
    )
    obs = report["observation"]
    status, label, element = expected_status(obs)
    require(root.tag == "testsuites" and root.attrib == {} and len(root) == 1, "root")
    suite = root[0]
    attrs = {
        "name": "SEMAPRAX sampled property",
        "tests": "1",
        "failures": str(int(status == 3)),
        "errors": str(int(status == 4)),
        "skipped": "0",
    }
    require(
        suite.tag == "testsuite" and suite.attrib == attrs and len(suite) == 2, "suite"
    )
    props, case = suite
    require(props.tag == "properties" and not props.attrib, "properties")
    values = {}
    for item in props:
        require(
            item.tag == "property"
            and set(item.attrib) == {"name", "value"}
            and not list(item)
            and item.text is None,
            "property",
        )
        key = item.attrib["name"]
        require(key not in values, "duplicate property")
        values[key] = item.attrib["value"]
    expected = {
        key: str(report[key])
        for key in (
            "schema",
            "authority",
            "source_sha256",
            "revision",
            "stable_id",
            "seed",
            "max_cases",
            "max_probes",
            "steps",
        )
    }
    expected["outcome"] = label
    require(values == expected, "property identity")
    require(
        case.tag == "testcase"
        and case.attrib
        == {"classname": "semaprax.property.sampled", "name": report["stable_id"]}
        and len(case) == 1,
        "testcase",
    )
    detail = case[0]
    require(
        detail.tag == element
        and detail.attrib == ({} if status == 0 else {"message": label})
        and not list(detail),
        "outcome",
    )

    def unique(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, "duplicate observation key")
            result[key] = value
        return result

    try:
        copied = json.loads(detail.text or "", object_pairs_hook=unique)
    except json.JSONDecodeError as error:
        raise ValueError("invalid observation") from error
    require(
        json.dumps(copied, sort_keys=True, allow_nan=False)
        == json.dumps(obs, sort_keys=True, allow_nan=False),
        "observation drift",
    )
    require(
        all(
            node.tail is None and (node is detail or node.text is None)
            for node in root.iter()
        ),
        "unexpected XML text",
    )
    return status


def run_live(witness, root, tokens):
    require(
        witness.is_absolute()
        and witness.is_file()
        and root.is_absolute()
        and root.is_dir()
        and not any(root.iterdir()),
        "absolute inputs",
    )
    env = {"PATH": os.defpath, "LC_ALL": "C", "HOME": str(root), "TMPDIR": str(root)}
    cases = [
        ("broken", (HERE / "broken.spx").read_bytes()),
        ("valid", (HERE / "valid.spx").read_bytes()),
        (
            "no_contract",
            b'module probe;\n@id("probe.identity") fn identity(x: i64) -> i64 { x }\n@id("app.main") fn main() -> i64 { identity(0) }\n',
        ),
        (
            "all_filtered",
            b'module probe;\n@id("probe.identity") fn identity(x: i64) -> i64 requires false ensures result == x { x }\n@id("app.main") fn main() -> i64 { 0 }\n',
        ),
        (
            "runtime",
            b'module probe;\n@id("probe.identity") fn identity(x: i64) -> i64 ensures result == x { x / (x - x) }\n@id("app.main") fn main() -> i64 { 0 }\n',
        ),
    ]
    cases.extend(
        [
            (
                "deferred",
                b'module probe;\n@id("probe.identity") fn identity(x: usize) -> usize ensures result == x { x }\n@id("app.main") fn main() -> i64 { 0 }\n',
            ),
            (
                "nested",
                b'module probe;\n@id("probe.inner") fn inner() -> i64 ensures false { 1 }\n@id("probe.identity") fn identity() -> i64 ensures result == 1 { inner() }\n@id("app.main") fn main() -> i64 { 0 }\n',
            ),
        ]
    )
    artifact = file_digest(witness)
    counter = None
    pins = {}
    if tokens:
        from common import PINNED_TOKENIZERS, TokenCounter

        counter = TokenCounter()
        pins = {name: counter.identity(name) for name in PINNED_TOKENIZERS}
        require(
            all(p["package_version"] == "0.12.0" for p in pins.values()),
            "tokenizer version",
        )

    def cost(raw):
        row = {"bytes": len(raw), "sha256": digest(raw)}
        if counter is not None:
            row.update(
                {
                    name: counter.count(raw, name)
                    for name in ("cl100k_base", "o200k_base")
                }
            )
        return row

    result = []
    for name, source in cases:
        path = root / "source.spx"
        path.write_bytes(source)
        cmd = [
            str(witness),
            path.name,
            "probe.identity",
            "--seed",
            "42",
            "--max-cases",
            "16",
            "--max-probes",
            "256",
        ]
        full = invoke(cmd, root, env)
        require(full.returncode == 0 and not full.stderr, "full report failure")
        report = json.loads(full.stdout)
        require(report["source_sha256"] == source_digest(source), "source identity")
        expected, _, _ = expected_status(report["observation"])
        require(
            expected == (3 if name == "broken" else 0 if name == "valid" else 4),
            "fixture outcome",
        )
        strict = invoke([*cmd, "--strict"], root, env)
        require(
            strict.returncode == expected
            and strict.stdout == full.stdout
            and not strict.stderr,
            "strict JSON exit or report drift",
        )
        receipt = root / "receipt.json"
        receipt.write_bytes(full.stdout)
        xml = invoke([*cmd, "--verify", receipt.name, "--junit"], root, env)
        require(
            xml.returncode == expected
            and not xml.stderr
            and inspect_xml(xml.stdout, report) == expected,
            "JUnit outcome",
        )
        again = invoke([*cmd, "--verify", receipt.name, "--junit"], root, env)
        require(
            (again.returncode, again.stdout, again.stderr)
            == (xml.returncode, xml.stdout, xml.stderr),
            "JUnit drift",
        )
        brief = invoke([*cmd, "--verify", receipt.name, "--brief"], root, env)
        require(
            brief.returncode == 0
            and not brief.stderr
            and json.loads(brief.stdout).get("id") == "probe.identity",
            "brief outcome",
        )
        path.write_bytes(source + b"\n")
        changed = invoke([*cmd, "--verify", receipt.name, "--junit"], root, env)
        require(changed.returncode == 1 and not changed.stdout, "stale source accepted")
        path.write_bytes(source)
        stale = bytearray(full.stdout)
        stale[0] ^= 1
        receipt.write_bytes(xml.stdout)
        wrong_kind = invoke([*cmd, "--verify", receipt.name, "--junit"], root, env)
        require(
            wrong_kind.returncode == 1 and not wrong_kind.stdout, "XML receipt accepted"
        )
        incompatible = invoke([*cmd, "--brief", "--junit"], root, env)
        require(
            incompatible.returncode == 2 and not incompatible.stdout,
            "incompatible views accepted",
        )
        receipt.write_bytes(stale)
        refuse = invoke([*cmd, "--verify", receipt.name, "--junit"], root, env)
        require(refuse.returncode == 1 and not refuse.stdout, "stale receipt accepted")
        require(path.read_bytes() == source, "source modified")
        result.append(
            {
                "case": name,
                "exit": expected,
                "source": digest(source),
                "full": cost(full.stdout),
                "brief": cost(brief.stdout),
                "junit": cost(xml.stdout),
                "stale_exit": refuse.returncode,
            }
        )
    require(artifact == file_digest(witness), "witness drift")
    return {
        "schema": "semaprax.property-junit-comparison.v1",
        "witness": artifact,
        "tokenizers": pins,
        "cases": result,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--witness", required=True, type=Path)
    parser.add_argument("--tokens", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        result = run_live(args.witness, Path(work).resolve(), args.tokens)
    print(json.dumps(result, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
