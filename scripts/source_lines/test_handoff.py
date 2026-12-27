"""Offline selector controls. No installed compiler or vocabulary required."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import handoff as h  # noqa: E402
from text_exchange import TASK  # noqa: E402


class Counter:
    def __init__(self, costs):
        self.costs = costs
        self.frames = []

    def identity(self, name):
        return {"package_version": "0.12.0"}

    def count(self, data, name):
        self.frames.append((data, name))
        return self.costs[len(self.frames) - 1]


class Handoff(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.work = Path(folder.name)
        self.compiler = self.work / "compiler"
        self.compiler.write_bytes(b"fixture")
        self.compiler.chmod(0o700)

    def options(self, data, task=TASK):
        return h.alternatives(data, task, self.compiler, self.work)

    def exchange(self, files, encoded):
        probe = ["text1", {k: "~" + k for k in h.CODES}]
        packet = ["text1", encoded]
        calls = [
            ("pack", ["text1", h.CODES], probe),
            ("pack", ["text1", files], packet),
            ("unpack", packet, files),
        ]

        def respond(argv, *, input, stdout, cwd, **kwargs):
            verb, request, reply = calls.pop(0)
            self.assertEqual(argv, [self.compiler.resolve(), "source-packet", verb])
            self.assertEqual(input, h.wire(request))
            self.assertEqual(cwd.parent, self.work)
            stdout.write(h.wire(reply))
            return subprocess.CompletedProcess(argv, 0)

        with patch.object(subprocess, "run", side_effect=respond):
            result = self.options(h.wire(files))
        self.assertFalse(calls)
        self.assertEqual(list(self.work.iterdir()), [self.compiler])
        return result

    def test_complete_frame_cost_and_raw_ties(self):
        files = {"app": 'module a;\n@id("m.f")\nfn f(x: i64) -> i64\n{\n    x\n}\n'}
        encoded = {"app": "~Aa;\n~Bm.f~Cf(x~E~Dx~X"}
        frames = self.exchange(files, encoded)
        self.assertEqual(frames, (
            h.wire([[TASK, 'Use {"app":text}.'], files]),
            h.wire([[TASK, h.GUIDE, h.CODES], ["text1", encoded]]),
        ))
        self.assertLess(len(h.wire(encoded)), len(h.wire(files)))
        self.assertGreater(len(frames[1]), len(frames[0]))
        for tokenizer in h.PINNED_TOKENIZERS:
            for costs, index in [([1, 2], 0), ([2, 1], 1), ([1, 1], 0)]:
                counter = Counter(costs)
                self.assertEqual(h.choose(frames, counter, tokenizer), frames[index])
                self.assertEqual(counter.frames, [(frame, tokenizer) for frame in frames])

    def test_labels_exact_bytes_and_longest_phrase(self):
        files = {"z_0": "    let mut x = ~A; // é🙂e\u0301\r\n", "A": "", "a": "x" * 8192}
        packet = dict(files, z_0="~Ux = ~~A; // é🙂e\u0301\r\n")
        raw, compact = self.exchange(files, packet)
        shape = '{"z_0":text,"A":text,"a":text}'
        self.assertEqual(raw, h.wire([[TASK, f"Use {shape}."], files]))
        guide = h.GUIDE.replace('{"app":text}', shape)
        self.assertEqual(compact, h.wire([[TASK, guide, h.CODES], ["text1", packet]]))

    def test_malformed_refused_before_launch(self):
        with patch.object(subprocess, "run") as run:
            for data in [
                b"", b"{}", b"[]", b'{"a":null}', b'{"a":{"b":""}}', b'{"a":NaN}',
                br'{"a":"a","\u0061":"b"}', b'{"1":""}', b'{"a/b":""}', b'{"":"x"}',
                br'{"a":"\ud800"}', b'{"a":"\xff"}', b'{"a":""}{}',
                h.wire({"a": "é" * 4096 + "x"}), b'{"a":""}'.ljust(65537),
            ]:
                with self.assertRaises(ValueError):
                    self.options(data)
            for task in ("", "a" * 8193):
                with self.assertRaises(ValueError):
                    self.options(b'{"a":""}', task)
            run.assert_not_called()

    def test_only_predictable_wire_limits_allow_raw_fallback(self):
        files = {f"a{i}": "x" * 8192 for i in range(7)}
        files["a7"] = ""
        files["a7"] = "x" * (65536 - len(h.wire(files)))
        self.assertEqual(len(h.wire(files)), 65536)
        escapes = {f"a{i}": "~" * 8192 for i in range(4)}
        with patch.object(subprocess, "run") as run:
            for case in (files, escapes):
                raw, = self.options(h.wire(case))
                self.assertTrue(raw.endswith(h.wire(case) + b"]"))
            run.assert_not_called()

    def test_compiler_replacement_is_refused_even_for_matching_replies(self):
        def changed(*args):
            self.compiler.write_bytes(b"changed")

        with patch.object(h, "verify", side_effect=changed), self.assertRaisesRegex(ValueError, "compiler drift"):
            self.options(b'{"app":"module "}')

    def test_unexpected_refusals_warnings_and_output_drift_never_select_raw(self):
        for index in range(3):
            for status, warning, extra in [(1, b"", b""), (0, b"warning", b""), (0, b"", b" ")]:
                replies = [
                    ["text1", {k: "~" + k for k in h.CODES}],
                    ["text1", {"a": "~A"}],
                    {"a": "module "},
                ]

                def drift(argv, *, stdout, stderr, **kwargs):
                    changed = len(replies) == 3 - index
                    stdout.write(h.wire(replies.pop(0)) + (extra if changed else b""))
                    if changed:
                        stderr.write(warning)
                    return subprocess.CompletedProcess(argv, status if changed else 0)

                with patch.object(subprocess, "run", side_effect=drift), self.assertRaises(ValueError):
                    self.options(b'{"a":"module "}')


if __name__ == "__main__":
    unittest.main()
