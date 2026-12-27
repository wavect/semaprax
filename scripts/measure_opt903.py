"""Measure the original 64 MiB application boundary in a disposable build.

An observed refusal completes a measurement. It never qualifies the application.
All unexpected failures, mismatched caps and empty selections fail the job.
"""
import os
from pathlib import Path
import subprocess
import sys

OWNED = "standard_library::application_json::owned::"
CASES = {
    "Catalog23": OWNED + "catalog_scoped_records::typed_catalog_derives_codecs_and_preserves_all_23_functional_cases",
    "ShiftSim15": OWNED + "shiftsim_typed_records::typed_record_shiftsim_derives_both_codecs_and_runs_retained_corpus",
    "LogLens49": "source_command::loglens_selected_file::original_cli49_and_all_retained_assertions_run_on_native_o0_o2",
}
LIMIT = "Workspace Semantic Graph `builder_bytes` exceeds 67108864"


def observe(command, case=None):
    run = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    log = run.stdout
    print(log, flush=True)
    if case:
        if log.count("running 1 test\n") != 1:
            return "unexpected selection"
        if run.returncode == 0 and f"test {case} ... ok\n" in log and "1 passed; 0 failed; 0 ignored;" in log:
            return "passed"
        if run.returncode != 101 or f"test {case} ... FAILED\n" not in log or "0 passed; 1 failed; 0 ignored;" not in log:
            return "unexpected harness outcome"
    elif run.returncode == 0 and "SPX-G171" not in log:
        return "check passed"
    elif run.returncode != 1:
        return "unexpected CLI outcome"
    if "SPX-G171" in log and LIMIT in log:
        return "refused at 64 MiB (unqualified)"
    return "unexpected failure"


def main(harness, compiler):
    rows = {name: observe([harness, "--exact", case, "--test-threads=1", "--format", "pretty"], case)
            for name, case in CASES.items()}
    rows["Normalizer"] = observe([compiler, "check", "examples/catalog-normalizer-project/semaprax.toml"])
    summary = "## Original 64 MiB diagnostic image\n\n" + "".join(
        f"- {name} — {result}\n" for name, result in rows.items())
    print(summary)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a", encoding="utf-8") as output:
            output.write(summary)
    return int(any(result.startswith("unexpected") for result in rows.values()))


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
