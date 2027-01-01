#!/usr/bin/env python3
"""Opt-in single-file authority controls for bundled fold_effect."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
HERE = Path(__file__).resolve().parent.parent
LIBRARY = HERE / "std/list/src/list.spx"


def fold_source():
    text = LIBRARY.read_text(encoding="utf-8")
    marker = '@id("std.list.fold_effect")'
    if text.count(marker) != 1:
        raise ValueError("missing unique fold_effect declaration")
    start = text.index(marker)
    end = text.find('\n@id("', start + len(marker))
    return text[start : end if end >= 0 else len(text)]


def source():
    return (
        """module effect.list;
permit { process.stdout.write }
"""
        + fold_source()
        + """
@id("test.add") fn add(total:i64, item:i64)->i64 { total + item }
@id("test.emit") fn emit(total:i64, item:i64)->i64 uses { process.stdout.write } {
    let owner = "x"; let view = string_as_str(owner); let written = stdout_write(str_as_bytes(view)); total + item
}
@id("test.main") fn main()->i64 uses { process.stdout.write } {
    let input = vec_of<i64>(1, 2);
    let callback = emit;
    let first = fold_effect(input, 0, add);
    let second = fold_effect(input, 0, callback);
    if first == 3 && second == 3 && vec_len<i64>(input) == 2usize { 0 } else { 1 }
}
"""
    )


@unittest.skipUnless(
    SPX and Path(SPX).is_absolute() and TMPDIR and Path(TMPDIR).is_absolute(),
    "absolute SPX and TMPDIR required",
)
class ListEffectAuthority(unittest.TestCase):
    def test_exact_effect_instances_and_refused_authority(self):
        with tempfile.TemporaryDirectory(
            prefix="list-effect-authority-", dir=TMPDIR
        ) as directory:
            root = Path(directory).resolve()
            path = root / "list.spx"
            original = source()

            def command(text, *args, failure=None):
                path.write_text(text, encoding="utf-8")
                result = subprocess.run(
                    [SPX, *args, str(path)], cwd=root, capture_output=True, timeout=120
                )
                if failure:
                    self.assertNotEqual(
                        result.returncode, 0, (args, result.stdout, result.stderr)
                    )
                    self.assertIn(failure.encode(), result.stderr)
                else:
                    self.assertEqual(
                        result.returncode, 0, (args, result.stdout, result.stderr)
                    )
                return result

            graph = json.loads(command(original, "graph").stdout)
            rows = {
                r["callback_id"]: r
                for r in graph["effect_instances"]
                if r["template_id"] == "std.list.fold_effect"
            }
            self.assertEqual(set(rows), {"test.add", "test.emit"})
            self.assertEqual(rows["test.add"]["effects"], [])
            self.assertEqual(rows["test.emit"]["effects"], ["process.stdout.write"])
            self.assertTrue(all(r["instance_id"] for r in rows.values()))
            self.assertEqual(len({r["instance_id"] for r in rows.values()}), 2)
            self.assertEqual(command(original, "run").stdout, b"xx")

            # Single-source output permissions can be inferred. Argument
            # access always needs an explicit module permit.
            uses_args = original.replace(
                "process.stdout.write", "process.args.read"
            ).replace(
                'let owner = "x"; let view = string_as_str(owner); let written = stdout_write(str_as_bytes(view));',
                "let size = args_len();",
            )
            command(uses_args, "check")
            command(
                uses_args.replace("permit { process.args.read }", ""),
                "check",
                failure="SPX-E101",
            )
            command(
                original.replace(
                    "fn main()->i64 uses { process.stdout.write }", "fn main()->i64"
                ),
                "check",
                failure="SPX-E102",
            )
            bad_signature = original.replace(
                "fold_effect(input, 0, add)", "fold_effect(input, 0, wrong)"
            )
            bad_signature += '\n@id("test.wrong") fn wrong(a:bool, b:i64)->i64 { b }\n'
            command(bad_signature, "check", failure="SPX-E160")
            indirect = original.replace(
                "fold_effect(input, 0, add)",
                "fold_effect(input, 0, if true { add } else { add })",
            )
            command(indirect, "check", failure="SPX-E160")
            generic = original.replace(
                "fold_effect(input, 0, add)", "fold_effect(input, 0, generic)"
            )
            generic += (
                '\n@id("test.generic") fn generic<T>(a:i64, b:i64)->i64 { a + b }\n'
            )
            command(generic, "check", failure="SPX-E160")
            foreign = original.replace(
                "fold_effect(input, 0, add)", "fold_effect(input, 0, host_add)"
            )
            foreign = foreign.replace(
                "permit { process.stdout.write }",
                """permit { host.math, process.stdout.write }
@id("host.service") interface Arithmetic permits { host.math } {
@id("host.add") import rust fn host_add(a:i64,b:i64)->i64
    effects { host.math } failure status "host.math.v1";
}""",
            )
            command(foreign, "check", failure="SPX-E160")


if __name__ == "__main__":
    unittest.main()
