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
