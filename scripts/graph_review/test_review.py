"""Focused graph traversal, budget, identity and live replay checks."""

import json
import base64
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import review

HERE = Path(__file__).resolve().parent
SPX = os.getenv("SPX")
ROOT = HERE.parents[1]


def function(name, *calls):
    return dict(
        id=name,
        kind="function",
        persistent=True,
        calls=list(calls),
        requires_graph=[],
        ensures_graph=[],
        effects=[],
        params=[],
        body=dict(
            id="body", kind="int", type_id="i64", ownership_mode="value", value="1"
        ),
    )


def graph(*nodes):
    return dict(
        schema="semaprax.graph.v10",
        revision=review.digest(b"revision"),
        view={"kind": "module"},
        nodes=list(nodes),
    )


def project(g):
    return review.review(
        review.encode(g), b"source", review.digest(b"compiler"), "root"
    )


def unpack(data):
    tag, authority, key, root, omitted, sites, totals, rows = json.loads(data)
    if tag != "sr1" or authority != "none":
        raise ValueError("unexpected review header")

    def counts(values):
        return {
            k: v
            for k, v in zip(
                (
                    "impossible-admission",
                    "restrictive-postcondition",
                    "no-op",
                    "unexamined",
                ),
                values,
                strict=True,
            )
            if v
        }

    result = dict(
        schema="semaprax.review-brief.v1",
        authority=authority,
        root=root,
        review="sha256:" + base64.urlsafe_b64decode(key + "=").hex(),
        omitted=omitted,
        divisor_sites=sites,
        counts=counts(totals),
        rows=[],
    )
    for path, effects, req, ens, div, findings in rows:
        item = dict(
            path=path,
            effects=effects,
            requires=req,
            ensures=ens,
            findings=counts(findings),
        )
        if div:
            item["divisor_sites"] = div
        result["rows"].append(item)
    return result


class Traversal(unittest.TestCase):
    def test_packed_boundaries_and_escaping(self):
        target = 'quote"\\\n,😀'
        report = project(graph(function("root", target), function(target)))
        original = json.loads(review.compact(report, 2048))
        data = review.compact(report, 2048, True)
        self.assertEqual(unpack(data), original)
        seen = set()
        for limit in range(1, len(data) + 1):
            try:
                wire = review.compact(report, limit, True)
            except ValueError:
                self.assertFalse(seen)
                continue
            self.assertLessEqual(len(wire), limit)
            decoded = unpack(wire)
            left = decoded["omitted"]
            seen.add(left)
            self.assertEqual(
                decoded, dict(original, omitted=left, rows=original["rows"][: 2 - left])
            )
        self.assertEqual(seen, {0, 1, 2})

    def test_shortest_canonical_cycle_and_diamond(self):
        leaf = function("leaf", "root")
        leaf["effects"] = ["clock.read"]
        g = graph(
            function("root", "b", "a"),
            function("b", "leaf"),
            leaf,
            function("a", "leaf"),
            function("other"),
        )
        first = project(g)
        g["nodes"].reverse()
        g["nodes"][-1]["calls"].reverse()
        second = project(g)
        self.assertNotEqual(first["graph"], second["graph"])
        self.assertEqual(first["functions"], second["functions"])
        self.assertEqual(
            [r["path"] for r in first["functions"]],
            [["root"], ["root", "a"], ["root", "b"], ["root", "a", "leaf"]],
        )
        self.assertEqual(first["functions"][-1]["effects"], ["clock.read"])

    def test_refusals(self):
        root = function("root")
        for bad in [
            graph(),
            graph(root, root),
            graph(function("root", "absent")),
            graph(dict(root, persistent=False)),
            graph(dict(root, calls=[0])),
            graph(dict(root, effects=None)),
            dict(graph(root), revision=""),
            dict(graph(root), schema="semaprax.graph.v11"),
            dict(graph(root), view={}),
        ]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                project(bad)
        with patch.object(review, "MAX_DEPTH", 1), self.assertRaises(ValueError):
            project(graph(function("root", "b"), function("b")))

    def test_byte_budget_ranking_and_digit_transition(self):
        leaf = function("é😀")
        leaf["requires_graph"] = [
            dict(
                kind="bool",
                type_id="bool",
                id="expr",
                ownership_mode="value",
                value=False,
            )
        ]
        nodes = [function(str(i)) for i in range(9)] + [leaf]
        report = project(
            graph(function("root", *(node["id"] for node in nodes)), *nodes)
        )
        full = review.compact(report, 10000)
        brief = json.loads(full)
        self.assertEqual(brief["rows"][0]["path"], ["root", "é😀"])
        self.assertEqual(brief["review"], review.digest(review.encode(report)))
        self.assertEqual(brief["omitted"], 0)
        self.assertEqual(review.compact(report, len(full)), full)
        for size in range(len(brief["rows"]) + 1):
            partial = review.encode(
                dict(brief, rows=brief["rows"][:size], omitted=11 - size)
            )
            self.assertEqual(review.compact(report, len(partial)), partial)
            if not size:
                with self.assertRaises(ValueError):
                    review.compact(report, len(partial) - 1)
            else:
                smaller = review.compact(report, len(partial) - 1)
                self.assertLess(len(smaller), len(partial))
                self.assertEqual(len(json.loads(smaller)["rows"]), size - 1)

    def test_source_drift_and_compiler_binding(self):
        raw = review.encode(graph(function("root")))
        with (
            patch.object(review, "read", side_effect=[b"old", b"new"]),
            patch.object(
                review,
                "compile_snapshot",
                return_value=(raw, review.digest(b"compiler")),
            ),
        ):
            with self.assertRaisesRegex(ValueError, "source changed"):
                review.generate("compiler", "path", "root")
        full = [
            review.review(raw, b"old", review.digest(c), "root")
            for c in (b"old", b"new")
        ]
        self.assertNotEqual(
            review.compact(full[0], 1024), review.compact(full[1], 1024)
        )


