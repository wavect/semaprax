"""Interpreter replay of admitted values and the boundary before comparison."""

from decimal import Decimal
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import generate as g


def nested(value, levels):
    return "[" * levels + value + "]" * levels


# Preserve number spellings, escaped keys and original UTF-8 bytes.
PAIRS = (
    ('""', ' "" ', True),
    ('"a"', '"ab"', False),
    ('"a"', r'"\u0061"', True),
    (r'"\u0000\u0022\u002f\u005c"', r'"\u0000\"\/\\"', True),
    (r'"\t\r\n\b\f"', r'"\u0009\u000D\u000A\u0008\u000C"', True),
    ('"café😀!"', r'"caf\u00e9\ud83d\ude00!"', True),
    ('"😀"', r'"\ud83d\ude01"', False),
    ('"é"', r'"e\u0301"', False),
    ('"é"', r'"e\u0301"', True),
    ("false", "0", False),
    ("true", "1", False),
    ("null", "false", False),
    ("false", "true", False),
    ("true", "true", True),
    ("null", "null", True),
    ("-0e-10000", "0", True),
    ("-12.34500", "-12345e-3", True),
    ("1e10000", "10e9999", True),
    ("9007199254740993", "9007199254740992", False),
    ("0.10", "0.10000000000000001", False),
    ("{}", "[]", False),
    ("{}", "{}", True),
    ('{"a":1}', '{"a":1,"b":2}', False),
    ('{"a":1}', '{"b":1}', False),
    ('{"a":true}', '{"a":1}', False),
    ('{"a":[2],"b":null}', r' { "b":null, "\u0061": [2.0] } ', True),
    ('{"😀":{"":true}}', r'{"\uD83D\uDE00":{"":true}}', True),
    ('{"é":1}', r'{"e\u0301":1}', False),
    ("[]", "[]", True),
    ("[1]", "[1,2]", False),
    ("[1,2]", "[2,1]", False),
    ('[false,{"x":[1,2]}]', '[false,{"x":[1,3]}]', False),
    ('[null,{"x":0,"y":[true]}]', '[null,{"y":[true],"x":-0}]', True),
    (nested("0", 32), nested("0.0", 32), True),
)
ARRAYS = (
    ("[]", True),
    ("[1]", True),
    ("[1,2,1]", False),
    ("[true,1,false,0,null]", True),
    ('[false,"false",false]', False),
    ("[null,null]", False),
    ("[-0.0,false,0e10]", False),
    ("[100,1e2]", False),
    ("[9007199254740992,9007199254740993]", True),
    ("[{},[],[1,2],[2,1]]", True),
    (r'["A","\u0041"]', False),
    (r'["é","e\u0301"]', True),
    ("[[1],[1,2],[1.0]]", False),
    ('[{"a":1},{"a":true}]', True),
    (r'[{"x":[true],"y":1},0,{"y":1.0,"\u0078":[true]}]', False),
)
REFUSED = (
    (b"[1,]", 1),
    (b"{} null", 1),
    (b'"\xff"', 1),
    (rb'"\uD800"', 1),
    (rb'{"a":1,"\u0061":2}', 1),
    (r'[{"\ud83d\ude00":0,"😀":1}]'.encode(), 1),
    (nested("true", 33).encode(), 1),
    (b"[1e10001]", 2),
    (b'{"x":1e-10001}', 2),
)


def binding(name, raw):
    data = ", ".join(f"{n}u8" for n in raw)
    return f"let data{name} = [{data}];\nlet {name} = array_as_slice(data{name});"


def pairs(inputs):
    for left, right, expected in inputs:
        result = str(expected).lower()
        body = f"""{binding("a", left.encode())}
{binding("b", right.encode())}
validate(a) == 0 && validate(b) == 0 &&
equal(a, root(a), b, root(b)) == {result} &&
equal(b, root(b), a, root(a)) == {result}"""
        yield (left, right, expected), body


def arrays():
    for value, expected in ARRAYS:
        yield (
            (value, expected),
            f"""{binding("a", value.encode())}
validate(a) == 0 && unique(a, root(a)) == {str(expected).lower()}""",
        )


def refusals():
    for raw, code in REFUSED:
        yield (raw, code), f"{binding('a', raw)}\nvalidate(a) == {code}"


