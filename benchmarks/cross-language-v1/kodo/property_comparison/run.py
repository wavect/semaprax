"""Compare fixed identity property witnesses using local, explicit binaries."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
SCHEMA = "semaprax.kodo-property-comparison.v1"
ASSERT = re.compile(
    rb"assertion failed: assert_eq\n  left:  (-?[0-9]+)\n  right: (-?[0-9]+)\n"
)


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def file_digest(path):
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return "sha256:" + h.hexdigest()


def invoke(argv, work, env):
    result = subprocess.run(
        argv,
        cwd=work,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=120,
        env=env,
    )
    require(
        len(result.stdout) <= 1048576 and len(result.stderr) <= 1048576, "output limit"
    )
    return result


def kodo_observation(result, broken):
    # The pinned kodoc passes KODO_TEST_JSON to its runtime. Its test runtime
    # emits this human lifecycle. Refuse compiler errors or incomplete tests.
    if broken:
        require(result.returncode == 0, "unexpected pinned Kodo runner exit")
        require(
            result.stdout
            == b"test identity ... FAILED\n\ntest result: FAILED. 0 passed; 1 failed; 0 skipped; 0 todo; 1 total\n",
            "Kodo failure lifecycle",
        )
        matches = list(ASSERT.finditer(result.stderr))
        require(
            0 < len(matches) <= 16
            and b"".join(match.group(0) for match in matches) == result.stderr,
            "Kodo assertion output",
        )
        values = [(int(m.group(1)), int(m.group(2))) for m in matches]
        require(
            all(100 < right <= 1000 and left == right - 1 for left, right in values),
            "Kodo unexpected assertion",
        )
        return {
            "outcome": "counterexample",
            "failures": len(values),
            "assertions": [[left, right] for left, right in values],
        }
    require(result.returncode == 0 and not result.stderr, "Kodo expected success")
    require(
        result.stdout
        == b"test identity ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 skipped; 0 todo; 1 total\n",
        "Kodo success lifecycle",
    )
    return {"outcome": "no_counterexample_observed"}


def source_digest(source):
    domain = b"semaprax.property-tests.source.v1\0"
    return digest(domain + len(source).to_bytes(8, "little") + source)


def witness_observation(result, broken, source):
    require(result.returncode == 0 and not result.stderr, "witness process refusal")

    def unique(pairs):
        doc = {}
        for key, value in pairs:
            require(key not in doc, "duplicate witness key")
            doc[key] = value
        return doc

    try:
        report = json.loads(result.stdout, object_pairs_hook=unique)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError("witness non-JSON") from error
    require(
        type(report) is dict
        and set(report)
        == {
            "schema",
            "authority",
            "source_sha256",
            "revision",
            "stable_id",
            "seed",
            "max_cases",
            "max_probes",
            "steps",
            "observation",
        },
        "witness report",
    )
    require(
        report["schema"] == "semaprax.property-witness.v1"
        and report["authority"] == "none"
        and report["stable_id"] == "probe.identity"
        and report["seed"] == "42",
        "witness identity",
    )
    require(
        type(report["max_cases"]) is int
        and report["max_cases"] == 16
        and type(report["max_probes"]) is int
        and report["max_probes"] == 256,
        "witness budget",
    )
    require(
        report["source_sha256"] == source_digest(source)
        and type(report["steps"]) is int
        and report["steps"] > 0,
        "witness source or steps",
    )
    require(
        type(report["revision"]) is str
        and re.fullmatch(r"sha256:[0-9a-f]{64}", report["revision"]),
        "witness revision",
    )
    observation = report["observation"]
    require(type(observation) is dict, "witness observation")
    expected = "counterexample" if broken else "no_counterexample_observed"
    require(observation.get("outcome") == expected, "witness outcome")
    if broken:
        require(
            observation.get("case_index") == 8
            and observation.get("ensures_index") == 0
            and type(observation["ensures_index"]) is int
            and observation.get("stop") == "pass_complete"
            and observation.get("original")
            == {
                "arguments": [{"name": "x", "value": "9223372036854775807"}],
                "result": "9223372036854775806",
            },
            "unexpected first failing clause or input",
        )
        reduced = observation.get("reduced")
        require(
            type(reduced) is dict
            and reduced.get("arguments") == [{"name": "x", "value": "101"}]
            and reduced.get("result") == "100",
            "witness reduction",
        )
        require(
            type(observation.get("probes")) is int
            and type(observation.get("accepted")) is int
            and 0 < observation["accepted"] <= observation["probes"] <= 256,
            "witness probes",
        )
    else:
        require(
            all(
                type(observation.get(k)) is int and observation[k] == count
                for k, count in {
                    "cases": 16,
                    "passed": 16,
                    "runtime": 0,
                    "filtered": 0,
                    "ensures": 1,
                }.items()
            ),
            "witness cases",
        )
    return report


def process_env(root, runtime, z3):
    path = os.defpath
    env = {
        "LC_ALL": "C",
        "HOME": str(root),
        "TMPDIR": str(root),
        "CLANG_MODULE_CACHE_PATH": str(root / "clang-cache"),
        "KODO_RUNTIME_LIB": str(runtime),
    }
    if sys.platform == "darwin":
        tools = Path("/Library/Developer/CommandLineTools/usr/bin")
        sdk = Path("/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk")
        require(
            (tools / "clang").is_file() and sdk.is_dir(),
            "macOS developer tools unavailable",
        )
        path = str(tools) + os.pathsep + path
        env["SDKROOT"] = str(sdk)
        env["DYLD_LIBRARY_PATH"] = str(z3.parent)
    else:
        env["LD_LIBRARY_PATH"] = str(z3.parent)
    env["PATH"] = path
    return env


def compare(kodoc, runtime, z3, witness, root, tokens=False):
    pins = {}
    if tokens:
        sys.path.insert(0, str(HERE.parents[1] / "repair_context"))
        from common import PINNED_TOKENIZERS, TokenCounter

        counter = TokenCounter()
        pins = {name: counter.identity(name) for name in PINNED_TOKENIZERS}
        require(
            all(pin["package_version"] == "0.12.0" for pin in pins.values()),
            "tokenizer version",
        )

    def stream(data):
        report = {"bytes": len(data), "sha256": digest(data)}
        if tokens:
            report.update({name: counter.count(data, name) for name in pins})
        return report

    for path in (kodoc, runtime, z3, witness):
        require(path.is_absolute() and path.is_file(), "absolute artifact required")
    require(
        root.is_absolute() and root.is_dir() and not any(root.iterdir()),
        "fresh work directory required",
    )
    artifacts = {"kodoc": kodoc, "runtime": runtime, "z3": z3, "witness": witness}

    def identities():
        return {key: file_digest(path) for key, path in artifacts.items()}

    before = identities()
    env = process_env(root, runtime, z3)
    cases = []
    for name in ("broken", "valid"):
        source_kodo, source_spx = (
            (HERE / (name + suffix)).read_bytes() for suffix in (".ko", ".spx")
        )
        (root / "case.ko").write_bytes(source_kodo)
        (root / "case.spx").write_bytes(source_spx)
        broken = name == "broken"
        r1 = invoke([str(kodoc), "test", "case.ko", "--json"], root, env)
        r2 = invoke([str(kodoc), "test", "case.ko", "--json"], root, env)
        k1, k2 = kodo_observation(r1, broken), kodo_observation(r2, broken)
        require(
            k1 == k2
            and (r1.returncode, r1.stdout, r1.stderr)
            == (r2.returncode, r2.stdout, r2.stderr),
            "Kodo run drift",
        )
        cmd = [
            str(witness),
            "case.spx",
            "probe.identity",
            "--seed",
            "42",
            "--max-cases",
            "16",
            "--max-probes",
            "256",
        ]
        first = invoke(cmd, root, env)
        report = witness_observation(first, broken, source_spx)
        receipt = root / "witness.json"
        receipt.write_bytes(first.stdout)
        again = invoke([*cmd, "--verify", receipt.name], root, env)
        replayed = witness_observation(again, broken, source_spx)
        strict = invoke([*cmd, "--strict", "--verify", receipt.name], root, env)
        require(
            strict.returncode == (3 if broken else 0)
            and strict.stdout == first.stdout
            and not strict.stderr,
            "strict status or report drift",
        )
        require(
            report == replayed
            and (first.returncode, first.stdout, first.stderr)
            == (again.returncode, again.stdout, again.stderr),
            "witness replay drift",
        )
        brief = invoke(
            [*cmd, "--strict", "--brief", "--verify", receipt.name], root, env
        )
        expected_view = (
            {
                "id": "probe.identity",
                "status": "counterexample",
                "clause": 0,
                "reduced": report["observation"]["reduced"],
            }
            if broken
            else {
                "id": "probe.identity",
                "status": "sampled",
                "passed": 16,
                "filtered": 0,
                "runtime": 0,
            }
        )
        require(
            brief.returncode == strict.returncode
            and not brief.stderr
            and brief.stdout
            == (
                json.dumps(expected_view, sort_keys=True, separators=(",", ":")) + "\n"
            ).encode(),
            "unexpected brief reply",
        )
        short = root / "short.json"
        short.write_bytes(brief.stdout)
        refused = invoke(
            [*cmd, "--brief", "--strict", "--verify", short.name], root, env
        )
        require(
            refused.returncode == 1 and not refused.stdout and not refused.stderr,
            "brief accepted as evidence",
        )
        require(
            (root / "case.ko").read_bytes() == source_kodo
            and (root / "case.spx").read_bytes() == source_spx
            and (HERE / (name + ".ko")).read_bytes() == source_kodo
            and (HERE / (name + ".spx")).read_bytes() == source_spx,
            "fixture drift",
        )
        cases.append(
            {
                "case": name,
                "kodo_source": digest(source_kodo),
                "semaprax_source": digest(source_spx),
                "kodo": {
                    "exit": r1.returncode,
                    "observation": k1,
                    "stdout": stream(r1.stdout),
                    "stderr": stream(r1.stderr),
                },
                "semaprax": {
                    "exit": first.returncode,
                    "observation": report["observation"],
                    "stdout": stream(first.stdout),
                    "stderr": stream(first.stderr),
                    "verify_exit": again.returncode,
                    "strict_exit": strict.returncode,
                    "brief_stdout": stream(brief.stdout),
                    "brief_replay_refusal": refused.returncode,
                },
            }
        )
    require(before == identities(), "binary drift")
    return {
        "schema": SCHEMA,
        "tokenizers": pins,
        "seed": 42,
        "cases_per_language": 16,
        "kodo_range": [0, 1000],
        "note": "Generators differ. The SEMAPRAX fixture allows all i64 inputs.",
        "artifacts": before,
        "cases": cases,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("kodoc", "runtime", "z3-library", "witness"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--tokens", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        result = compare(
            args.kodoc,
            args.runtime,
            args.z3_library,
            args.witness,
            Path(work).resolve(),
            args.tokens,
        )
    print(json.dumps(result, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
