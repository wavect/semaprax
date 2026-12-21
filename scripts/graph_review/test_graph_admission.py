"""One unambiguous graph interpretation per fresh checked snapshot."""

import json
import unittest
from unittest.mock import patch

import capability_paths
import graph_batch
import impact
import module_shape
import policy
import review
from test_review import function, graph


class GraphAdmission(unittest.TestCase):
    def setUp(self):
        self.module = graph(
            function("root", "tail"), function("tail"), function("unused")
        )
        self.module["permits"] = []
        self.module["nodes"][0]["body"]["nested"] = dict(kind="call", callee="tail")
        self.wire = review.encode(self.module)

    def test_strict_even_in_ignored_metadata(self):
        base = review.encode(dict(self.module, metadata="placeholder"))
        bad = [
            base.replace(b'"placeholder"', value)
            for value in (
                b'{"a":0,"\\u0061":1}',
                b'{"\\ud800":1}',
                b'["\\udc00"]',
                b"1e500",
                b"-Infinity",
                b"NaN",
            )
        ]
        bad.extend(
            (
                base.replace(b'"nodes":', b'"nodes":[],"nodes":'),
                base.decode().encode("utf-16"),
                base.decode().encode("utf-32"),
            )
        )
        for data in bad:
            for check in (
                lambda: review.review(data, b"s", "cc", "root"),
                lambda: policy.snapshot_module(data, b"s", "cc", "root", "any"),
                lambda: impact.checked(data, b"s", "cc"),
                lambda: capability_paths.checked_graph(data, b"s", "cc"),
            ):
                with self.subTest(data=data[:100]), self.assertRaises(ValueError):
                    check()
        with self.assertRaises(ValueError):
            impact.roots_from_bytes('["root"]'.encode("utf-16"))
        with self.assertRaises(ValueError):
            review.decode(self.wire, len(self.wire) - 1)
        with self.assertRaises(ValueError):
            review.decode(b"[" * 3000 + b"]" * 3000)

    def test_checked_bytes_preserved(self):
        raw = review.encode(dict(self.module, label="😀π"))
        escaped = raw.replace("😀".encode(), b"\\ud83d\\ude00")
        self.assertEqual(review.decode(raw), review.decode(escaped))
        for data in (raw, escaped):
            result = review.review(data, b"s", "cc", "root")
            self.assertEqual(result["graph"], review.digest(data))
            self.assertEqual(
                capability_paths.checked_graph(data, b"s", "cc")[0]["graph"],
                result["graph"],
            )

    def test_batch_refuses_lossy_embedded_graph(self):
        request = graph_batch.request([b"s"])
        for invalid in ("1e999", '"\\ud800"', '{"a":1,"a":2}'):
            item = dict(
                index=0,
                source=review.digest(b"s"),
                graph='{"nodes":[],"m":' + invalid + "}\n",
            )
            raw = review.encode(
                dict(
                    schema=graph_batch.SCHEMA,
                    request=review.digest(request),
                    items=[item],
                )
            )
            with self.assertRaises(ValueError):
                graph_batch.decode(raw, request, [b"s"])

    def test_single_decode_and_analysis_per_function(self):
        # A disconnected node gets module analysis even when the root misses it.
        for read, expected in (
            (lambda: policy.snapshot(self.wire, b"s", "cc", "root", "any"), 2),
            (lambda: policy.snapshot_module(self.wire, b"s", "cc", "root", "any"), 3),
            (lambda: impact.checked(self.wire, b"s", "cc"), 3),
            (lambda: module_shape.summarize(self.wire, b"s", "cc", "root"), 3),
        ):
            with (
                patch.object(json, "loads", wraps=json.loads) as parse,
                patch.object(
                    review, "review_clauses", wraps=review.review_clauses
                ) as clauses,
                patch.object(
                    review, "review_divisors", wraps=review.review_divisors
                ) as divisors,
            ):
                first = read()
                self.assertEqual(parse.call_count, 1)
                self.assertEqual(clauses.call_count, expected)
                self.assertEqual(divisors.call_count, expected)
                self.assertEqual(first, read())
                self.assertEqual(parse.call_count, 2)

    def test_disconnected_callable_still_checked(self):
        self.module["nodes"][-1]["calls"] = ["missing"]
        with self.assertRaisesRegex(ValueError, "unsupported call target"):
            impact.checked(review.encode(self.module), b"s", "cc")
