"""Admission controls for the closed private-main profile."""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import private_entry as entry  # noqa: E402


def graph():
    scalar = dict(type_id="i64", ownership_mode="value")
    args = [
        dict(scalar, kind="int", id="left", value="0"),
        dict(scalar, kind="int", id="right", value="63"),
    ]
    call = dict(scalar, id="call", kind="call", callee="app.select", args=args)
    body = dict(scalar, id="body", kind="block", statements=[], tail=call)
    fn = dict(
        kind="function",
        id="app.main",
        persistent=True,
        return_type_id="i64",
        params=[],
        calls=["app.select"],
        effects=[],
        requires_graph=[],
        ensures_graph=[],
        body=body,
    )
    return {"nodes": [fn]}


class PrivateEntryTests(unittest.TestCase):
    def test_guard_status_depth_and_nonreturn(self):
        samples = {
            "entry": entry.expected_rows("4", 18),
            "mutant": entry.expected_rows("9", 18),
            "status": entry.expected_rows("4", 19),
        }
        self.assertEqual(
            entry.validate_observations(samples), dict(entry="4", mutant="9")
        )
        helper, caller = samples["status"][6], samples["status"][8]
        self.assertEqual(helper["events"], [[18, 257]])
        self.assertEqual(caller["events"], [[19, 257]])
        self.assertEqual(samples["entry"][-1]["after"], 0xFFFFFFFF)
        self.assertEqual(samples["entry"][-2]["answer"], "4")
        for row, field, wrong in (
            (helper, "events", [[19, 257]]),
            (caller, "events", [[19, 257], [19, 257]]),
            (samples["entry"][6], "events", []),
            (samples["entry"][7], "outcome", "host_exception"),
            (samples["entry"][8], "after", 256),
            (samples["entry"][9], "answer", "4"),
            (samples["entry"][2], "before", True),
            (samples["mutant"][-1], "after", 0),
        ):
            original = row[field]
            row[field] = wrong
            with self.assertRaises(ValueError):
                entry.validate_observations(samples)
            row[field] = original
        samples["mutant"].pop()
        with self.assertRaises(ValueError):
            entry.validate_observations(samples)

    def test_graph_shape(self):
        doc = graph()
        self.assertEqual(entry.graph_arguments(doc), [0, 63])
        fn = doc["nodes"][0]
        block = fn["body"]
        call = block["tail"]
        arg = call["args"][0]
        for node, field, changed in (
            (doc, "nodes", [fn, fn]),
            (fn, "persistent", False),
            (fn, "requires_graph", ["extra"]),
            (fn, "effects", ["io"]),
            (fn, "params", ["extra"]),
            (fn, "calls", ["app.other"]),
            (block, "statements", ["extra"]),
            (call, "callee", "app.other"),
            (call, "args", [arg]),
            (arg, "type_id", "bool"),
            (arg, "id", "right"),
            (arg, "ownership_mode", "borrow"),
            (arg, "kind", "place"),
        ):
            original = node[field]
            node[field] = changed
            with self.subTest(field=field), self.assertRaises(ValueError):
                entry.graph_arguments(doc)
            node[field] = original

    def test_canonical_literals_only(self):
        doc = graph()
        arg = doc["nodes"][0]["body"]["tail"]["args"][0]
        for value in (0, True, "-1", "00", "+1", "64", " 2", "２"):
            arg["value"] = value
            with (
                self.subTest(value=value),
                self.assertRaisesRegex(ValueError, "literal"),
            ):
                entry.graph_arguments(doc)


if __name__ == "__main__":
    unittest.main()
