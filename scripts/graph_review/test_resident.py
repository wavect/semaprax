"""Private compiler framing, session lifetime and independently replayed failures."""

import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import edit_packet
import preview_edit
import preview_session as ps
import preview_worker as worker
import regression
import review
from test_prove_live import Z3, source


SPX = os.environ.get("SPX_PREVIEW_WORKER")


class Frames(unittest.TestCase):
    def test_strict_envelope_and_request_binding(self):
        request = b'{"seq":1}\n'
        doc = dict(seq=1, request=review.digest(request), code=0, data="{}\n")

        def decode(raw):
            return worker._decode(raw, request, 1)

        self.assertEqual(decode(review.encode(doc)), (0, b"{}\n"))
        for changes in (
            dict(seq=2),
            dict(seq=True),
            dict(code=True),
            dict(code=2),
            dict(data="{}"),
            dict(extra=1),
            dict(request=review.digest(request.strip())),
        ):
            with self.assertRaises(ValueError):
                decode(review.encode({**doc, **changes}))
        with self.assertRaises(ValueError):
            decode(b'{"seq":1,' + review.encode(doc)[1:])


@unittest.skipUnless(os.name == "posix", "Unix pipes required")
class Process(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.cli = self.root / "compiler"

    def fake(self, action, *, defer_ready=False):
        program = (
            """import hashlib, json, pathlib, sys, time
print("ready",flush=True)
for line in sys.stdin.buffer:
    item=json.loads(line)
    response=dict(seq=item["seq"],request="sha256:"+hashlib.sha256(line).hexdigest(),code=0,data="{}\\n")
    """
            + action
            + "\n"
        )
        self.cli.write_text(
            "#!/bin/sh\nexec "
            + shlex.quote(sys.executable)
            + " -I -B -c "
            + shlex.quote(program)
            + "\n"
        )
        self.cli.chmod(0o700)
        self.binary = regression.file_digest(self.cli)
        return worker.start(
            self.cli, self.binary, self.root, {}, defer_ready=defer_ready
        )

    def test_deferred_startup_expiry_before_first_send(self):
        with (
            self.assertRaisesRegex(ValueError, "worker deadline"),
            self.fake("pass", defer_ready=True) as client,
        ):
            with patch.object(
                worker, "monotonic", return_value=client.startup_deadline + 1
            ):
                client.graph(self.cli, self.binary, b"sample")
        self.assertEqual(client.seq, 0)
        self.assertIsNotNone(client.process.poll())
        self.assertFalse(client.directory.exists())

    def test_deferred_startup_rechecks_binary(self):
        with (
            self.assertRaisesRegex(ValueError, "worker startup drift"),
            self.fake("pass", defer_ready=True) as client,
        ):
            with patch.object(regression, "file_digest", return_value="changed"):
                client.graph(self.cli, self.binary, b"sample")
        self.assertEqual(client.seq, 0)
        self.assertIsNotNone(client.process.poll())

    def test_inventory_failure_aborts_pending_handshake(self):
        before = self.root / "base.spx"
        before.write_bytes(b"source")
        observed = []

        def fail_inventory(profile):
            client = review._preview_worker.get()
            self.assertIsNotNone(client.startup_deadline)
            observed.append(client)
            raise ValueError("inventory failed")

        self.fake("pass")
        with (
            patch.object(preview_edit, "tools", side_effect=fail_inventory),
            self.assertRaisesRegex(ValueError, "inventory failed"),
            ps.Session.open_resident(self.cli, before, self.root),
        ):
            self.fail("inventory required")
        self.assertEqual(len(observed), 1)
        self.assertIsNotNone(observed[0].process.poll())
        self.assertFalse(observed[0].directory.exists())
        self.assertIsNone(review._preview_worker.get())
        self.assertIsNone(review._tool_reads.get())

    def test_exit_extra_reply_overflow_and_timeout(self):
        for action in (
            "sys.exit(1)",
            'print(json.dumps(response)+"\\n{}",flush=True)',
            'print("x"*300,flush=True)',
            "time.sleep(10)",
        ):
            with self.subTest(action=action):
                with self.assertRaises(ValueError), self.fake(action) as client:
                    with (
                        patch.object(worker, "TIMEOUT", 0.5),
                        patch.object(worker, "RESPONSE", 200),
                    ):
                        client.graph(self.cli, self.binary, b"sample")
                self.assertIsNotNone(client.process.poll())
                self.assertFalse(client.directory.exists())

    def test_probe_drift_and_invalid_commands(self):
        (self.root / "probe.spx").write_bytes(b"sample")
        with self.fake(
            'pathlib.Path("probe.spx").write_bytes(b"changed"); print(json.dumps(response),flush=True)'
        ) as client:
            for cmd in (
                [self.cli, "run"],
                [self.cli, "interpret", "probe.spx", "--function", "f", "--other"],
            ):
                with self.assertRaisesRegex(ValueError, "worker (command|arguments)"):
                    client.interpret(self.root, cmd)
            with self.assertRaisesRegex(ValueError, "probe drift"):
                client.interpret(
                    self.root, [self.cli, "interpret", "probe.spx", "--function", "f"]
                )
        self.assertEqual((self.root / "probe.spx").read_bytes(), b"sample")

    def test_bad_reply_does_not_publish_or_fall_back(self):
        self.fake('response["seq"]+=1; print(json.dumps(response),flush=True)')
        base = self.root / "base.spx"
        base.write_bytes(b"before")
        with (
            patch.object(preview_edit, "tools", return_value={}),
            patch.object(
                ps.Session, "_snapshot", return_value=({"status": "proved"}, {}, None)
            ),
        ):
            session = ps.Session(self.cli, base, "body", self.root, incremental=True)
        edit = edit_packet.pack(b"before", b"after")
        before = dict(session.stats)
        with (
            patch.object(preview_edit, "tools", return_value={}),
            patch.object(subprocess, "run", side_effect=AssertionError),
            patch.object(review, "run_child", side_effect=AssertionError),
            patch.object(
                ps.Session,
                "_snapshot",
                side_effect=lambda path, data, cache: review.compile_snapshot(
                    self.cli, data, self.binary
                ),
            ),
            session.resident() as state,
            self.assertRaisesRegex(ValueError, "worker reply binding"),
        ):
            session.preview_batch([(edit, 0)])
        self.assertFalse(state.active)
        self.assertEqual((dict(session.stats), session.version), (before, -1))
        self.assertIsNone(review._preview_worker.get())
        self.assertIsNone(review._tool_reads.get())


@unittest.skipUnless(
    SPX and Z3 and os.name == "posix", "set SPX_PREVIEW_WORKER and install solver"
)
class LiveResident(unittest.TestCase):
    def test_one_worker_from_baseline_and_no_ambient_route(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            compiler = Path(SPX).resolve()
            before, after = root / "base.spx", root / "candidate.spx"
            before.write_text(source())
            after.write_text(source(body="0 + 0"))
            edit = edit_packet.pack(before.read_bytes(), after.read_bytes())
            proof = preview_edit.generate(compiler, before, after, "body")
            self.assertEqual(proof["status"], "clear")
            with (
                patch.object(subprocess, "Popen", wraps=subprocess.Popen) as launch,
                patch.object(subprocess, "run", side_effect=AssertionError),
                patch.object(review, "run_child", side_effect=AssertionError),
                ps.Session.open_resident(compiler, before, root) as (session, metrics),
            ):
                self.assertEqual(metrics.stats()["worker_graph"], 1)
                self.assertEqual(session.cached[0], proof["before"])
                self.assertIsNone(review._preview_worker.get())
                self.assertIsNone(review._tool_reads.get())
                self.assertEqual(
                    session.preview_batch([(edit, 0)]), [(0, review.encode(proof))]
                )
                self.assertEqual(metrics.stats()["worker_graph"], 2)
                self.assertEqual(launch.call_count, 1)
                self.assertEqual(
                    launch.call_args.args[0], [compiler, "--preview-worker"]
                )
                self.assertIsNone(review._preview_worker.get())
                self.assertIsNone(review._tool_reads.get())
            self.assertFalse(metrics.active)
            self.assertIsNone(ps._accelerated.get())
            self.assertFalse(list(root.glob("preview-worker-*")))

    def test_unproved_baseline_releases_worker(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            before = root / "base.spx"
            before.write_text(source(body="1"))
            with self.assertRaisesRegex(ValueError, "proved baseline"):
                with ps.Session.open_resident(Path(SPX).resolve(), before, root):
                    self.fail("refuted baseline was accepted")
            self.assertFalse(list(root.glob("preview-worker-*")))
            self.assertIsNone(ps._accelerated.get())
            self.assertIsNone(review._tool_reads.get())
            self.assertIsNone(review._preview_worker.get())

    def test_complete_replay_and_cold_identity(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            compiler = Path(SPX).resolve()
            before, after = root / "base.spx", root / "candidate.spx"
            before.write_text(source(requires=("x == 7",)))
            after.write_text(source(requires=("x == 7",), body="1"))
            edit = edit_packet.pack(before.read_bytes(), after.read_bytes())
            proof = preview_edit.generate(compiler, before, after, "body")
            self.assertEqual(proof["status"], "refuted")
            raw = review.encode(proof)
            session = ps.Session(compiler, before, "body", root, incremental=True)
            with session.resident() as reads:
                with (
                    patch.object(subprocess, "run", side_effect=AssertionError),
                    patch.object(review, "run_child", side_effect=AssertionError),
                ):
                    self.assertEqual(
                        session.preview_batch([(edit, 0), (edit, 1)]),
                        [(3, raw), (3, raw)],
                    )
                stats = reads.stats()
                self.assertEqual(
                    [
                        stats[k]
                        for k in ("worker_graph", "worker_interpret", "worker_trace")
                    ],
                    [4, 2, 2],
                )
                self.assertEqual(session.preview(edit, 2, prior=raw), (3, raw))
                self.assertEqual(reads.stats(), stats)
            self.assertFalse(reads.active)
            self.assertIsNone(review._preview_worker.get())
