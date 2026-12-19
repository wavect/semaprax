"""Independent edit reconstruction controls."""

from unittest import TestCase, main
from common import CheckedFailure, dumps, sha256
from formatter_cost import reconstruct


def reply(a, b, **overrides):
    row = dict(
        path="demo.spx",
        start=1,
        end=2,
        source_sha256=sha256(a),
        canonical_sha256=sha256(b),
        replacement_bytes=len(b) - 2,
    )
    row.update(overrides)
    return dumps(
        dict(
            schema="semaprax.fmt-check.v1",
            checked=1,
            canonical=False,
            max_replacement_bytes=4096,
            changes=[row],
        )
    )


class Rebuild(TestCase):
    def test_limit_and_omission(self):
        for size in (0, 1, 4096, 4097):
            a = b"axb"
            b = b"a" + b"y" * size + b"b"
            doc = reply(a, b, replacement="y" * size)
            missing = reply(a, b, omitted="replacement_too_large")
            if size > 4096:
                self.assertEqual(reconstruct(a, b, missing), "omitted")
                with self.assertRaises(CheckedFailure):
                    reconstruct(a, b, doc)
            else:
                self.assertEqual(reconstruct(a, b, doc), "reconstructed")
                with self.assertRaises(CheckedFailure):
                    reconstruct(a, b, missing)

    def test_bad_pins_ranges_and_payloads(self):
        a, b = b"axb", b"azb"
        for key, value in [
            ("source_sha256", "other"),
            ("canonical_sha256", "other"),
            ("start", True),
            ("end", 100),
            ("replacement_bytes", 2),
            ("replacement", "x"),
            ("omitted", "other"),
        ]:
            fields = dict(replacement="z")
            fields[key] = value
            with self.subTest(key=key), self.assertRaises(CheckedFailure):
                reconstruct(a, b, reply(a, b, **fields))


if __name__ == "__main__":
    main()
