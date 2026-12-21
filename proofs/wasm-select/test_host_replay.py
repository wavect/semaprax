"""Host proof inventory and continuation controls."""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import host_replay as host  # noqa: E402


class HostTests(unittest.TestCase):
    def test_returning_host_can_continue_only_after_nop(self):
        rows = {
            "entry": host.expected_rows("9", "original"),
            "mutant": host.expected_rows("9", "caller"),
            "status": host.expected_rows("9", "helper"),
        }
        traces = host.validate(rows)
        self.assertEqual(host.validate(dict(reversed(list(rows.items())))), traces)

        def at(site, depth, mode="return"):
            return next(
                row
                for row in traces[site]
                if row["before"] == depth and row["mode"] == mode
            )

        self.assertEqual(at("original", 256)["outcome"], "wasm_trap")
        duplicate = at("caller", 256)
        self.assertEqual(duplicate["events"], [[18, 257], [18, 258]])
        self.assertEqual(duplicate["after"], 258)
        wrapped = at("caller", 0xFFFFFFFE)
        self.assertEqual(wrapped["events"], [[18, 0xFFFFFFFF]])
        self.assertEqual(wrapped["answer"], "9")
        helper = at("helper", 255)
        self.assertEqual(helper["events"], [[18, 257]])
        self.assertEqual(helper["after"], 255)
        self.assertEqual(helper["outcome"], "returned")
        thrown = at("caller", 256, "throw")
        self.assertEqual(thrown["events"], [[18, 257]])
        self.assertEqual(thrown["outcome"], "host_exception")
        self.assertEqual(
            at("caller", 0xFFFFFFFD)["events"], [[18, 0xFFFFFFFE], [18, 0xFFFFFFFF]]
        )
        for row, key, wrong in (
            (duplicate, "events", [[18, 257]]),
            (wrapped, "after", 0xFFFFFFFF),
            (helper, "outcome", "wasm_trap"),
            (thrown, "events", [[18, 257], [18, 258]]),
            (at("original", 256), "answer", "9"),
            (at("original", 0xFFFFFFFF), "events", [[18, 0]]),
        ):
            original = row[key]
            row[key] = wrong
            with self.assertRaisesRegex(ValueError, "host trace drift"):
                host.validate(rows)
            row[key] = original

    def test_inventory_requires_each_case_and_only_ordinary_axioms(self):
        names = [
            "Reachable.reset_call_returns",
            "Reachable.decoded_reset_call_returns",
            "SelectorRoundTrip.parse_encode",
            "SelectorRoundTrip.returns",
            "SelectorHost.guard_bytes",
            "SelectorHost.decoded_of_translation",
            "SelectorHost.refused",
            "SelectorHost.undecodable",
            "SelectorHost.bound",
            "HostCase0.terminal",
            "HostCase1.terminal",
        ]
        lines = [
            f"'{name}' depends on axioms: [propext,\n Quot.sound]\n" for name in names
        ]
        lines[4] = "'SelectorHost.guard_bytes' does not depend on any axioms\n"
        text = "".join(lines)
        host.inventory_check(text, 2)
        for bad in (
            text.replace("Quot.sound", "sorryAx", 1),
            text.replace("HostCase1", "HostCase0"),
            text.replace(lines[4], ""),
            text.replace(lines[5], ""),
            text.replace(lines[7], ""),
            text.replace(lines[-1], ""),
            text + lines[-1],
        ):
            with self.assertRaises(ValueError):
                host.inventory_check(bad, 2)


if __name__ == "__main__":
    unittest.main()
