import json
import unittest
from unittest.mock import patch

from driver_delta import digest, pack, unpack


class DriverDelta(unittest.TestCase):
    def test_roundtrip_modes_and_utf8(self):
        files = [
            ("first", "prefix π\nabc\nsuffix".encode()),
            ("second", "prefix π\nxyz\nsuffix".encode()),
            ("same", "prefix π\nabc\nsuffix".encode()),
        ]
        for raw in (False, True):
            wire = pack(files, raw_only=raw)
            self.assertEqual(unpack(wire, [name for name, _ in files]), files)
            self.assertEqual(
                pack(unpack(wire, [name for name, _ in files]), raw_only=raw), wire
            )
        self.assertNotEqual(digest(files), digest(list(reversed(files))))

    def test_hostile_wire_and_order(self):
        files = [("a", "π & one".encode()), ("b", "π & two".encode())]
        wire = pack(files)
        with self.assertRaises(ValueError):
            unpack(wire, ["b", "a"])
        with self.assertRaises(ValueError):
            unpack(wire, ["a", "a"])
        for bad in (
            wire[:-1],
            b" " + wire,
            wire.replace(b'"schema":', b'"schema":"x","schema":'),
            b"\xff",
        ):
            with self.subTest(bad=bad[:30]), self.assertRaises(ValueError):
                unpack(bad, ["a", "b"])
        for key, value in [
            ("base_sha256", "sha256:" + "0" * 64),
            ("digest", "sha256:" + "0" * 64),
            ("schema", "wrong"),
        ]:
            doc = json.loads(wire)
            doc[key] = value
            altered = (
                json.dumps(
                    doc, sort_keys=True, ensure_ascii=False, separators=(",", ":")
                )
                + "\n"
            ).encode()
            with self.subTest(key=key), self.assertRaises(ValueError):
                unpack(altered, ["a", "b"])
        doc = json.loads(wire)
        doc["files"][1] = ["b", "e", 1, 1, "x"]
        altered = (
            json.dumps(doc, sort_keys=True, ensure_ascii=False, separators=(",", ":"))
            + "\n"
        ).encode()
        with self.assertRaises(ValueError):
            unpack(altered, ["a", "b"])

    def test_raw_fallback_and_limits(self):
        files = [("a", b"longish common source"), ("b", b"other")]
        doc = json.loads(pack(files))
        self.assertEqual(doc["files"][1][1], "r")
        for input_files in ([], [("a", b"x"), ("a", b"y")], [("a", b"\xff")]):
            with self.assertRaises(ValueError):
                pack(input_files)
        with patch("driver_delta.MAX_TOTAL", 3), self.assertRaises(ValueError):
            pack([("a", b"aa"), ("b", b"aa")])
        with patch("driver_delta.MAX_WIRE", 1), self.assertRaises(ValueError):
            pack([("a", b"a")])
        with patch("driver_delta.MAX_FILE", 1), self.assertRaises(ValueError):
            pack([("a", b"aa")])


class Selection(unittest.TestCase):
    def test_limit_ties_and_cost_scope(self):
        from measure_delta import choose_packet, RAW_KEY
        from driver_delta import WireLimit

        class Counter:
            @staticmethod
            def identity(_):
                return {"package_version": "0.12.0"}

            @staticmethod
            def count(data, _):
                return len(data)

        def pick(files, **kw):
            return choose_packet(files, "cl100k_base", counter=Counter(), **kw)

        single = [("one", b"x" * 1000)]
        batch = single + [("two", b"x" * 999 + b"y")]
        mode, key, wire, n = pick(single)
        self.assertEqual((mode, key, n), ("raw", RAW_KEY, len(key + wire)))
        self.assertEqual(pick(batch)[0], "delta")
        self.assertEqual(pick(batch, cold=False)[1], b"")
        with patch.object(Counter, "count", return_value=10):
            self.assertEqual(pick(batch)[0], "raw")
        with patch("driver_delta.MAX_WIRE", len(wire)):
            self.assertEqual(pick(single)[0], "raw")
        with patch("driver_delta.MAX_WIRE", len(pack(batch))):
            self.assertEqual(pick(batch)[0], "delta")
        with patch("driver_delta.MAX_WIRE", 1), self.assertRaises(WireLimit):
            pick(batch)
        with self.assertRaises(ValueError):
            choose_packet(single, "unknown")
        with self.assertRaises(ValueError):
            pick([("one", bytes([255]))])


if __name__ == "__main__":
    unittest.main()
