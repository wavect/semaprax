"""Offline regression tests for hosted runner recovery. Never contact GitHub."""

import unittest
from pathlib import Path
from unittest.mock import patch

import ci_runner_retry as retry


class RunnerRetryTests(unittest.TestCase):
    def setUp(self):
        self.run = dict(
            id=123,
            head_repository={"full_name": "wavect/semaprax"},
            path=".github/workflows/ci.yml",
            event="push",
            status="completed",
            conclusion="failure",
            run_attempt=1,
            head_branch="v0.13.0",
            head_sha="a" * 40,
        )
        self.unassigned = dict(
            id=2,
            name="Rust macos-latest",
            conclusion="cancelled",
            labels=["macos-latest"],
            runner_id=0,
            runner_name="",
            steps=[],
        )
        self.gate = dict(
            id=3,
            name="Release gate",
            conclusion="failure",
            steps=[dict(name="Confirm every release blocker passed", conclusion="failure")],
        )
        self.jobs = [
            dict(id=1, name="Rust ubuntu-latest", conclusion="success"),
            self.unassigned,
            self.gate,
            *[
                dict(id=i, name=name, conclusion="skipped")
                for i, name in enumerate(sorted(retry.AFTER_GATE), 4)
            ],
        ]
        self.annotations = [dict(annotation_level="failure", message=retry.NO_RUNNER)]
        self.current = self.run.copy()
        self.tag = {"sha": self.run["head_sha"]}
        self.total = len(self.jobs)
        api = patch.object(retry, "api", side_effect=self.api)
        self.api_mock = api.start()
        self.addCleanup(api.stop)

    def api(self, path, *, pages=False):
        if path == f"actions/runs/123/attempts/{self.run['run_attempt']}/jobs?per_page=30":
            self.assertTrue(pages)
            return [
                dict(jobs=part, total_count=self.total) for part in (self.jobs[:2], self.jobs[2:])
            ]
        return {
            "check-runs/2/annotations?per_page=100": self.annotations,
            "commits/refs%2Ftags%2Fv0.13.0": self.tag,
            "actions/runs/123": self.current,
        }[path]

    def test_only_failed_jobs_on_original_run_with_a_hard_limit(self):
        for attempt in (1, 2):
            self.run["run_attempt"] = self.current["run_attempt"] = attempt
            self.assertEqual(
                retry.retry_path(self.run),
                "repos/wavect/semaprax/actions/runs/123/rerun-failed-jobs",
            )

    def test_ineligible_events_do_not_even_read_jobs(self):
        for change in (
            dict(head_branch="main"),
            dict(head_branch="v1/other"),
            dict(run_attempt=3),
            dict(event="workflow_dispatch"),
            dict(event="pull_request"),
            dict(status="queued"),
            dict(conclusion="cancelled"),
            dict(conclusion="success"),
            dict(path="other.yml"),
            dict(head_repository={"full_name": "fork/semaprax"}),
        ):
            with self.subTest(change=change):
                self.assertIsNone(retry.retry_path(self.run | change))
        self.api_mock.assert_not_called()

    def test_started_jobs_and_other_cancellations_are_ineligible(self):
        for change in (
            dict(steps=[dict(name="Checkout")]),
            dict(runner_name="hosted"),
            dict(runner_id=23),
            dict(labels=["self-hosted"]),
            dict(conclusion="failure"),
        ):
            with self.subTest(change=change):
                self.jobs[1] = self.unassigned | change
                self.assertIsNone(retry.retry_path(self.run))
        self.jobs[1] = self.unassigned
        self.annotations.clear()
        self.assertIsNone(retry.retry_path(self.run))
        self.annotations.append(
            dict(annotation_level="failure", message="The run was canceled by @user.")
        )
        self.assertIsNone(retry.retry_path(self.run))

    def test_mixed_failures_or_incomplete_pages_block_the_entire_retry(self):
        self.total += 1
        self.assertIsNone(retry.retry_path(self.run))
        self.total -= 1
        for index, change in (
            (0, dict(conclusion="failure")),
            (0, dict(conclusion="skipped")),
            (0, dict(conclusion="timed_out")),
            (0, dict(id=2)),
            (3, dict(conclusion="success")),
            (2, dict(steps=[dict(name="Checkout", conclusion="failure")])),
            (1, dict(conclusion="success")),
        ):
            with self.subTest(index=index, change=change):
                original = self.jobs[index]
                self.jobs[index] = original | change
                self.assertIsNone(retry.retry_path(self.run))
                self.jobs[index] = original

    def test_moved_tag_or_new_attempt_blocks_stale_delivery(self):
        self.current["run_attempt"] = 2
        self.assertIsNone(retry.retry_path(self.run))
        self.current = self.run.copy()
        self.tag["sha"] = "b" * 40
        self.assertIsNone(retry.retry_path(self.run))

    def test_workflow_uses_default_branch_code_only(self):
        workflow = (
            Path(__file__).resolve().parents[1] / ".github/workflows/ci-runner-retry.yml"
        ).read_text()
        for rule in (
            "workflows: [CI]",
            "types: [completed]",
            "ref: ${{ github.sha }}",
            "persist-credentials: false",
            "python3 -I scripts/ci_runner_retry.py",
        ):
            self.assertIn(rule, workflow)
        for forbidden in (
            "contents: write",
            "workflow_dispatch:",
            "download-artifact",
            "pull_request_target:",
            "github.event.workflow_run.head_sha",
        ):
            self.assertNotIn(forbidden, workflow)


if __name__ == "__main__":
    unittest.main()
