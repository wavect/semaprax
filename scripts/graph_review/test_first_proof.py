"""First-proof scheduling keeps every identity check. No solver needed."""

import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compiler_session
import compiler_verify
import review

SOURCE = b"module m;\n"


class ChildWait(unittest.TestCase):
    def test_timer_is_joined_on_success(self):
        with (
            patch.object(review.subprocess, "Popen") as launch,
            patch.object(review.threading, "Timer") as timer,
        ):
            launch.return_value.__enter__.return_value.wait.return_value = 0
            self.assertEqual(review.run_child(["tool"], cwd=".", output=None, timeout=1), 0)
            timer.return_value.cancel.assert_called_once()
            timer.return_value.join.assert_called_once()

    def run_python(self, code, timeout):
        with tempfile.TemporaryDirectory() as work, tempfile.TemporaryFile() as output:
            status = review.run_child(
                [sys.executable, "-I", "-c", code],
                cwd=work,
                output=output,
                timeout=timeout,
            )
            output.seek(0)
            return status, output.read()

    def test_exit_code_and_output_without_polling(self):
        code = "import time; time.sleep(0.05); print('ok'); raise SystemExit(3)"
        # subprocess.run(timeout=...) calls time.sleep between its checks.
        with patch.object(time, "sleep", side_effect=AssertionError("polled")):
            status, data = self.run_python(code, 30)
        self.assertEqual((status, data.strip()), (3, b"ok"))

    def test_deadline_kills_and_reaps(self):
        start = time.monotonic()
        with self.assertRaises(subprocess.TimeoutExpired):
            self.run_python("import time; time.sleep(30)", 0.2)
        self.assertLess(time.monotonic() - start, 15)


class Overlap(unittest.TestCase):
    def verify(self, work, tools, snapshot, **options):
        source = Path(work) / "input.spx"
        source.write_bytes(SOURCE)
        with (
            patch.object(compiler_verify, "tools", side_effect=tools),
            patch.object(review, "compile_snapshot", side_effect=snapshot),
            patch.object(compiler_verify, "check") as check,
        ):
            try:
                compiler_verify._verify(
                    Path(work) / "compiler",
                    source,
                    "full",
                    None,
                    None,
                    None,
                    **options,
                )
            finally:
                self.assertFalse(
                    any(t.name == "graph-snapshot" for t in threading.enumerate())
                )
                check.assert_not_called()

    def test_graph_overlaps_inventory_and_drift_precedes_analysis(self):
        barrier = threading.Barrier(2)

        def tools():
            barrier.wait(10)
            return {"tool": "changed"}

        def snapshot(compiler, data):
            self.assertEqual(data, SOURCE)
            barrier.wait(10)
            return b"{}", "sha256:compiler"

        with tempfile.TemporaryDirectory() as work:
            with self.assertRaisesRegex(ValueError, "session tool drift"):
                self.verify(work, tools, snapshot, pinned_tools={"tool": "old"})

    def test_compiler_drift_stops_before_analysis(self):
        def snapshot(compiler, data):
            raise ValueError("compiler byte drift")

        with tempfile.TemporaryDirectory() as work:
            with self.assertRaisesRegex(ValueError, "compiler byte drift"):
                self.verify(work, lambda: {}, snapshot)


@unittest.skipUnless(os.name == "posix", "select on a pipe")
class InitialPin(unittest.TestCase):
    def session(self, early, second_tools=None, partial=False):
        """Run the worker loop with two requests and a recording verifier."""
        pins, inventories = [], []
        first = {"tool": "a"}
        request = (review.digest(SOURCE) + "\n").encode("ascii")
        read, write = os.pipe()

        def inventory(compiler):
            inventories.append(compiler)
            if not early:
                os.write(write, (request[4:] if partial else request) + request)
                os.close(write)
            return first, "sha256:compiler"

        def verify(compiler, source, *args, pinned_tools):
            pins.append(pinned_tools)
            tools = second_tools if len(pins) == 2 and second_tools else first
            receipt = dict(
                schema="semaprax.contract-verification.v1",
                source=review.digest(SOURCE),
                compiler="sha256:compiler",
                tools=tools,
            )
            return 0, review.encode(receipt)

        if early:
            os.write(write, request * 2)
            os.close(write)
        elif partial:
            os.write(write, request[:4])
        output = io.BytesIO()
        with tempfile.TemporaryDirectory() as directory, os.fdopen(read, "rb") as pipe:
            work = Path(directory).resolve()
            (work / "compiler").write_bytes(b"compiler")
            (work / "input.spx").write_bytes(SOURCE)
            argv = ["worker", str(work / "compiler"), str(work / "input.spx")]
            stdin = type("Input", (), {"buffer": pipe})()
            stdout = type("Output", (), {"buffer": output})()
            with (
                patch.object(compiler_session, "ROOT", work),
                patch.object(tempfile, "tempdir", tempfile.tempdir),
                patch.object(compiler_verify, "checked_identities", inventory),
                patch.object(compiler_verify, "_verify", verify),
                patch.object(sys, "argv", argv),
                patch.object(sys, "stdin", stdin),
                patch.object(sys, "stdout", stdout),
            ):
                try:
                    compiler_session.main()
                    failed = False
                except ValueError:
                    failed = True
        return pins, len(inventories), output.getvalue().count(b"\n"), failed

    def test_waiting_request_supplies_the_pin_for_later_requests(self):
        self.assertEqual(
            self.session(early=True), ([None, {"tool": "a"}], 0, 2, False)
        )

    def test_idle_start_pins_before_waiting(self):
        self.assertEqual(
            self.session(early=False),
            ([{"tool": "a"}, {"tool": "a"}], 1, 2, False),
        )

    def test_partial_request_does_not_defer_initial_pin(self):
        self.assertEqual(
            self.session(early=False, partial=True),
            ([{"tool": "a"}, {"tool": "a"}], 1, 2, False),
        )

    def test_changed_tools_end_the_session_without_a_reply(self):
        pins, _, replies, failed = self.session(early=True, second_tools={"tool": "b"})
        self.assertEqual((len(pins), replies, failed), (2, 1, True))


if __name__ == "__main__":
    unittest.main()
