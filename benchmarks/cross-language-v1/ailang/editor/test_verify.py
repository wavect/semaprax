import copy
import importlib.util
from pathlib import Path
import unittest

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("verify", HERE / "verify.py")
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)


class Evidence(unittest.TestCase):
    def setUp(self):
        self.original = v.read(HERE / "local.json")
        self.repeat = v.read(HERE / "replay.json")

    def test_receipts_and_startup(self):
        self.assertEqual(len(v.compare(self.original, self.repeat)), 2)
        launch = v.read(HERE / "startup.json")
        v.startup(self.original, launch)
        launch["diagnostics"].reverse()
        with self.assertRaises(ValueError):
            v.startup(self.original, launch)

    def test_missing_reordered_or_altered_data(self):
        for mutate in (
            lambda doc: doc["tools"].update(compiler="other"),
            lambda doc: doc["wire_sha256"]["ailang"]["sent"].pop(),
            lambda doc: doc["wire_sha256"]["incremental"]["received"].reverse(),
            lambda doc: doc["traffic"]["lanes"]["semaprax"]["first_error_range"][
                "end"
            ].update(character=0),
            lambda doc: doc["traffic"]["lanes"]["ailang"]["total"].update(bytes=0),
            lambda doc: doc["traffic"]["tokenizers"].pop(),
            lambda doc: doc["source_sha256"]["semaprax"].reverse(),
            lambda doc: doc["wall_ns"]["ailang"][1].pop(),
            lambda doc: doc["wall_ns"]["semaprax"][3].__setitem__(22, -1),
            lambda doc: doc["median_first_ns"].update(save_cached=1),
            lambda doc: doc["median_update_ns"]["incremental"].pop(),
            lambda doc: doc["total_wall_ns"]["incremental"].__setitem__(3, 1),
        ):
            data = copy.deepcopy(self.repeat)
            mutate(data)
            with self.assertRaises(ValueError):
                v.compare(self.original, data)
