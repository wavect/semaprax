"""Private service benchmark transport. No compiler required."""

from contextlib import contextmanager
import json
import os
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from rattle.common import EvidenceError
from rattle.service_io import Client, Frames, IDENTITIES, PROTOCOL, Ticket, decode


BASE = "sha256:" + "1" * 64


def success(serial, base=None):
    identity = {key: "sha256:" + "a" * 64 for key in IDENTITIES}
    kind = "refresh" if base else "work"
    receipt = dict(identity, authority=False, schema=f"semaprax.semantic-workspace-service-{kind}.v1")
    payload = dict(value=receipt, receipt_digest=BASE)
    if base:
        payload["old_workspace_revision"] = receipt["old_workspace_revision"] = base
        payload["generation_reused"] = receipt["generation_arc_reused"] = False
    return dict(
        jsonrpc="2.0",
        id=serial,
        result=dict(
            identity,
            authority=False,
            protocol=PROTOCOL + ".v1",
            schema=PROTOCOL + "-result.v1",
            payload=payload,
        ),
    )


def frame(row):
    return json.dumps(row).encode() + b"\n"


@contextmanager
def pair():
    read, write = os.pipe()
    with os.fdopen(read, "rb", buffering=0) as reader, os.fdopen(write, "wb", buffering=0) as writer:
        yield reader, writer


class FrameTests(unittest.TestCase):
    def test_fragmented_and_coalesced_replies(self):
        with pair() as (requests, send), pair() as (out, replies):
            client = Client(SimpleNamespace(stdin=send, stdout=out))
            first = client.send("workspace/open", {})
            second = client.send("workspace/refresh", {"expected_workspace_revision": BASE})
            self.assertEqual([json.loads(requests.readline())["id"] for _ in range(2)], [1, 2])
            with self.assertRaisesRegex(EvidenceError, "unexpected_service_ticket"):
                client.receive(second)
            replies.write(frame(success(1)) + frame(success(2, BASE)))
            with patch("rattle.service_io.os.read", wraps=os.read) as read:
                self.assertEqual(client.receive(first)[0]["id"], 1)
                self.assertEqual(client.receive(second)[0]["id"], 2)
                self.assertEqual(read.call_count, 1)
            replies.close()
            client.finish()

    def test_fragmented_read_and_exact_cap(self):
        with pair() as (out, replies), patch("rattle.service_io.MAX_REPLY", 5):
            replies.write(b"abcd\n12345\n")
            frames = Frames(out.fileno())
            read = os.read
            with patch("rattle.service_io.os.read", side_effect=lambda fd, n: read(fd, min(n, 2))):
                self.assertEqual(frames.read(time.monotonic_ns() + 10**9), b"abcd\n")
                with self.assertRaisesRegex(EvidenceError, "service_frame_too_large"):
                    frames.read(time.monotonic_ns() + 10**9)

    def test_stalled_tail_and_eof(self):
        with pair() as (out, replies):
            replies.write(b"{")
            frames = Frames(out.fileno())
            with self.assertRaises(TimeoutError):
                frames.read(time.monotonic_ns() + 25_000_000)
            replies.close()
            with self.assertRaisesRegex(EvidenceError, "unterminated"):
                frames.read(time.monotonic_ns() + 10**9)

    def test_blocked_write(self):
        with pair() as (_, send), pair() as (out, _):
            client = Client(SimpleNamespace(stdin=send, stdout=out))
            with self.assertRaises(TimeoutError):
                client.send("workspace/refresh", {"manifest": "x" * (1 << 20)}, timeout=0.05)

    def test_extra_frame_at_shutdown(self):
        with pair() as (_, send), pair() as (out, replies):
            client = Client(SimpleNamespace(stdin=send, stdout=out))
            replies.write(b"unsolicited\n")
            replies.close()
            with self.assertRaisesRegex(EvidenceError, "unexpected_service_tail"):
                client.finish()

    def test_ambiguous_envelopes_and_stale_identity(self):
        ticket = Ticket(1, BASE, 0, 0, 0)
        valid = success(1, BASE)
        self.assertEqual(decode(frame(valid), ticket), valid)
        for modify in (
            lambda r: r.update(id=True),
            lambda r: r.update(id=2),
            lambda r: r.update(error={}),
            lambda r: r.update(jsonrpc="1.0"),
            lambda r: r["result"].update(authority=True),
            lambda r: r["result"]["payload"].update(generation_reused=True),
            lambda r: r["result"]["payload"].update(receipt_digest=None),
            lambda r: r["result"]["payload"]["value"].update(workspace_revision=BASE),
            lambda r: r["result"]["payload"].update(old_workspace_revision="wrong"),
            lambda r: r["result"]["payload"]["value"].update(authority=True),
            lambda r: r["result"]["payload"]["value"].update(schema="wrong"),
        ):
            row = success(1, BASE)
            modify(row)
            with self.assertRaises(EvidenceError):
                decode(frame(row), ticket)
        with self.assertRaisesRegex(EvidenceError, "duplicate_json_key"):
            decode(frame(valid).replace(b'"authority":', b'"\\u0061uthority":true,"authority":'), ticket)

    def test_only_the_expected_parse_failure_is_an_edit_reference(self):
        ticket = Ticket(1, BASE, 0, 0, 0)
        data = dict(
            protocol=PROTOCOL + ".v1",
            schema=PROTOCOL + "-error.v1",
            authority=False,
            diagnostics=[dict(code="SPX-P201", severity="error")],
        )
        err = dict(jsonrpc="2.0", id=1, error=dict(code=-32000, data=data, message="test"))
        self.assertEqual(decode(frame(err), ticket), err)
        data["diagnostics"][0]["code"] = "SPX-G548"
        with self.assertRaisesRegex(EvidenceError, "unexpected_service_failure"):
            decode(frame(err), ticket)


