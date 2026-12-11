"""The Component diagnostic uses the owning gate's original test artifact."""
from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import runpy
import shlex
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
TRACE = runpy.run_path(str(ROOT / "scripts/ci-component-stack-trace.py"))
ROUTER = runpy.run_path(str(ROOT / "scripts/ci-msrv.py"))


class ComponentStackTrace(unittest.TestCase):
    def test_build_matches_owning_gate_without_unit_feature_unification(self):
        script = (ROOT / "scripts/component-runtime-v3.sh").read_text()
        line = next(line for line in script.splitlines()
                    if line.startswith("cargo test ") and line.endswith("wit_component::result_v3::tests::"))
        expected = [value.replace("$readonly_root", str(ROOT)) for value in shlex.split(line)[:-1]]
        self.assertEqual(TRACE["component_test_command"](), expected + ["--no-run", "--message-format=json"])
        self.assertNotIn("--all-features", expected)
        self.assertNotIn("--workspace", expected)

    def test_exact_failing_case_and_original_artifact_guards(self):
        prefix = "wit_component::result_v3::tests::"
        self.assertTrue(TRACE["CASE"].startswith(prefix))
        case = TRACE["CASE"][len(prefix):]
        source = (ROOT / "src/wit_component/result_v3/tests.rs").read_text()
        self.assertIn("fn " + case + "()", source)
        for name in ["select_executable", "elf_tls_layout", "FRAME_LAYOUT_CODE"]:
            self.assertIs(TRACE[name], TRACE["SUPPORT"][name])

    def test_non_hosted_execution_stops_before_a_process_starts(self):
        with patch.dict(os.environ, {"CI": "false"}), patch.object(TRACE["subprocess"], "check_output") as command:
            with self.assertRaisesRegex(ValueError, "owning hosted Linux CI runner"):
                TRACE["main"]()
            command.assert_not_called()

    def test_workflow_retains_owning_failure(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        job_block = runpy.run_path(str(ROOT / "scripts/release-manifest.py"))["job_block"]
        job = job_block(workflow, "component-runtime-v3")
        self.assertIn("id: component_gates", job)
        self.assertIn("run: scripts/component-runtime-v3.sh", job)
        self.assertIn("if: failure() && steps.component_gates.outcome == 'failure'", job)
        self.assertIn("timeout-minutes: 20", job)
        self.assertIn("python3 scripts/ci-component-stack-trace.py", job)
        self.assertNotIn("continue-on-error", job)
        self.assertNotIn("RUST_MIN_STACK", job)

    def test_trace_refuses_a_different_checkout_before_selecting_artifacts(self):
        with (
            patch.object(TRACE["sys"], "platform", "linux"),
            patch.dict(os.environ, CI="true", GITHUB_SHA="a" * 40),
            patch.object(TRACE["subprocess"], "check_output", return_value="b" * 40 + "\n"),
            patch.object(TRACE["runpy"], "run_path") as router,
        ):
            with self.assertRaisesRegex(ValueError, "checkout differs"):
                TRACE["main"]()
            router.assert_not_called()

    def test_trace_requires_one_exact_runnable_case_and_bounds_debugger(self):
        case = TRACE["CASE"]
        head = "b" * 40
        empty = "0 tests, 0 benchmarks"
        found = f"{case}: test\n\n1 test, 0 benchmarks"
        other = f"{case}_other: test\n\n1 test, 0 benchmarks"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            target = root / "target"
            target.mkdir()
            executable = target / "component-tests"
            executable.write_text(
                "#!/bin/sh\n"
                "set -eu\n"
                '[ "$1" = "$TRACE_CASE" ] && [ "$2" = "--exact" ] && [ "$3" = "--list" ] || exit 2\n'
                'if [ "$#" = 3 ]; then printf "%s\\n" "$TRACE_LISTING";\n'
                'elif [ "$#" = 4 ] && [ "$4" = "--ignored" ]; then printf "%s\\n" "$TRACE_IGNORED";\n'
                "else exit 2; fi\n",
                encoding="utf-8",
            )
            executable.chmod(0o700)
            artifact = json.dumps({
                "reason": "compiler-artifact",
                "manifest_path": str(root / "Cargo.toml"),
                "target": {"name": "semaprax", "kind": ["lib"], "src_path": str(root / "src/lib.rs")},
                "profile": {"test": True},
                "executable": str(executable),
            })
            environment = dict(os.environ, CARGO_TARGET_DIR=str(target), TRACE_CASE=case)

            def capture(command, env):
                if command == TRACE["component_test_command"]():
                    return artifact
                return ROUTER["capture_listing"](command, env)

            router = ROUTER | {"cargo_environment": lambda: environment, "capture_listing": capture}
            globals_ = TRACE["main"].__globals__
            entry_points = {
                "ROOT": root,
                "sys": SimpleNamespace(platform="linux"),
                "runpy": SimpleNamespace(run_path=lambda _: router),
                "shutil": SimpleNamespace(which=lambda _: "/fixture/gdb"),
                "elf_tls_layout": lambda _: None,
            }
            cases = (
                ("runnable", found, empty),
                ("missing", empty, empty),
                ("different", other, empty),
                ("ignored", found, found),
            )
            with (
                patch.dict(os.environ, CI="true", GITHUB_SHA=head),
                patch.dict(globals_, entry_points),
                patch.object(TRACE["subprocess"], "check_output", return_value=head + "\n"),
            ):
                for scenario, listing, ignored in cases:
                    with (
                        self.subTest(scenario=scenario),
                        patch.dict(environment, TRACE_LISTING=listing, TRACE_IGNORED=ignored),
                        patch.object(
                            TRACE["subprocess"], "run", return_value=SimpleNamespace(returncode=17),
                        ) as debugger,
                        redirect_stdout(io.StringIO()),
                    ):
                        if scenario == "runnable":
                            self.assertEqual(TRACE["main"](), 17)
                            command, = debugger.call_args.args
                            self.assertEqual(command[:3], ["/fixture/gdb", "--batch", "--nx"])
                            self.assertEqual(command[-6:], [
                                "--args", str(executable), case, "--exact", "--nocapture", "--test-threads=1",
                            ])
                            debugger.assert_called_once_with(command, cwd=root, env=environment, timeout=180)
                        else:
                            with self.assertRaisesRegex(ValueError, "exact runnable stack case"):
                                TRACE["main"]()
                            debugger.assert_not_called()
