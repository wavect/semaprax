"""Opt-in bounded UTF-8 list proofs and exact interpreter replay."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPX = os.environ.get("SPX", "")
PY = sys.executable
TMPDIR = os.environ.get("TMPDIR", "")
SOURCE = """module example.words;
@id("example.check") fn check(names: borrow Vec<string>) -> bool
    requires names.len() <= 3usize
    REQUIRES
    ensures PREDICATE
{ true }
@id("app.main") fn main() -> i64 ensures result == 0 { 0 }
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, PY, TMPDIR)),
    "absolute SPX, PY with z3, and TMPDIR required",
)
class TextListContracts(unittest.TestCase):
    def test_quantifiers_bounds_faults_and_receipt(self):
        with tempfile.TemporaryDirectory(prefix="text-list-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source, receipt = root / "words.spx", root / "receipt.json"

            def verify(predicate, code, requires="", *extra, template=SOURCE):
                text = template.replace("REQUIRES", requires).replace(
                    "PREDICATE", predicate
                )
                source.write_text(text, encoding="utf-8")
                out = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        PY,
                        "--scratch",
                        str(root),
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-1000:], out.stderr))
                if code == 2:
                    self.assertEqual(out.stdout, b"")
                    return None, None
                return out.stdout, json.loads(out.stdout)

            read = 'str_starts_with(vec_str_at(names, 0usize), str"pkg-")'
            guarded = "names.len() > 0usize && " + read
            template = SOURCE.replace("{ true }", "{ " + guarded + " }")
            property_ = "result == (" + guarded + ")"
            raw, good = verify(property_, 0, "", "--full", template=template)
            self.assertEqual(good["status"], "proved")
            receipt.write_bytes(raw)
            unguarded = template.replace(guarded, read)
            verify(property_, 2, "", "--replay", receipt, template=unguarded)
            _, failed = verify(property_, 3, "", "--explain", template=unguarded)
            (first,) = failed["failures"]
            self.assertEqual(first["phase"], "body")
            self.assertIsNone(first["clause"])
            self.assertEqual(first["arguments"], [[]])
            self.assertEqual(first["status"]["domain_id"], "semaprax.vec.v1")
            verify(
                property_,
                0,
                "requires names.len() > 0usize",
                "--full",
                template=unguarded,
            )

            exact = (
                "requires names.len() == 2usize\n"
                '    requires vec_str_at(names, 0usize) == "é"\n'
                '    requires vec_str_at(names, 1usize) == "école"'
            )
            prefix = 'forall word in names: str_starts_with(word, str"é")'
            raw, good = verify(prefix, 0, exact, "--full")
            self.assertEqual(good["status"], "proved")
            self.assertEqual(good["engine"], "text_list_contracts")
            receipt.write_bytes(raw)
            replay, _ = verify(prefix, 0, exact, "--full", "--replay", receipt)
            self.assertEqual(replay, raw)
            verify(prefix.replace('str"é"', 'str"x"'), 2, exact, "--replay", receipt)

            duplicate = (
                "requires names.len() == 2usize\n"
                '    requires vec_str_at(names, 0usize) == "é"\n'
                '    requires vec_str_at(names, 1usize) == "é"'
            )
            verify(
                "forall i: usize in 1usize..names.len(): vec_str_at(names, i - 1usize) == vec_str_at(names, i)",
                0,
                duplicate,
                "--full",
            )

            second = exact.replace('== "école"', '== "wrong"')
            _, bad = verify(prefix, 3, second, "--full")
            row = next(
                r for r in bad["analysis"]["functions"] if r["id"] == "example.check"
            )
            hit = next(
                o["replay"] for o in row["obligations"] if o["status"] == "refuted"
            )
            self.assertEqual(hit["args"], [["é", "wrong"]])
            self.assertEqual(hit["failure"]["index"], 1)
            self.assertEqual(hit["status"]["domain_id"], "semaprax.contract.v1")
            self.assertEqual(hit["status"]["code"], 2)
            self.assertTrue(hit["trace"])

            exists = 'exists word in names: word == "é"'
            _, empty = verify(exists, 3, "requires names.len() == 0usize", "--full")
            self.assertEqual(empty["status"], "refuted")
            verify(
                'exists i: usize in 0usize..names.len(): i == 0usize || vec_str_at(names, names.len()) == "x"',
                0,
                "requires names.len() == 1usize",
                "--full",
            )
            # The first test matches. A second iteration would access index two.
            verify(
                'exists i: usize in 0usize..names.len(): vec_str_at(names, i + 1usize) == "école"',
                0,
                exact,
                "--full",
            )
            _, exhausted = verify(
                exists, 3, exact.replace('== "é"', '== "école"'), "--explain"
            )
            self.assertEqual(
                exhausted["failures"][0]["arguments"], [["école", "école"]]
            )
            self.assertNotIn("index", exhausted["failures"][0])
            _, any_fault = verify(
                'exists i: usize in 0usize..names.len(): vec_str_at(names, i + 1usize) == "é"',
                3,
                exact,
                "--explain",
            )
            self.assertEqual(any_fault["failures"][0]["index"], 1)
            self.assertEqual(
                any_fault["failures"][0]["status"]["domain_id"], "semaprax.vec.v1"
            )
            # A matching prefix need not equal its literal. A proof by sampling
            # only literals would incorrectly accept this contract.
            _, extra = verify(
                'forall name in names: name == "pkg-"',
                3,
                'requires forall name in names: str_starts_with(name, str"pkg-")',
                "--explain",
            )
            counterexample = extra["failures"][0]["arguments"][0][0]
            self.assertTrue(counterexample.startswith("pkg-"))
            self.assertNotEqual(counterexample, "pkg-")
            _, vacuous = verify(prefix, 4, "requires names.len() > 3usize", "--full")
            self.assertEqual(vacuous["analysis"]["reason"], "empty_domain")
            _, fault = verify(
                'forall i: usize in 0usize..names.len(): vec_str_at(names, i + 1usize) == "é"',
                3,
                "requires names.len() == 1usize",
                "--full",
            )
            row = next(
                r for r in fault["analysis"]["functions"] if r["id"] == "example.check"
            )
            hit = next(
                o["replay"] for o in row["obligations"] if o["status"] == "refuted"
            )
            self.assertEqual(hit["status"]["domain_id"], "semaprax.vec.v1")
            self.assertTrue(hit["trace"])
            # A permitted empty list satisfies forall with a supported needle.
            verify(
                'forall word in names: str_contains(word, str"x")',
                0,
                "requires names.len() == 0usize",
                "--full",
            )
            _, incomplete = verify(
                "forall word in names: str_contains(word, word)",
                4,
                "requires names.len() == 0usize",
                "--full",
            )
            self.assertEqual(incomplete["status"], "incomplete")
            # Above eight, only the element-local fragment is admitted.
            wide = SOURCE.replace("<= 3usize", "<= 9usize")
            verify(prefix, 3, "", "--full", template=wide)
            _, correlated = verify(
                "forall i: usize in 0usize..names.len(): vec_str_at(names, i) == vec_str_at(names, 0usize)",
                4,
                "",
                "--full",
                template=wide,
            )
            self.assertEqual(correlated["status"], "incomplete")

    def test_literal_containment(self):
        with tempfile.TemporaryDirectory(prefix="text-contains-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source, receipt = root / "words.spx", root / "receipt.json"

            def verify(predicate, code, requires="", *extra, body="true"):
                source.write_text(
                    SOURCE.replace("REQUIRES", requires)
                    .replace("PREDICATE", predicate)
                    .replace("{ true }", "{ " + body + " }"),
                    encoding="utf-8",
                )
                out = subprocess.run(
                    [SPX, "verify", "--contracts", str(source), "--solver", PY]
                    + ["--scratch", str(root), "--full", *map(str, extra)],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-1000:], out.stderr))
                return out.stdout, json.loads(out.stdout) if code != 2 else None

            def target(report):
                return next(
                    r
                    for r in report["analysis"]["functions"]
                    if r["id"] == "example.check"
                )

            def witness(report):
                return next(
                    o["replay"]
                    for o in target(report)["obligations"]
                    if o["status"] == "refuted"
                )

            safe = 'forall word in names: !str_contains(word, str"..")'
            # Nonempty lists are admitted, so this is not an empty-list proof.
            _, good = verify(
                safe,
                0,
                "requires names.len() > 0usize\n"
                '    requires forall word in names: str_starts_with(word, str"pkg-")'
                ' && !str_contains(word, str".")',
            )
            self.assertEqual(
                [o["status"] for o in target(good)["obligations"]],
                ["excluded", "proved", "proved", "proved"],
            )
            read = '!str_contains(vec_str_at(names, 0usize), str"..")'
            guarded = "names.len() > 0usize && " + read
            verify(f"result == ({guarded})", 0, body=guarded)
            for given, then in (
                ('str_starts_with(word, str"é🚀")', 'str_contains(word, str"🚀")'),
                ('word == "a🚀🚀b"', 'str_contains(word, str"🚀🚀")'),
                (
                    'str_contains(word, str"ababa")',
                    'str_contains(word, str"aba") && str_contains(word, str"bab")',
                ),
                ('word != "x"', 'str_contains(word, str"")'),
            ):
                verify(
                    "forall word in names: " + then,
                    0,
                    "requires names.len() == 1usize\n"
                    "    requires forall word in names: " + given,
                )

            unsafe = (
                "requires names.len() == 2usize\n"
                '    requires vec_str_at(names, 0usize) == "pkg-safe"\n'
                '    requires forall word in names: str_starts_with(word, str"pkg-")'
            )
            raw, bad = verify(safe, 3, unsafe)
            hit = witness(bad)
            first, second = hit["args"][0]
            self.assertEqual(first, "pkg-safe")
            self.assertTrue(second.startswith("pkg-"))
            self.assertIn("..", second)
            self.assertEqual(hit["failure"]["index"], 1)
            self.assertEqual(hit["status"]["domain_id"], "semaprax.contract.v1")
            receipt.write_bytes(raw)
            self.assertEqual(verify(safe, 3, unsafe, "--replay", receipt)[0], raw)
            verify(safe.replace('".."', '"."'), 2, unsafe, "--replay", receipt)
            for old, new in (
                (second, second + "x"),
                (hit["trace"], hit["trace"][:-1] + "!"),
            ):
                changed = raw.replace(old.encode(), new.encode())
                self.assertNotEqual(changed, raw)
                receipt.write_bytes(changed)
                verify(safe, 2, unsafe, "--replay", receipt)

            # Both needles can overlap in a word too short for the third.
            _, overlap = verify(
                'forall word in names: !(str_contains(word, str"aba")'
                ' && str_contains(word, str"bab")) || str_contains(word, str"ababa")',
                3,
            )
            word = witness(overlap)["args"][0][-1]
            self.assertTrue("aba" in word and "bab" in word and "ababa" not in word)
            _, emoji = verify('forall word in names: !str_contains(word, str"🚀")', 3)
            self.assertIn("🚀", witness(emoji)["args"][0][-1])

            _, empty = verify(
                safe,
                4,
                "requires names.len() == 1usize\n"
                '    requires forall word in names: str_contains(word, str"..")'
                ' && !str_contains(word, str".")',
            )
            self.assertEqual(empty["analysis"]["reason"], "empty_domain")
            a, b = "a" * 200, "b" * 200
            for predicate in (
                "str_contains(word, vec_str_at(names, 0usize))",
                f'!str_contains(word, str"{a}") || !str_contains(word, str"{b}")',
            ):
                _, open_ = verify("forall word in names: " + predicate, 4)
                self.assertEqual(
                    open_["analysis"]["reason"], "unsupported text list profile"
                )

    def test_substring_representatives(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        from itertools import product
        import text_list_contracts as subject

        literals, needles = {"", "a", "ab.", "🚀"}, {"..", "a.a", ".a", "🚀."}

        def signature(word):
            return (
                max((p for p in literals if word.startswith(p)), key=len),
                frozenset(n for n in needles if n in word),
            )

        words = subject.substring_words(literals, needles)
        self.assertEqual(len(words), len(set(words)))
        counts = {}
        for word in words:
            if word not in literals:
                key = signature(word)
                counts[key] = counts.get(key, 0) + 1
        self.assertEqual(set(counts.values()), {subject.BOUND})
        # "é" is absent from every literal and stands for any other character.
        for size in range(7):
            for letters in product("ab.🚀é", repeat=size):
                self.assertIn(signature("".join(letters)), counts)
        with self.assertRaisesRegex(ValueError, "unsupported"):
            subject.substring_words({""}, set("abcdefgh"))
        with patch.object(subject, "MAX_TRANSITIONS", 8):
            with self.assertRaisesRegex(ValueError, "unsupported"):
                subject.substring_words(literals, needles)

    def test_solver_and_graph_drift(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import text_list_contracts
        import list_replay
        import review

        data = (
            SOURCE.replace("REQUIRES", "")
            .replace("PREDICATE", "forall name in names: name == name")
            .encode()
        )
        compiler = Path(SPX)
        raw, binary = review.compile_snapshot(compiler, data)

        def check(wire):
            return compiler_verify.check(compiler, data, wire, binary, None)

        with patch.object(
            text_list_contracts,
            "solve",
            return_value=(text_list_contracts.z3.unknown, None),
        ):
            result = check(raw)
        self.assertEqual(
            (result["status"], result["reason"]), ("incomplete", "solver_unknown")
        )
        graph = review.decode(raw)
        helper = next(n for n in graph["nodes"] if n.get("name") == "forall_1")
        helper["body"]["statements"].pop()
        self.assertEqual(check(review.encode(graph))["status"], "incomplete")

        wrapper = (
            data
            + b'\n@id("example.wrap") fn wrapper() -> i64 { let v = vec_push<string>(vec_with_capacity<string>(1usize), "abc"); let ignored = check(v); 0 }\n'
        )
        graph = review.decode(review.compile_snapshot(compiler, wrapper)[0])
        entry = next(n for n in graph["nodes"] if n["id"] == "example.wrap")
        vector = entry["body"]["statements"][0]["value"]
        list_replay.check_text_vector(vector, ["abc"])
        with self.assertRaises(ValueError):
            list_replay.check_text_vector(vector, ["abd"])
        vector["args"][0]["args"][0]["value"] = "2"
        with self.assertRaises(ValueError):
            list_replay.check_text_vector(vector, ["abc"])

    def test_replay_exhaustion_is_not_a_mismatch(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import regression
        import review

        compiler = Path(SPX)
        fuel = dict(kind="fuel_exhausted")
        depth = dict(kind="call_depth_exceeded")
        # Cover the enumerated and the element-local route.
        for bound in ("names.len() <= 1usize", "names.len() >= 1usize"):
            data = (
                SOURCE.replace("names.len() <= 3usize", bound)
                .replace("REQUIRES", "")
                .replace("PREDICATE", 'forall name in names: name == "x"')
                .encode()
            )
            raw, binary = review.compile_snapshot(compiler, data)

            def check():
                return compiler_verify.check(compiler, data, raw, binary, None)

            def incomplete():
                result = check()
                self.assertEqual(
                    (result["status"], result["reason"]),
                    ("incomplete", "unsupported text list replay budget"),
                )
                self.assertTrue(
                    all("obligations" not in row for row in result["functions"])
                )

            traces, run = [], regression.run

            def record(work, cmd):
                traces.append(run(work, cmd))
                return traces[-1]

            with patch.object(regression, "run", side_effect=record):
                self.assertEqual(check()["status"], "refuted")
            ((code, wire),) = traces
            good = review.decode(wire)
            events = good["events"]
            self.assertEqual(
                [e["outcome"] for e in events], ["passed", "failed", "aborted"]
            )

            def changed(**fields):
                reply = code, review.encode(dict(good, **fields))
                return patch.object(regression, "run", return_value=reply)

            for fields in (
                dict(outcome=fuel, events=events[:1]),
                dict(outcome=depth, events=[]),
                dict(outcome=fuel, events=events[:1], dropped=1),
                dict(events=events[:2], dropped=1),
            ):
                with self.subTest(bound=bound, exhausted=fields), changed(**fields):
                    incomplete()
            for fields in (
                dict(events=events[:2]),
                dict(dropped=1),
                dict(events=events[1:], dropped=1),
                dict(events=events[:2], dropped=1, outcome=dict(kind="returned")),
                dict(outcome=fuel, events=events[1:2]),
                dict(outcome=fuel, events=events[:1], revision="other"),
                dict(outcome=fuel, events=events[:1], source="other"),
                dict(outcome=fuel, events=events[:1], function="other"),
            ):
                with self.subTest(bound=bound, mismatch=fields), changed(**fields):
                    with self.assertRaisesRegex(ValueError, "wrong list contract"):
                        check()
            with patch.object(review, "MAX_SOURCE", len(data)):
                incomplete()
            error = ValueError("graph exceeds limit")
            with patch.object(review, "compile_snapshot", side_effect=error):
                incomplete()
            error = ValueError("compiler drift")
            with patch.object(review, "compile_snapshot", side_effect=error):
                with self.assertRaisesRegex(ValueError, "compiler drift"):
                    check()
            with patch.object(regression, "file_digest", return_value="other"):
                with self.assertRaisesRegex(ValueError, "compiler changed"):
                    check()


if __name__ == "__main__":
    unittest.main()