class LocalCaptureTests(unittest.TestCase):
    def test_paired_results_match_raw_observations(self):
        from pathlib import Path
        from rattle.common import load
        from rattle.latency import _component_stats

        root = Path(__file__).resolve().parents[1]
        frames = load(root / "local-frame-cost.json")[0]
        refresh = load(root / "local-refresh-checked.json")[0]
        smoke = load(root / "local-edit-smoke.json")[0]
        self.assertEqual(frames["compiler_sha256"], refresh["compiler_sha256"])
        self.assertEqual(smoke["compiler"], refresh["compiler_sha256"])
        self.assertEqual(set(frames["cases"]), {"open", "malformed", "shared"})
        for case in frames["cases"].values():
            self.assertEqual(len(case["pairs"]), 30)
            for arm in ("previous", "chunked"):
                values = sorted(row[arm] for row in case["pairs"])
                self.assertEqual(case["summary"][arm], {"p50_ns": values[14], "p95_ns": values[28]})
        self.assertFalse(refresh["publication_authority"])
        samples = refresh["samples"]
        self.assertEqual([r["index"] for r in samples], list(range(1, 31)))
        self.assertEqual(len({r["revision"] for r in [refresh["warmup"], *samples]}), 31)
        components = {
            "fresh_startup": [s["initialization"] for s in samples],
            "fresh_including_startup": [s["initialization"] + s["fresh"]["total"] for s in samples],
        }
        for name in ("fresh", "retained"):
            for key in ("serialize", "roundtrip", "total"):
                components[f"{name}_{key}"] = [s[name][key] for s in samples]
        self.assertEqual(
            refresh["summary"], {k: _component_stats(v, "warm") for k, v in components.items()}
        )
        self.assertEqual(set(smoke["projects"]), {"tiny", "multi", "fanout"})
        for project in smoke["projects"].values():
            self.assertEqual(project["stale_dropped"], 1)
            self.assertEqual(len(project["summary"]), 6)
            for stats in project["summary"].values():
                self.assertEqual(stats["status"], "insufficient_samples")
                self.assertNotIn("p95_us", stats)
