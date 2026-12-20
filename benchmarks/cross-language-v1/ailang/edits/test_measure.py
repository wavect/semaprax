"""Controls for source identity, byte spans and response binding."""

import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "edit_measure", Path(__file__).with_name("measure.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class Controls(unittest.TestCase):
    def test_paired_sequence_and_digest_after_diagnostic(self):
        for _, spx, ail in m.cases():
            for source in (spx, ail):
                states, patches = m.states(source)
                self.assertEqual(len(states), 4)
                self.assertEqual(states[0], states[2])
                self.assertNotEqual(states[2], states[3])
                for before, patch_, after in zip(
                    states, patches, states[1:], strict=False
                ):
                    self.assertEqual(m.apply(before, patch_), after)
                with self.assertRaises(ValueError):
                    m.apply(states[1], [m.m.sha(states[0]), *patches[1][1:]])
                with self.assertRaises(ValueError):
                    m.apply(states[0] + b" ", patches[0])

    def test_patch_bounds_utf8_and_shape(self):
        source = "aéz".encode()
        for patch_ in (
            [m.m.sha(source), 2, 3, "x"],
            [m.m.sha(source), 3, 2, "x"],
            [m.m.sha(source), True, 3, "x"],
            [m.m.sha(source), 1, 99, "x"],
            [m.m.sha(source), 1, 3, 1],
            [],
        ):
            with self.assertRaises(ValueError):
                m.apply(source, patch_)
        self.assertEqual(m.apply(source, [m.m.sha(source), 1, 3, "β"]), "aβz".encode())

    def test_forged_and_missing_replies_rejected(self):
        m.verify_reply(b"[0]\n", b"[0]\n")
        for raw in (b"[1]\n", b"[0]", b"[0]\n[0]\n"):
            with self.assertRaises(ValueError):
                m.verify_reply(raw, b"[0]\n")
        with self.assertRaises(ValueError):
            m.stream(None, None, None, [], [])
        with self.assertRaises(ValueError):
            m.stream(None, None, None, [b"x\n"], [])

    def test_reject_empty_workload_before_process_launch(self):
        # The workload validation is independent of tokenizer and tool setup.
        with (
            patch.object(m, "cases", return_value=[]),
            patch.object(m.m.ladder, "file_sha", return_value="pinned"),
            patch.object(m.m, "TokenCounter") as counter,
        ):
            counter.return_value.identity.return_value = {"package_version": "0.12.0"}
            with patch.object(Path, "is_dir", return_value=True):
                with self.assertRaises(ValueError):
                    m.run(Path("/compiler"), Path("/ailang"), Path("/tmp"))

    def test_candidate_substitution_and_patch_drift(self):
        for _, source, _ in m.cases():
            states, patches = m.states(source)
            changed = [*states[:-1], states[-1].replace(b"{ 2 }", b"{ 3 }")]
            with self.assertRaises(ValueError):
                m.validate_history(source, changed, patches)
            replaced = [*patches[:-1], [*patches[-1][:-1], "3"]]
            with self.assertRaises(ValueError):
                m.validate_history(source, states, replaced)

    def test_minimal_utf8_replacements(self):
        for old, new in [
            ("éx", "êx"),
            ("猫🚲é", "猫é"),
            ("α", "αβ"),
            ("", "⭐"),
            ("猫", "猫"),
            ("é", "é"),
        ]:
            p = m.client.patch(old.encode(), new.encode())
            self.assertEqual(m.apply(old.encode(), p), new.encode())
        self.assertEqual(
            m.client.patch("猫αx".encode(), "猫βx".encode())[1:], [3, 5, "β"]
        )

    def test_reject_limits_and_choose_brief_on_tie(self):
        class Counter:
            def identity(self, name):
                return {"package_version": "0.12.0"}

            def count(self, data, name):
                return 1

        for seq in [[], [b""] * 65, [b"x" * 32769], [b"x" * 32768] * 33, ["bad"]]:
            with self.assertRaises(ValueError):
                m.client.choose(seq, Counter(), "o200k_base")
        self.assertEqual(
            m.client.choose([b"x", b"x"], Counter(), "o200k_base"),
            ("brief", [b"x", b"x"], 2),
        )
        with self.assertRaises(ValueError):
            m.client.choose([b"x"], Counter(), "unknown")