def entry(group):
    blocks = [
        g.PREAMBLE
        + """use function @id("json.equality.equal") from json.equality as equal;
use function @id("json.equality.unique") from json.equality as unique;
use function @id("std.data.json.scan.root") from std.data.json.scan as root;"""
    ]
    for i, (_, body) in enumerate(group):
        blocks.append(
            f'@id("schema.app.probe{i}")\nfn probe{i}() -> bool\n{{\n{body}\n}}'
        )
    guards = "\n".join(
        f"if !probe{i}() {{ return {i + 1}; }}" for i in range(len(group))
    )
    blocks.append('@id("schema.app.main")\nfn main() -> i64\n{\n' + guards + "\n0\n}")
    return "\n\n".join(blocks) + "\n"


def reference(value):
    # JSON booleans compare equal to 0/1 in Python. Tag scalar kinds before
    # comparing compound values so the host language cannot merge them.
    if isinstance(value, dict):
        return frozenset((key, reference(field)) for key, field in value.items())
    if isinstance(value, list):
        return tuple(reference(item) for item in value)
    return type(value), value


def decoded(text):
    return reference(json.loads(text, parse_float=Decimal, parse_int=Decimal))


class Equality(unittest.TestCase):
    def test_examples(self):
        for left, right, expected in PAIRS:
            self.assertEqual(decoded(left) == decoded(right), expected, (left, right))
        for value, expected in ARRAYS:
            items = decoded(value)
            self.assertEqual(len(items) == len(set(items)), expected, value)

    @unittest.skipUnless(os.environ.get("SPX"), "set SPX for structural Project replay")
    def test_interpreter(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory() as name:
            work = Path(name)
            validator, _ = g.compile_module(b"{}", compiler, work, structural=True)
            app = work / "app"
            src = app / "src"

            def run(command, *args):
                result = subprocess.run(
                    [compiler, command, app, *args],
                    cwd=work,
                    capture_output=True,
                    timeout=90,
                    text=True,
                    env={"HOME": name, "TMPDIR": name, "LC_ALL": "C"},
                )
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                return result.stdout

            # Isolate the depth boundary from the flat cases. The interpreter
            # charges each repeated scan to the normal per-project budget.
            groups = (
                list(pairs(PAIRS[:17])),
                list(pairs(PAIRS[17:-1])),
                list(pairs(PAIRS[-1:])),
                list(arrays()),
                list(refusals()),
            )
            for group in groups:
                with self.subTest(first=group[0][0]):
                    (src / "app.spx").write_text(entry(group), encoding="utf-8")
                    run("fmt")
                    run("fmt", "--check")
                    self.assertEqual((src / "validator.spx").read_bytes(), validator)
                    for filename in g.SUPPORT:
                        self.assertEqual(
                            (src / filename).read_bytes(),
                            (g.HERE / filename).read_bytes(),
                        )
                    failed = int(run("run"))
                    self.assertEqual(
                        failed, 0, group[failed - 1][0] if failed else None
                    )
            graph = json.loads(run("query", "--id", "json.equality.", "--json"))
            rows = {r["id"]: r for r in graph["matches"]}
            self.assertEqual(graph["schema"], "semaprax.project-query.v1")
            self.assertTrue(
                all(r["persistent"] and not r["effects"] for r in rows.values())
            )
            self.assertIn(
                "fn equal(a: borrow Slice<u8>, i: usize, b: borrow Slice<u8>, j: usize) -> bool",
                rows["json.equality.equal"]["signature"],
            )
            self.assertIn(
                "fn unique(input: borrow Slice<u8>, pos: usize) -> bool",
                rows["json.equality.unique"]["signature"],
            )
            # Project queries report cross-module calls.
            self.assertIn(
                "std.data.json.query.emit_at", rows["json.equality.text"]["calls"]
            )
            self.assertIn(
                "std.data.json.scan.next_member", rows["json.equality.lookup"]["calls"]
            )
            self.assertIn(
                "json.decimal.compare", rows["json.equality.descend"]["calls"]
            )
            self.assertIn(
                "std.data.json.scan.next_element", rows["json.equality.unique"]["calls"]
            )


if __name__ == "__main__":
    unittest.main()
