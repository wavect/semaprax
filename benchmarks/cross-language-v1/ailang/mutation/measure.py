"""Live paired survivor witness and matching AILANG scalar observation."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
FIX = ROOT / "benchmarks/cross-language-v1/kodo/mutation_comparison"
sys.path.insert(0, str(ROOT / "scripts/graph_review/paired"))
import witness  # noqa: E402
import review  # noqa: E402


def require(value, message):
    if not value:
        raise ValueError(message)


def ailang_source(variant, assertion):
    require(
        variant in ("baseline", "mutation", "equivalent")
        and assertion in ("weak", "strong"),
        "unsupported fixture",
    )
    tail = "21" if variant == "mutation" else "20"
    condition = "0 == x" if variant == "equivalent" else "x == 0"
    argument, expected = (0, 10) if assertion == "weak" else (1, 20)
    return f"""module mutation_pair
pure func choose(x: int) -> int {{
  if {condition} then 10 else {tail}
}}
export func main() -> int ! {{}} {{
  if choose({argument}) == {expected} then 1 else 0
}}
""".encode()


EQUIVALENT = b"""module mutation_demo;

@id("demo.choose")
fn choose(x: i64) -> i64
{
    if 0 == x { 10 } else { 20 }
}

@id("test.zero")
fn zero() -> i64
    ensures result == 10
{
    choose(0)
}

@id("app.main")
fn main() -> i64
{
    0
}
"""


def run(compiler, ailang, scratch):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    binary = witness.regression.file_digest(ailang)
    spx = witness.regression.file_digest(compiler)
    before, after, roots = (
        FIX / "weak-baseline.spx",
        FIX / "weak-survivor.spx",
        FIX / "weak-roots.json",
    )
    full, status = witness.run(
        compiler, before, after, roots, "demo.choose", scratch, True
    )
    doc = json.loads(full)
    require(
        status == 0
        and doc["status"] == "distinguished"
        and doc["original"] == "3"
        and doc["reduced"] == "1"
        and doc["baseline_value"] == "20"
        and doc["candidate_value"] == "21"
        and doc["proposal"]["candidate_outcome"] == witness.regression.POST,
        "SEMAPRAX witness or proposal differs",
    )
    rows = []
    with tempfile.TemporaryDirectory(prefix="ailang-witness-", dir=scratch) as name:
        work = Path(name)
        equivalent = work / "equivalent.spx"
        equivalent.write_bytes(EQUIVALENT)
        previous_tmp = tempfile.tempdir
        try:
            tempfile.tempdir = str(work)
            weak_wire, weak_status = witness.mutation.run(
                compiler, before, roots, "demo.choose", [("candidate", after)]
            )
            strong_wire, strong_status = witness.mutation.run(
                compiler,
                FIX / "strong-baseline.spx",
                FIX / "strong-roots.json",
                "demo.choose",
                [("candidate", FIX / "strong-survivor.spx")],
            )
            equivalent_wire, equivalent_status = witness.run(
                compiler, before, equivalent, roots, "demo.choose", work
            )
        finally:
            tempfile.tempdir = previous_tmp
        weak = json.loads(weak_wire)
        require(
            weak_status == 4
            and weak["status"] == "completed"
            and weak["mutants"][0]["status"] == "survived",
            "weak SEMAPRAX assertion did not survive mutation",
        )
        strong = json.loads(strong_wire)
        equivalent_doc = json.loads(equivalent_wire)
        require(
            strong_status == 0
            and strong["status"] == "completed"
            and strong["mutants"][0]["status"] == "detected_contract_failure",
            "strengthened SEMAPRAX assertion did not detect mutation",
        )
        require(
            equivalent_status == 4
            and equivalent_doc["status"] == "no_divergence_observed",
            "equivalent SEMAPRAX control differs",
        )
        env = {
            "LC_ALL": "C",
            "HOME": name,
            "TMPDIR": name,
            "PATH": "/opt/homebrew/bin:/usr/bin:/bin",
            "GOMAXPROCS": "1",
            "GOMEMLIMIT": "384MiB",
        }

        def invoke(argv):
            with (
                tempfile.TemporaryFile(dir=work) as out,
                tempfile.TemporaryFile(dir=work) as err,
            ):
                result = subprocess.run(
                    argv,
                    cwd=work,
                    env=env,
                    stdin=subprocess.DEVNULL,
                    stdout=out,
                    stderr=err,
                    timeout=60,
                )
                out.seek(0)
                err.seek(0)
                stdout, stderr = out.read(1048577), err.read(65537)
            require(
                len(stdout) <= 1048576 and len(stderr) <= 65536,
                "AILANG output exceeds limit",
            )
            return result.returncode, stdout, stderr

        version_code, version_out, version_err = invoke([str(ailang), "--version"])
        require(
            version_code == 0
            and b"AILANG v1.1.0\n" in version_out
            and b"154bc3aa5df701f331cfe7da7e44038e5060b26a" in version_out
            and not version_err,
            "unexpected AILANG version",
        )
        for variant in ("baseline", "mutation", "equivalent"):
            for assertion in ("weak", "strong"):
                source = ailang_source(variant, assertion)
                (work / "mutation_pair.ail").write_bytes(source)
                expected = 0 if (variant, assertion) == ("mutation", "strong") else 1
                code, out, err = invoke(
                    [str(ailang), "run", "--entry", "main", "mutation_pair.ail"]
                )
                require(
                    code == 0 and out == f"{expected}\n".encode() and not err,
                    "AILANG assertion mismatch",
                )
                check_code, check_out, check_err = invoke(
                    [str(ailang), "ai-check", "--no-verify", "mutation_pair.ail"]
                )
                parsed = json.loads(check_out)
                require(
                    check_code == 0
                    and not check_err
                    and parsed.get("check", {}).get("passed") is True
                    and parsed.get("check", {}).get("error_count") == 0
                    and parsed.get("verify", {}).get("outcome") == "no_obligations",
                    "AILANG check refused",
                )
                require(
                    (work / "mutation_pair.ail").read_bytes() == source,
                    "AILANG source drift",
                )
                rows.append(
                    dict(
                        variant=variant,
                        assertion=assertion,
                        source=source.decode(),
                        source_sha256=review.digest(source),
                        runtime=dict(
                            exit=code,
                            stdout_sha256=review.digest(out),
                            stderr_sha256=review.digest(err),
                            passed=bool(expected),
                            value=expected,
                        ),
                        check=dict(
                            exit=check_code,
                            stdout_sha256=review.digest(check_out),
                            stderr_sha256=review.digest(check_err),
                            outcome=parsed["verify"]["outcome"],
                        ),
                    )
                )
        require(equivalent.read_bytes() == EQUIVALENT, "equivalent source drift")
    require(
        witness.regression.file_digest(ailang) == binary
        and witness.regression.file_digest(compiler) == spx,
        "tool drift",
    )
    return dict(
        schema="semaprax.ailang-paired-behavior-demo.v1",
        authority="none",
        compiler=spx,
        ailang=binary,
        semaprax=doc,
        semaprax_weak=weak,
        semaprax_strong=strong,
        semaprax_equivalent=equivalent_doc,
        ailang_observations=rows,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    try:
        print(
            json.dumps(
                run(args.compiler, args.ailang, args.scratch),
                ensure_ascii=False,
                sort_keys=True,
                separators=(",", ":"),
            )
        )
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"paired demo refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
