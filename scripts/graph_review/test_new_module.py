"""Creation-only draft identity, formatting and failure controls."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import new_module as draft
from review import encode

CLIP = (
    b"probe app\nfn clip(x:i64,limit:i64)->i64{if x>limit{limit}else{x}}\n"
    b"fn main()->i64{clip(27,21)}\n"
)
FIXTURE = (
    Path(__file__).resolve().parents[2]
    / "benchmarks/cross-language-v1/thera/cases/clip.spx"
)
MAIN = b"fn main()->i64{1}"


def graph():
    prelude = [
        dict(
            kind=k,
            id=i,
            name=i.split(".")[-1],
            persistent=True,
            identity_origin="compiler_owned",
        )
        for i, k in draft.PRELUDE.items()
    ]
    functions = [
        dict(
            kind="function",
            id="app." + name,
            name=name,
            persistent=True,
            identity_origin="explicit",
        )
        for name in ("clip", "main")
    ]
    return dict(
        schema="semaprax.graph.v10",
        module="probe",
        view={"kind": "module"},
        permits=[],
        entrypoint="app.main",
        nodes=prelude + functions,
    )


class Draft(unittest.TestCase):
    def test_exact_input(self):
        expanded, module, expected = draft.expand(CLIP)
        self.assertEqual(module, "probe")
        self.assertEqual(expected, {"clip": "app.clip", "main": "app.main"})
        self.assertEqual(expanded.count(b"@id("), 2)
        self.assertEqual(draft.expand(CLIP.rstrip()), draft.expand(CLIP))
        self.assertEqual(
            draft.expand(b"demo.util my.pkg\n" + MAIN)[2], {"main": "my.pkg.main"}
        )

    def test_bad_header(self):
        for header in (
            b"",
            b"probe",
            b"probe  app",
            b"probe app ",
            b"probe app\r",
            b"x.y core.math",
            b"probe ..",
            b"probe 2",
            b"probe\tapp",
            b'probe app")',
            b"probe /tmp",
            b"a; b",
            b"probe \xff",
        ):
            with self.subTest(header=header), self.assertRaises(ValueError):
                draft.expand(header + b"\n" + MAIN)

    def test_identity_collision_and_hidden_declarations(self):
        for body in (
            b"module demo;\n" + MAIN,
            b'@id("prev")\n' + MAIN,
            b"@unused\n" + MAIN,
            MAIN + b"\n" + MAIN,
            b"record R {}\n" + MAIN,
            MAIN + b"\nrecord R {}",
            MAIN + b"fn z()->i64{0}",
            b" " + MAIN,
            b"fn nested()->i64{\n" + MAIN + b"\n}",
            b"fn g<T>() -> i64 { 1 }",
            b"fn a()->i64{(2]}",
            b"fn a()->i64{}{}",
            b"fn a()->i64{\x00}",
            b"//" + MAIN,
            b"/*\n" + MAIN + b"\n*/",
            b"fn a()->i64{'x'}",
        ):
            with self.subTest(body=body), self.assertRaises(ValueError):
                draft.expand(b"probe app\n" + body)
        with self.assertRaisesRegex(ValueError, "duplicate function"):
            draft.expand(CLIP.replace(b"fn clip", b"fn main"))

    def test_bounds(self):
        with self.assertRaisesRegex(ValueError, "size"):
            draft.expand(CLIP.ljust(draft.MAX_INPUT + 1))
        with self.assertRaisesRegex(ValueError, "nesting"):
            draft.expand(
                b"probe app\nfn foo()->i64{"
                + b"(" * draft.MAX_DEPTH
                + b"0"
                + b")" * draft.MAX_DEPTH
                + b"}"
            )
        with self.assertRaisesRegex(ValueError, "count"):
            draft.expand(b"probe app\n" + (MAIN + b"\n") * (draft.MAX_FUNCTIONS + 1))

    def test_graph_identity_and_shape(self):
        _, module, expected = draft.expand(CLIP)
        draft.validate(encode(graph()), module, expected)
        for edit in (
            dict(entrypoint="app.clip"),
            dict(module="another"),
            dict(permits=["fs.write"]),
            dict(schema="semaprax.graph.v999"),
            dict(nodes=graph()["nodes"][:-1]),
        ):
            with self.subTest(key=next(iter(edit))), self.assertRaises(ValueError):
                draft.validate(encode(dict(graph(), **edit)), module, expected)
        for edit in (
            dict(id="app.clip"),
            dict(name="clip"),
            dict(kind="record"),
            dict(persistent=False),
            dict(identity_origin="automatic"),
        ):
            data = graph()
            data["nodes"][-1].update(edit)
            with self.subTest(edit=edit), self.assertRaises(ValueError):
                draft.validate(encode(data), module, expected)
        data = graph()
        data["nodes"][0]["identity_origin"] = "explicit"
        with self.assertRaisesRegex(ValueError, "prelude"):
            draft.validate(encode(data), module, expected)

    def test_cli_no_partial_bytes(self):
        for bad in (b"probe app\n " + MAIN, CLIP.ljust(draft.MAX_INPUT + 1)):
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    draft.__file__,
                    "--compiler",
                    "unused",
                    "--scratch",
                    "unused",
                ],
                input=bad,
                capture_output=True,
                timeout=15,
            )
            self.assertEqual(proc.stdout, b"")
            self.assertEqual(proc.returncode, 1)
            self.assertTrue(proc.stderr.startswith(b"new module refused: "))


@unittest.skipUnless(
    os.getenv("SPX") and os.getenv("TMPDIR"), "requires SPX and SSD TMPDIR"
)
class Live(unittest.TestCase):
    def test_exact_clip_and_existing_module_refusal(self):
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            compiler = Path(os.environ["SPX"])
            original = FIXTURE.read_bytes()
            self.assertEqual(draft.create(compiler, folder, CLIP), original)
            with self.assertRaisesRegex(ValueError, "module and prefix"):
                draft.create(compiler, folder, original)
            self.assertEqual(list(folder.iterdir()), [])

    def test_original_draft_preserved_and_semantic_error(self):
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            original = b"tiny demo.fresh\nfn main()->i64{if true{12}else{9}}"
            path = folder / "draft.spx"
            path.write_bytes(original)
            cmd = [
                sys.executable,
                "-I",
                "-B",
                draft.__file__,
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                folder,
                "--input",
                path,
            ]
            proc = subprocess.run(cmd, capture_output=True, timeout=90)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertEqual(
                proc.stdout,
                b'module tiny;\n\n@id("demo.fresh.main")\nfn main() -> i64\n{\n    if true { 12 } else { 9 }\n}\n',
            )
            self.assertEqual(path.read_bytes(), original)
            path.write_bytes(b"tiny demo\nfn main()->i64{missing()}")
            proc = subprocess.run(cmd, capture_output=True, timeout=90)
            self.assertEqual(proc.returncode, 1)
            self.assertIn(b"compiler", proc.stderr)
            self.assertEqual(proc.stdout, b"")
            self.assertEqual(list(folder.iterdir()), [path])
