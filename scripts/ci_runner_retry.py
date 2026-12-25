"""Recover a failed tag CI attempt only when hosted Macs never took the jobs."""

import json
import os
import re
import subprocess
from pathlib import Path

REPO = "wavect/semaprax"
NO_RUNNER = "The job was not acquired by Runner of type hosted even after multiple attempts"
AFTER_GATE = {
    "Release artifact (${{ matrix.target }})",
    "Release candidate metadata",
    "Release install journey (${{ matrix.target }}, ${{ matrix.shell }})",
    "Publish tag release",
}


def api(path, *, pages=False):
    flags = ["--paginate", "--slurp"] if pages else []
    return json.loads(subprocess.check_output(["gh", "api", *flags, f"repos/{REPO}/{path}"]))


def eligible(run):
    return (
        run["head_repository"]["full_name"] == REPO
        and run["path"] == ".github/workflows/ci.yml"
        and run["event"] == "push"
        and run["status"] == "completed"
        and run["conclusion"] == "failure"
        and run["run_attempt"] in (1, 2)
        and re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", run["head_branch"] or "") is not None
    )


def unassigned_macs(jobs):
    """Reject mixed failures, manual cancellations and any post-gate work."""
    cancelled = []
    skipped = set()
    gates = 0
    for job in jobs:
        name, result = job["name"], job["conclusion"]
        if name in AFTER_GATE:
            if result != "skipped":
                return []
            skipped.add(name)
        elif name == "Release gate":
            failures = [s["name"] for s in job["steps"] if s["conclusion"] == "failure"]
            if result != "failure" or failures != ["Confirm every release blocker passed"]:
                return []
            gates += 1
        elif result == "cancelled":
            if (
                job["runner_id"] != 0
                or job["runner_name"]
                or job["steps"] != []
                or job["labels"] not in (["macos-15"], ["macos-26"], ["macos-latest"])
            ):
                return []
            cancelled.append(job["id"])
        elif result != "success":
            return []
    return cancelled if gates == 1 and skipped == AFTER_GATE else []


def retry_path(run):
    if not eligible(run):
        return None
    base = f"actions/runs/{run['id']}"
    attempt = run["run_attempt"]
    pages = api(f"{base}/attempts/{attempt}/jobs?per_page=30", pages=True)
    jobs = [job for page in pages for job in page["jobs"]]
    total = pages[0]["total_count"]
    if len({job["id"] for job in jobs}) != total or len(jobs) != total:
        return None
    cancelled = unassigned_macs(jobs)
    if not cancelled:
        return None
    for job_id in cancelled:
        annotations = api(f"check-runs/{job_id}/annotations?per_page=100")
        errors = [a["message"] for a in annotations if a["annotation_level"] == "failure"]
        if errors != [NO_RUNNER]:
            return None

    # Resolve annotated and lightweight tags to commits. Reject moved tags
    # and stale deliveries after a manual rerun before requesting a retry.
    tag = api(f"commits/refs%2Ftags%2F{run['head_branch']}")
    current = api(base)
    if (
        tag["sha"] != run["head_sha"]
        or not eligible(current)
        or current["run_attempt"] != attempt
        or current["head_sha"] != run["head_sha"]
        or current["head_branch"] != run["head_branch"]
    ):
        return None
    return f"repos/{REPO}/{base}/rerun-failed-jobs"


if __name__ == "__main__":
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    path = retry_path(event["workflow_run"])
    if path:
        print(f"Requesting {path}")
        subprocess.run(["gh", "api", "--method", "POST", path], check=True)
    else:
        print("No eligible runner acquisition failure. Leaving CI unchanged.")
