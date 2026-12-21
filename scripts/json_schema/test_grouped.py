"""Lossless grouping, trust boundaries and byte limits for sparse responses."""

from copy import deepcopy
import json
from pathlib import Path
import subprocess
import sys
import unittest

import grouped as g
import responses as r
from table import STANDARD, digest, encode, pack


class Grouped(unittest.TestCase):
    def setUp(self):
        report = dict(
            protocol="semaprax.schema.v3",
            schema=digest(b"schema"),
            source=digest(b"source"),
            integer=digest(b"integer"),
            support={
                "decimal_value.spx": digest(b"decimal"),
                "equality.spx": digest(b"equality"),
            },
            errors=deepcopy(STANDARD)
            + [
                ["integer", "/type"],
                ["required", "/required/0"],
                ["type", "/properties/λ~0~1/type"],
                ["false", ""],
                ["enum", "/unobserved/enum"],
            ],
        )
        self.binding = digest(encode(report))
        self.report = dict(report, binding=self.binding)
        self.groups = [[5, 0, 4], [2], [6, 4, 0, 1, 1, 3], [5, 0, 4]]
        self.packets = [r.sparse(self.report, codes) for codes in self.groups]
        self.raw = g.join(self.packets, self.binding)

    def test_round_trip(self):
        self.assertEqual(self.raw.count(self.binding.encode()), 1)
        self.assertNotIn(b"unobserved", self.raw)
        self.assertEqual(
            json.loads(self.raw),
            [
                "spx.groups.1",
                self.binding,
                self.groups,
                [
                    ["integer", "/type"],
                    ["required", "/required/0"],
                    "/properties/λ~0~1/type",
                    ["false", ""],
                ],
            ],
        )
        for report in (None, self.report):
            for packets in (
                self.packets,
                self.packets[::-1],
                self.packets[:1],
                self.packets[1:2] * 256,
            ):
                raw = g.join(packets, self.binding, report)
                self.assertEqual(g.split(raw, self.binding, report), packets)
        self.assertNotEqual(self.raw, g.join(self.packets[::-1], self.binding))

    def test_five_metered_groups(self):
        data = json.loads(
            Path(__file__).with_name("local-structural.json").read_bytes()
        )["groups"]
        groups = [data[f"pairs{i}"] for i in range(5)]
        binding = groups[0]["binding"]
        packets = []
        for batch in groups:
            self.assertEqual(batch["binding"], binding)
            self.assertEqual(len(batch["codes"]), 8)
            packet = encode([r.WIRE, binding, batch["codes"], ["/uniqueItems"]])
            self.assertEqual(digest(r.expand(packet, binding)), batch["outputs"])
            self.assertEqual(len(packet), batch["sparse"]["bytes"])
            packets.append(packet)
        raw = g.join(packets, binding)
        self.assertEqual(raw.count(b"/uniqueItems"), 1)
        self.assertLess(len(raw), sum(map(len, packets)))
        self.assertEqual(g.split(raw, binding), packets)

    def test_conflicts_and_untrusted_mappings(self):
        other = digest(b"unrelated")
        mixed = self.packets[0].replace(self.binding.encode(), other.encode())
        with self.assertRaises(g.Refusal):
            g.join([self.packets[1], mixed], self.binding)
        with self.assertRaises(g.Refusal):
            g.split(self.raw, other)
        forged = self.packets[0].replace(b"/required/0", b"/required/1")
        with self.assertRaises(g.Refusal) as failure:
            g.join([self.packets[0], forged], self.binding)
        self.assertEqual(failure.exception.code, "conflict")
        # A consistent forgery requires a complete trusted table to detect.
        changed = g.join([forged, forged], self.binding)
        self.assertEqual(g.split(changed, self.binding), [forged, forged])
        with self.assertRaises(g.Refusal):
            g.join([forged, forged], self.binding, self.report)
        with self.assertRaises(g.Refusal):
            g.split(changed, self.binding, self.report)
        altered = deepcopy(self.report)
        altered["errors"][-1][1] = "/different/enum"
        with self.assertRaises(g.Refusal):
            g.split(self.raw, self.binding, altered)

    def test_reject_bad_inputs(self):
        line = self.packets[1]
        for packets in (
            [],
            line,
            [None],
            [b""],
            [line + b" "],
            [line] * 257,
            [r.sparse(self.report, [1] * 256), line],
        ):
            with self.assertRaises(g.Refusal):
                g.join(packets, self.binding)
        for groups, rows in (
            ([], []),
            ([[]], []),
            ([[True]], []),
            ([[0.0]], []),
            ([[-1]], []),
            ([[0] * 256, [1]], []),
            ([[1]], ["/extra"]),
            ([[4]], []),
            ([[4]], ["/a~2/type"]),
            ([[3]], [["type", "/type"]]),
        ):
            with self.assertRaises(g.Refusal):
                g.split(encode([g.WIRE, self.binding, groups, rows]), self.binding)
        for raw in (
            b"",
            b"\x80",
            self.raw[:-1],
            self.raw + b"\n",
            self.raw * 2,
            b" " * (r.LIMIT + 1),
            b"[" * 1500 + b"]" * 1500,
            self.raw.replace(b"spx.groups.1", b"spx.groups.2"),
        ):
            with self.assertRaises(g.Refusal):
                g.split(raw, self.binding)

    def test_limit_reconstructed_bytes(self):
        entry = "/" + "a" * 16000 + "/type"
        raw = encode([g.WIRE, self.binding, [[3]] * 66, [entry]])
        line = encode([r.WIRE, self.binding, [3], [entry]])
        self.assertLess(len(raw), r.LIMIT)
        self.assertGreater(len(line) * 66, r.LIMIT)
        with self.assertRaises(g.Refusal) as failure:
            g.split(raw, self.binding)
        self.assertEqual(failure.exception.code, "batch-bytes")
        with self.assertRaises(g.Refusal):
            g.join([line] * 66, self.binding)

    def test_cli(self):
        def run(mode, data, *, verify=False, ok=True):
            cmd = [sys.executable, "-B", "-I", g.__file__, mode, self.binding]
            if verify:
                cmd.append("--verify")
            process = subprocess.run(cmd, input=data, capture_output=True, timeout=10)
            self.assertEqual(process.returncode, 0 if ok else 1, process.stderr)
            if ok:
                self.assertEqual(process.stderr, b"")
            else:
                self.assertEqual(process.stdout, b"")
                self.assertIn("error", json.loads(process.stderr))
            return process.stdout

        lines = b"".join(self.packets)
        for verify in (True, False):
            table = pack(self.report) if verify else b""
            self.assertEqual(run("join", lines + table, verify=verify), self.raw)
            self.assertEqual(run("split", self.raw + table, verify=verify), lines)
        run("join", lines.rstrip(), ok=False)
        run("join", lines.replace(b"\n", b"\r\n"), ok=False)
        run("split", self.raw * 2, ok=False)
        run("split", self.raw, verify=True, ok=False)
        run(
            "split",
            self.raw.replace(b"/required/0", b"/required/1") + pack(self.report),
            verify=True,
            ok=False,
        )
