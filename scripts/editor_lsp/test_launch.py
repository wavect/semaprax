"""Validate launch arguments before starting the private diagnostics worker."""

from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))
import server


class Launch(unittest.TestCase):
    def test_strict_options(self):
        args = ["--compiler", "/x", "--scratch=/a b"]
        self.assertEqual(
            server.options(["--prewarm", *args]),
            (
                "/x",
                "/a b",
                True,
                None,
                False,
                False,
                False,
                False,
                False,
                None,
                False,
                None,
            ),
        )
        manifest = str(Path(__file__).resolve())
        self.assertEqual(
            server.options([*args, "--project", manifest]),
            (
                "/x",
                "/a b",
                False,
                manifest,
                False,
                False,
                False,
                False,
                False,
                None,
                False,
                None,
            ),
        )
        self.assertEqual(
            server.options(
                [*args, "--project", manifest, "--project-session", "--project-wide"]
            ),
            (
                "/x",
                "/a b",
                False,
                manifest,
                True,
                True,
                False,
                False,
                False,
                None,
                False,
                None,
            ),
        )
        self.assertEqual(
            server.options(
                [
                    *args,
                    "--project",
                    manifest,
                    "--project-contracts",
                    "--project-wide",
                    "--project-session",
                ]
            ),
            (
                "/x",
                "/a b",
                False,
                manifest,
                True,
                True,
                True,
                False,
                False,
                None,
                False,
                None,
            ),
        )
        self.assertEqual(
            server.options([*args, "--lint-review"]),
            (
                "/x",
                "/a b",
                False,
                None,
                False,
                False,
                False,
                True,
                False,
                None,
                False,
                None,
            ),
        )
        self.assertEqual(
            server.options([*args, "--resident-lint", "--debounce-ms", "150"])[-5:],
            (False, True, 150, False, None),
        )
        for bad in (
            *(
                [*args, "--resident-lint", "--debounce-ms", v]
                for v in ("0", "-1", "1.5", "01", "１２", "1001", "")
            ),
            [*args, "--resident-lint", "--resident-lint"],
            [*args, "--resident-lint", "--debounce-ms", "10", "--debounce-ms", "1"],
            [*args, "--debounce-ms", "20"],
            [*args, "--lint-review", "--resident-lint"],
            [*args, "--project", manifest, "--resident-lint"],
            [*args, "--lint-review", "--lint-review"],
            [*args, "--project", manifest, "--lint-review"],
            [*args, "--project-contracts"],
            [
                *args,
                "--project",
                manifest,
                "--project-contracts",
                "--project-contracts",
            ],
            [*args, "--parse-advisory", manifest],
            [*args, "--resident-lint", "--parse-advisory", "/missing-helper"],
            [*args, "--project-prewarm"],
            [*args, "--project", manifest, "--project-prewarm"],
            [
                *args,
                "--project",
                manifest,
                "--project-session",
                "--project-prewarm",
                "--project-prewarm",
            ],
            [*args, "--project-session"],
            [*args, "--project-wide"],
            [*args, "--project", manifest, "--project-session", "--project-session"],
            [*args, "--project", manifest, "--project-wide", "--project-wide"],
            [*args, "--project"],
            [*args, "--project=relative"],
            [*args, "--project=/"],
            [*args, "--project", manifest, "--project", manifest],
            [],
            ["--compiler"],
            ["--scratch", "relative", "--compiler", "/x"],
            [*args, "--pre"],
            [*args, "--prewarm=0"],
            [*args, "--unknown"],
            [*args, "--scratch=/x"],
            [*args, "--prewarm", "--prewarm"],
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                server.options(bad)

    def test_parse_advisory_requires_explicit_resident_mode(self):
        helper = str(Path(__file__).resolve())
        args = [
            "--compiler",
            "/x",
            "--scratch",
            "/tmp",
            "--resident-lint",
            "--parse-advisory",
            helper,
        ]
        self.assertEqual(server.options(args)[-1], helper)
        with self.assertRaises(ValueError):
            server.options(args + ["--parse-advisory", helper])

    def test_project_prewarm_launches_correct_process_and_reaps_on_setup_failure(self):
        manifest = str(Path(__file__).resolve())
        args = [
            "server",
            "--compiler=/x",
            "--scratch=/y",
            "--project",
            manifest,
            "--project-session",
            "--project-wide",
            "--project-contracts",
            "--project-prewarm",
        ]
        self.assertTrue(server.options(args[1:])[-2])
        with (
            patch("launch.spawn") as spawn,
            patch("launch.reap") as reap,
            patch.object(server, "run_server", side_effect=ValueError("setup")),
            patch.object(server.sys, "stderr"),
            patch.object(sys, "argv", args),
        ):
            self.assertEqual(server.main(), 2)
            spawn.assert_called_once_with(
                "/x",
                "/y",
                args=[
                    "check",
                    manifest,
                    "--editor-project",
                    "--contracts",
                    "--session",
                    "--wide",
                    "--json",
                ],
            )
            reap.assert_called_once_with(spawn.return_value)

    def test_idle_prewarm_tears_down_on_eof(self):
        from io import BytesIO

        with (
            patch("worker.Worker") as worker,
            patch("launch.spawn") as spawn,
            patch.object(server.sys, "stdin") as stream,
            patch.object(
                sys, "argv", ["server", "--compiler=/x", "--scratch=/y", "--prewarm"]
            ),
        ):
            stream.buffer = BytesIO()
            self.assertEqual(server.main(), 1)
            spawn.assert_called_once_with("/x", "/y")
            worker.return_value.start.assert_called_once_with(spawn.return_value)
            worker.return_value.abort.assert_called()

    def test_setup_failure_reaps_prepared_checker(self):
        with (
            patch("worker.Worker", side_effect=ValueError("setup")),
            patch("launch.spawn") as spawn,
            patch("launch.reap") as reap,
            patch.object(server.sys, "stderr"),
            patch.object(
                sys, "argv", ["server", "--compiler=/x", "--scratch=/y", "--prewarm"]
            ),
        ):
            self.assertEqual(server.main(), 2)
            reap.assert_called_once_with(spawn.return_value)

    def test_missing_paths_refuse_before_process_start(self):
        with patch("launch.subprocess.Popen") as popen:
            with self.assertRaises(ValueError):
                server.launch.spawn("/missing-checker-for-test", "/")
            popen.assert_not_called()
