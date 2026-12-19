import json
import unittest

from postfix_evidence import EXAMPLES, stable


class PostfixEvidence(unittest.TestCase):
    def test_only_host_artifact_changes_are_ignored(self):
        for kind in ("linux", "grammar"):
            data = (EXAMPLES / f"{kind}-observations.json").read_bytes()
            expected = stable(data, kind)
            record = json.loads(data)
            replay = record.get("replay", record)
            replay["translator"] = "rebuilt"
            if kind == "linux":
                replay["clang"] = replay["node"] = "updated"
                replay["cases"][0]["native"] = "relinked"
            self.assertEqual(stable(json.dumps(record).encode(), kind), expected)
            replay["translator_source"] = "changed"
            self.assertNotEqual(stable(json.dumps(record).encode(), kind), expected)

    def test_semantics_and_token_counts_are_pinned(self):
        data = (EXAMPLES / "linux-observations.json").read_bytes()
        expected = stable(data, "linux")
        for key in ("value", "graph", "wasm", "generated", "source"):
            record = json.loads(data)
            record["replay"]["cases"][0][key] = "changed"
            self.assertNotEqual(stable(json.dumps(record).encode(), "linux"), expected)
        record = json.loads(data)
        record["cases"][0]["recipe"]["o200k_base"] += 1
        self.assertNotEqual(stable(json.dumps(record).encode(), "linux"), expected)
