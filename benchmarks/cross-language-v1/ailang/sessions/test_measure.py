"""Refuse stale, malformed or incomplete check projections."""

import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "session_bench", Path(__file__).with_name("measure.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class Controls(unittest.TestCase):
    def test_verdict_binds_every_byte_and_preserves_warnings(self):
        request = b'["a","b"]'
        warning = dict(code="SPX-W101", severity="warning")
        items = [
            dict(exit=0, rows=[warning, dict(status="verified")]),
            dict(exit=1, rows=[dict(code="SPX-P207")]),
        ]
        reply = (
            m.wire(
                dict(
                    schema="semaprax.check-verdict.v1",
                    request=m.sha(request),
                    items=[[0, warning], [1, dict(code="SPX-P207")]],
                )
            )
            + b"\n"
        )
        m.verdict(reply, request, items)
        for raw, req in [
            (reply, request + b" "),
            (reply.replace(b"warning", b"error"), request),
            (reply.replace(b"0,", b"false,"), request),
            (reply.replace(b"P207", b"P106"), request),
            (reply.replace(b"," + m.wire(warning), b""), request),
        ]:
            with self.assertRaises(ValueError):
                m.verdict(raw, req, items)
        with self.assertRaises(ValueError):
            m.verdict(reply, request, items[::-1])

    def test_brief_preserves_message_and_byte_range(self):
        item = dict(
            exit=1,
            rows=[
                dict(
                    severity="error",
                    code="SPX-P104",
                    message="x",
                    location=dict(start=1, end=2),
                )
            ],
        )
        raw = b'[1,["error","SPX-P104",[1,2],"x"]]\n'
        m.brief(raw, item)
        for altered in [
            raw.replace(b"1,2", b"2,1"),
            raw.replace(b'"x"', b'"y"'),
            b"[1]\n",
            b"[0]\n",
        ]:
            with self.assertRaises(ValueError):
                m.brief(altered, item)

    def test_framing_and_duplicate_keys(self):
        for raw in [b"{}", b"{}\n{}\n", b'{"x":1,"x":1}\n']:
            with self.assertRaises(ValueError):
                m.decode(raw)

    def test_source_exchange_requires_equal_revisions_and_exact_raw_identities(self):
        spec = importlib.util.spec_from_file_location(
            "source_exchange", Path(__file__).with_name("source_exchange.py")
        )
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        rev = m.sha(b"revision")

        def row(index, src):
            return dict(
                index=index,
                source=m.sha(src),
                exit=0,
                rows=[dict(status="verified", revision=rev, path="probe.spx")],
            )

        raw = (
            m.wire(
                dict(
                    schema="semaprax.check-batch.v1",
                    items=[row(0, b"x "), row(1, b"x")],
                )
            )
            + b"\n"
        )
        self.assertEqual(mod.verify_pair(raw, b"x ", b"x"), rev)
        for changed in [
            raw.replace(rev.encode(), m.sha(b"other").encode(), 1),
            raw.replace(b'"exit":0', b'"exit":1'),
            raw.replace(m.sha(b"x").encode(), m.sha(b"y").encode()),
        ]:
            with self.assertRaises(ValueError):
                mod.verify_pair(changed, b"x ", b"x")

    def test_long_chains_admit_only_known_prior_refusals(self):
        source = b"source"
        footer = dict(status="verified", path="probe.spx", revision=m.sha(b"r"))
        item = dict(source=m.sha(source), exit=0, rows=[footer])
        ref = dict(
            shape="depth",
            n=128,
            checks=dict(
                compiler=dict(
                    source=m.sha(source), outcome="SPX-P207", response=m.sha(b"old")
                )
            ),
        )
        m.check_reference(item, ref, True)
        with self.assertRaises(ValueError):
            m.check_reference(item, ref, False)
        for bad in [dict(ref, shape="width"), dict(ref, n=127)]:
            with self.assertRaises(ValueError):
                m.check_reference(item, bad, True)
        with self.assertRaises(ValueError):
            m.check_reference(dict(item, exit=1), ref, True)
        accepted = dict(
            ref,
            checks=dict(
                compiler=dict(
                    source=m.sha(source),
                    outcome="accepted",
                    response=m.sha(m.wire(footer) + b"\n"),
                )
            ),
        )
        m.check_reference(item, accepted, True)
        with self.assertRaises(ValueError):
            m.check_reference(
                dict(item, rows=[dict(footer, revision=m.sha(b"other"))]),
                accepted,
                True,
            )

    def test_controlled_ailang_whitespace(self):
        spec = importlib.util.spec_from_file_location(
            "source_exchange", Path(__file__).with_name("source_exchange.py")
        )
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        source = m.ladder.sources("width", 4)["ailang"]
        view = mod.ailang_view(source, "width", 4)
        self.assertIn(b"export pure func compare", view)
        self.assertEqual(view.count(b"a<b"), 4)
        for extra in [b" ", b"-- comment", b'"literal"']:
            with self.assertRaises(ValueError):
                mod.ailang_view(source + extra, "width", 4)
