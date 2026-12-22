"""Bounded request admission and private mixed-session orchestration."""

import base64
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from admission import Refusal
import validate_batch as batch


def encoded(data):
    return base64.b64encode(data).decode("ascii")


class Request(unittest.TestCase):
    def test_round_trip(self):
        raw = json.dumps(
            {
                "schemas": [encoded(b"{}")],
                "documents": [{"schema": 0, "document": encoded(b"null")}],
            }
        ).encode()
        self.assertEqual(batch.parse_request(raw), [(b"{}", b"null")])

    def test_rejections(self):
        for raw in [
            b'{"schemas":[],"schemas":[],"documents":[]}',
            b'{"schemas":["e31="],"documents":[{"schema":0,"document":""}]}',
            b'{"schemas":["e30="],"documents":[{"schema":true,"document":""}]}',
            b'{"schemas":["e30=","e30="],"documents":[{"schema":0,"document":""}]}',
            b'{"schemas":["e30="],"documents":[{"schema":1,"document":""}]}',
        ]:
            with self.subTest(raw=raw), self.assertRaises(Refusal):
                batch.parse_request(raw)


class Sessions(unittest.TestCase):
    def test_dedup_order_and_check_before_publication(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            tool = root / "tool"
            tool.touch()
            events = []

            class Session:
                report = {"binding": "binding"}

                def run(self, docs):
                    events.append(("run", docs))
                    return [[len(doc)] for doc in docs]

                def check(self):
                    events.append(("check",))

            def prepare(schema, compiler, emitter, cc, work):
                self.assertEqual(list(work.iterdir()), [])
                events.append(("prepare", schema))
                return Session()

            def packet(inputs, results):
                self.assertEqual([x[2] for x in inputs], [b"a", b"bc", b"def"])
                self.assertEqual(results, [[1], [2], [3]])
                return b"packet"

            with (
                patch.object(batch.native_session, "prepare", side_effect=prepare),
                patch.object(
                    batch.diagnostic_batch, "mixed_packet", side_effect=packet
                ),
                patch.object(
                    batch.diagnostic_batch, "expand_mixed", return_value=b"expanded"
                ),
            ):
                out = batch.validate(
                    [(b"x", b"a"), (b"y", b"bc"), (b"x", b"def")],
                    tool,
                    tool,
                    tool,
                    root,
                )
            self.assertEqual(out, b"expanded")
            self.assertEqual(sum(event[0] == "prepare" for event in events), 2)
            self.assertEqual(events[-2:], [("check",), ("check",)])

    def test_check_refusal_propagates(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            tool = root / "tool"
            tool.touch()

            class Session:
                report = {"binding": "binding"}

                def run(self, docs):
                    return [[0]]

                def check(self):
                    raise Refusal("dependency-drift")

            with (
                patch.object(batch.native_session, "prepare", return_value=Session()),
                patch.object(
                    batch.diagnostic_batch, "mixed_packet", return_value=b"packet"
                ),
                patch.object(
                    batch.diagnostic_batch, "expand_mixed", return_value=b"expanded"
                ),
                self.assertRaises(Refusal),
            ):
                batch.validate([(b"{}", b"0")], tool, tool, tool, root, packet=True)


class LongSession(unittest.TestCase):
    def test_reuses_session_and_frames_reports(self):
        import io

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            tool = root / "tool"
            tool.touch()
            request = (
                json.dumps(
                    {
                        "schemas": [encoded(b"{}")],
                        "documents": [{"schema": 0, "document": encoded(b"0")}],
                    }
                ).encode()
                + b"\n"
            )
            events = []

            class Session:
                report = {"binding": "binding"}

                def run(self, docs):
                    return [[0] for _ in docs]

                def check(self):
                    events.append("check")

            output = io.BytesIO()
            with (
                patch.object(
                    batch.native_session, "prepare", return_value=Session()
                ) as prepare,
                patch.object(
                    batch.diagnostic_batch, "mixed_packet", return_value=b"packet\n"
                ),
                patch.object(
                    batch.diagnostic_batch,
                    "expand_mixed",
                    return_value=b'{"valid":true}\n',
                ),
            ):
                batch.run_session(
                    io.BytesIO(request * 2), output, tool, tool, tool, root
                )
            self.assertEqual(prepare.call_count, 1)
            self.assertEqual(
                [json.loads(line) for line in output.getvalue().splitlines()],
                [[{"valid": True}], [{"valid": True}]],
            )
            self.assertEqual(len(events), 3)

    def test_refusal_keeps_prior_frame_only(self):
        import io

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            tool = root / "tool"
            tool.touch()
            request = (
                json.dumps(
                    {
                        "schemas": [encoded(b"{}")],
                        "documents": [{"schema": 0, "document": ""}],
                    }
                ).encode()
                + b"\n"
            )

            class Session:
                report = {"binding": "binding"}

                def run(self, docs):
                    return [[0]]

                def check(self):
                    pass

            output = io.BytesIO()
            with (
                patch.object(batch.native_session, "prepare", return_value=Session()),
                patch.object(
                    batch.diagnostic_batch, "mixed_packet", return_value=b"packet\n"
                ),
                patch.object(
                    batch.diagnostic_batch, "expand_mixed", return_value=b"{}\n"
                ),
                self.assertRaises(Refusal),
            ):
                batch.run_session(
                    io.BytesIO(request + b"{}\n" + request),
                    output,
                    tool,
                    tool,
                    tool,
                    root,
                    packet=True,
                )
            self.assertEqual(output.getvalue(), b"packet\n")
            self.assertEqual(sorted(p.name for p in root.iterdir()), ["tool"])


class PreparedSession(unittest.TestCase):
    def test_handshake_and_binding_requests(self):
        import io

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            tool = root / "tool"
            tool.touch()
            initial = {"schemas": [encoded(b"{}")]}
            request = {
                "bindings": ["binding"],
                "documents": [{"schema": 0, "document": ""}],
            }
            stream = io.BytesIO(
                b"".join(
                    json.dumps(x).encode() + b"\n" for x in (initial, request, request)
                )
            )
            output = io.BytesIO()

            class Session:
                report = {"binding": "binding"}

                def run(self, docs):
                    return [[0]]

                def check(self):
                    pass

            with (
                patch.object(
                    batch.native_session, "prepare", return_value=Session()
                ) as prepare,
                patch.object(
                    batch.diagnostic_batch, "mixed_packet", return_value=b"packet\n"
                ),
                patch.object(
                    batch.diagnostic_batch, "expand_mixed", return_value=b"{}\n"
                ),
            ):
                batch.run_prepared(stream, output, tool, tool, tool, root)
            self.assertEqual(prepare.call_count, 1)
            self.assertEqual(
                [json.loads(line) for line in output.getvalue().splitlines()],
                [{"ready": ["binding"]}, [{}], [{}]],
            )

    def test_invalid_binding_aborts_after_ready(self):
        import io

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            tool = root / "tool"
            tool.touch()
            initial = {"schemas": [encoded(b"{}")]}
            invalid = {
                "bindings": ["unknown"],
                "documents": [{"schema": 0, "document": ""}],
            }
            stream = io.BytesIO(
                b"".join(json.dumps(x).encode() + b"\n" for x in (initial, invalid))
            )
            output = io.BytesIO()

            class Session:
                report = {"binding": "binding"}

                def check(self):
                    pass

            with (
                patch.object(batch.native_session, "prepare", return_value=Session()),
                self.assertRaises(Refusal),
            ):
                batch.run_prepared(stream, output, tool, tool, tool, root)
            self.assertEqual(json.loads(output.getvalue()), {"ready": ["binding"]})
            self.assertEqual(sorted(p.name for p in root.iterdir()), ["tool"])
