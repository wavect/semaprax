"""Offline regression checks for the AiLangCore collections map capture."""

from copy import deepcopy
import json
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import map_study as m  # noqa: E402

s = m.s
ARCHIVE = "3a49b63f0a152db12852eae65173f588b7cf9eb142f3e24c067b5e86ad0afdd4"


def read(raw):
    s.require(s.digest(raw) == ARCHIVE, "archive drift")
    data = json.loads(raw)
    s.require(s.encode(data) + b"\n" == raw, "noncanonical archive")
    return data


class Maps(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = read((m.e.HERE / "maps.json").read_bytes())
        cls.cases = cls.data["cases"]
        cls.enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}

    def test_pins(self):
        self.assertEqual(self.data["schema"], "semaprax.ailangcore-maps.v1")
        tools = self.data["tools"]
        self.assertEqual(tools["drivers"], m.drivers())
        self.assertEqual(tools["upstream"], s.UPSTREAM)
        self.assertEqual(tools["sdk"], s.SDK_SHA)
        self.assertEqual(tools["package"], s.RELEASE)
        self.assertEqual(tools["tokenizer"], s.tiktoken.__version__)
        self.assertEqual(set(self.data["sdk"]), set(m.e.PAYLOADS))

    def test_surface(self):
        inv = self.data["inventory"]
        self.assertEqual(
            inv["specifiedModules"], ["hash", "map", "set", "list", "queue", "stack"]
        )
        self.assertEqual(inv["modules"], [m.HASH, m.MAP])
        self.assertEqual(inv["hashExports"], ["collections.hashString"])
        self.assertIn("mapSet", inv["coreMapExports"])
        self.assertEqual(
            inv["specifiedMap"],
            "empty count has getOr set remove keys values builder builderPut builderFinish".split(),
        )
        rows = inv["mapExports"]
        self.assertEqual(len(rows), 6)
        for i, (name, args, primitive) in enumerate(m.WRAPPERS, start=82):
            row = rows["collections." + name]
            self.assertEqual(
                (row["number"], ",".join(row["params"]), row["primitive"]),
                (i, args, primitive),
            )
        observed = {op for row in self.cases.values() for op in row["mapOpcodes"]}
        self.assertEqual(observed, set(range(82, 88)))

    def test_wrappers_require_real_definitions_and_forwarding(self):
        exports = []
        defs = []
        for name, args, primitive in m.WRAPPERS:
            arglist = "params=" + args if args else ""
            variables = " ".join(f"Var(name={arg})" for arg in args.split(",") if arg)
            exports.append(f"  Export(name=collections.{name})")
            defs.append(
                "  Let(name=collections.%s) {\n    Fn(%s) { Block { Return { %s { %s } } } }\n  }"
                % (name, arglist, primitive, variables)
            )
        text = "\n".join(["Program {", *exports, *defs, "}"])
        self.assertEqual(m.wrappers(text), self.data["inventory"]["mapExports"])
        for drift in (
            text.replace(defs[0], ""),
            text.replace(defs[1], defs[0]),
            text + "\n" + defs[0],
            text + "\n" + exports[0],
            text.replace("MapCount", "MapBuilderFinish"),
            text.replace("Var(name=fallback)", "Var(name=key)"),
        ):
            with self.assertRaises(ValueError):
                m.wrappers(drift)

    def test_complete_entries(self):
        self.assertEqual(set(self.cases), set(m.CASES) | {m.CONTROL})
        for name, row in self.cases.items():
            raw = m.source(name)
            self.assertEqual(
                row["source"], dict(text=raw.decode(), **s.costs(raw, self.enc))
            )
            self.assertEqual(row["build"], m.BUILD)
            self.assertGreater(row["artifact"]["bytes"], 0)
            self.assertRegex(row["artifact"]["sha256"], r"^[0-9a-f]{64}$")
            runs = row["runs"]
            self.assertEqual(row["classification"], m.classify(name, runs))
            if name == m.CONTROL:
                self.assertEqual(
                    raw.count(b"Call(target=collections.mapBuilderFinish)"), 2
                )
                self.assertEqual(row["expected"], "refusal")
                self.assertEqual(row["classification"], "agreed-runtime-refusal")
                self.assertIn("requires an active builder", runs["nativeVM"]["stderr"])
                continue
            pairs, query, _ = m.CASES[name]
            table = dict(pairs)
            match query:
                case ("count",):
                    answer = len(table)
                case ("has", key):
                    answer = int(key in table)
                case ("get", key, default):
                    answer = table.get(key, default)
            self.assertEqual(row["expected"], answer)
            self.assertEqual(row["classification"], "agreed-value")
            for run in runs.values():
                self.assertEqual(
                    run, dict(exit=answer % 256, stdout=m.e.ai(answer), stderr="")
                )

    def test_runtime_drift(self):
        for name in ("negative", m.CONTROL):
            for mode in m.MODES:
                runs = deepcopy(self.cases[name]["runs"])
                runs.pop(mode)
                with self.assertRaisesRegex(ValueError, "missing"):
                    m.classify(name, runs)
                for key, value in (
                    ("exit", 0),
                    ("stdout", "wrong"),
                    ("stderr", "truncated"),
                ):
                    runs = deepcopy(self.cases[name]["runs"])
                    runs[mode][key] = value
                    with self.assertRaisesRegex(ValueError, "disagreement"):
                        m.classify(name, runs)
            with self.assertRaisesRegex(ValueError, "unexpected"):
                m.classify(
                    name, {mode: dict(exit=0, stdout="", stderr="") for mode in m.MODES}
                )

    def test_artifact_identity(self):
        changed = deepcopy(self.data)
        changed["cases"]["replace_get"]["artifact"] = self.cases["replace_count"][
            "artifact"
        ]
        with self.assertRaisesRegex(ValueError, "archive drift"):
            read(s.encode(changed) + b"\n")

    def test_instruction_boundaries(self):
        # The operand 83 and trailing constant payload 87 must not become opcodes.
        header = struct.pack("<4s6I", b"AIBC", 2, 0, 2, 1, 16, 1)
        code = struct.pack("<Iq", 82, 83)
        constants = struct.pack("<IIIBq", 2, 13, 1, 1, 87)
        self.assertEqual(m.map_opcodes(header + code + constants), [82])
        for bad in (
            header[:4],
            header + code[:-1],
            header.replace(b"AIBC", b"AICO") + code,
        ):
            with self.assertRaises(ValueError):
                m.map_opcodes(bad)


if __name__ == "__main__":
    unittest.main()