@unittest.skipUnless(SPX, "set SPX to a compiled semaprax binary")
class Live(unittest.TestCase):
    def test_fresh_replay(self):
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "demo.spx"
            original = (ROOT / "examples/effects.spx").read_bytes()
            source.write_bytes(original)
            packet = Path(work) / "packet.json"

            def run(*extra, ok=True, root="app.main"):
                result = subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        HERE / "review.py",
                        source,
                        "--compiler",
                        SPX,
                        "--root",
                        root,
                        *extra,
                    ],
                    capture_output=True,
                    timeout=90,
                )
                self.assertEqual(result.returncode, 0 if ok else 1, result.stderr)
                if not ok:
                    self.assertEqual(result.stdout, b"")
                return result.stdout

            wire = run()
            report = json.loads(wire)
            self.assertEqual(
                report["functions"][1]["path"], ["app.main", "clock.logical_tick"]
            )
            self.assertEqual(report["functions"][1]["effects"], ["clock.read"])
            self.assertEqual(report["counts"], {"unexamined": 1})
            self.assertEqual(report["source"], review.digest(original))
            self.assertEqual(report["authority"], "none")
            packet.write_bytes(wire)
            self.assertEqual(run("--verify", packet), b"review reproduced\n")
            run("--verify", packet, root="clock.logical_tick", ok=False)
            packet.write_bytes(
                review.encode(dict(report, authority="granted", compiler="/bin/false"))
            )
            run("--verify", packet, ok=False)
            packet.write_bytes(b"x" * (review.MAX_REPORT + 1))
            run("--verify", packet, ok=False)
            compact = run("--max-bytes", "512")
            self.assertLessEqual(len(compact), 512)
            self.assertEqual(json.loads(compact)["review"], review.digest(wire))
            packet.write_bytes(compact)
            run("--max-bytes", "512", "--verify", packet)
            packed = run("--max-bytes", "512", "--packed")
            self.assertEqual(unpack(packed), json.loads(compact))
            packet.write_bytes(packed)
            run("--max-bytes", "512", "--packed", "--verify", packet)
            run("--max-bytes", "512", "--verify", packet, ok=False)
            run("--packed", ok=False)
            packet.write_bytes(compact)
            source.write_bytes(original + b"\n")
            run("--max-bytes", "512", "--verify", packet, ok=False)
            self.assertEqual(source.read_bytes(), original + b"\n")
            source.write_bytes(b"broken")
            run(ok=False)

    def test_direct_divisor_question_survives_compaction(self):
        source = b'module sample;\n@id("safe.f") fn f(d:i64)->i64 { if d != 0 { 4 / d } else { 0 } }\n@id("app.main") fn main()->i64 { f(1) }\n'
        graph, binary = review.compile_snapshot(Path(SPX), source)
        report = review.review(graph, source, binary, "app.main")
        self.assertEqual(report["divisor_sites"], 1)
        self.assertEqual(report["functions"][1]["divisors"][0]["op"], "/")
        first = json.loads(review.compact(report, 512))["rows"][0]
        self.assertEqual(first["path"], ["app.main", "safe.f"])
        self.assertEqual(first["divisor_sites"], 1)

    def test_while_module(self):
        wire = review.generate(
            Path(SPX), ROOT / "benchmarks/cross-language-v1/kodo/v006.spx", "app.main"
        )
        rows = json.loads(wire)["functions"]
        self.assertEqual([r["id"] for r in rows], ["app.main", "v006.factorial"])
        self.assertEqual(rows[1]["requires"], 1)
        self.assertEqual(rows[1]["ensures"], 1)
