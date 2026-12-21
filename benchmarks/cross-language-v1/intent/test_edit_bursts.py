"""Replay editor frame bindings, edit coordinates and history offline."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bursts as b  # noqa: E402
import editor_history as history  # noqa: E402


class Bursts(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = history.burst_archive()
        cls.runs = cls.data["sessions"]
        cls.enc = b.c.encoders()

    def test_pins_and_every_prior_projection(self):
        self.assertEqual(self.data["schema"], "semaprax.intent-bursts.v1")
        prior = history.archive()
        old = json.loads((b.HERE / "intent.json").read_bytes())["history"]
        current = history.current_drivers(self, old["tools"]["drivers"])
        for path, sha in current.items():
            self.assertEqual(history.digest((b.c.ROOT / path).read_bytes()), sha, path)
        tools = self.data["tools"].copy()
        self.assertEqual(tools.pop("editor"), b.PRIOR)
        self.assertEqual(tools.pop("interactive"), b.drivers())
        self.assertEqual(tools["drivers"], b.e.drivers())
        self.assertEqual(tools["upstream"], b.e.l.r.s.UPSTREAM)
        self.assertEqual(tools["history"], b.e.ARCHIVES)
        for path, value in tools["history"].items():
            self.assertEqual(b.e.l.digest(b.HERE / path), value, path)
        chain = self.data["history"]
        pins = chain["tools"]
        self.assertEqual(pins["compiler"], "sha256:" + tools["binaries"]["compiler"])
        self.assertEqual(pins["baseline"], prior["history"]["tools"]["baseline"])
        scale = b.e.history.scale
        latest = b.e.history._archive("scale", b.e.history.PRIOR)
        middle = b.e.history._archive("discovery", latest["baseline"])
        first = b.e.history._archive("workspace", middle["baseline"])
        nested = history.digest(scale.encode(first | {"tools": pins}))
        nested = history.digest(
            scale.encode(middle | {"tools": pins, "replay": nested})
        )
        self.assertEqual(
            chain["scale_digest"],
            history.digest(scale.encode(latest | {"tools": pins, "replay": nested})),
        )
        rebuilt = prior | {"history": chain, "tools": tools}
        self.assertEqual(self.data["replay"], history.digest(b.e.l.r.s.encode(rebuilt)))
        self.assertEqual(
            self.data["matches"],
            {
                mode: history.digest(b.e.l.r.s.encode(prior["sessions"][mode]))
                for mode in b.ORDER
            },
        )

    def test_frames_and_costs(self):
        self.assertEqual(set(self.runs), set(b.MODES))
        b.validate(self.runs)
        for mode, run in self.runs.items():
            for case, row in run.items():
                with self.subTest(mode=mode, case=case):
                    for packet in row.values() if case == "control" else (row,):
                        pairs = list(
                            zip(packet["requests"], packet["sent"], strict=True)
                        )
                        if case == "control":
                            pairs.append((packet["wire"], packet["cost"]))
                        else:
                            pairs.extend(
                                zip(packet["frames"], packet["costs"], strict=True)
                            )
                        for raw, cost in pairs:
                            self.assertEqual(b.e.unpack(raw.encode())["jsonrpc"], "2.0")
                            self.assertEqual(b.c.measure(raw.encode(), self.enc), cost)

        def total(mode, vocab):
            burst = self.runs[mode]["burst"]
            return sum(c[vocab] for c in burst["sent"] + burst["costs"])

        for v in ("o200k_base", "cl100k_base"):
            self.assertLess(total("deltaPull", v), total("intent", v))
            self.assertGreater(total("pull", v), total("intent", v))
            self.assertLess(total("quiet150", v), total("resident", v))

    def test_independent_reconstruction(self):
        for mode in ("deltaPush", "deltaPull"):
            run = self.runs[mode]

            def changes(raw):
                return b.e.unpack(raw.encode())["params"]["contentChanges"]

            text = changes(run["warm4"]["requests"][0])[0]["text"]
            for i, raw in enumerate(run["burst"]["requests"][:6]):
                for edit in changes(raw):
                    lines = text.splitlines(keepends=True)

                    def offset(point):
                        before = sum(map(len, lines[: point["line"]]))
                        line = lines[point["line"]]
                        # Decode only a whole number of UTF-16 code units.
                        prefix = line.encode("utf-16-le")[
                            : 2 * point["character"]
                        ].decode("utf-16-le")
                        return before + len(prefix)

                    a, z = (offset(edit["range"][key]) for key in ("start", "end"))
                    text = text[:a] + edit["text"] + text[z:]
                original = self.runs["resident"]["burst"]["requests"][i]
                self.assertEqual(text, changes(original)[0]["text"])
        push = b.e.unpack(self.runs["deltaPush"]["burst"]["frames"][0].encode())[
            "params"
        ]
        pull = b.e.unpack(self.runs["deltaPull"]["burst"]["frames"][0].encode())[
            "result"
        ]
        self.assertEqual(pull["version"], push["version"])
        self.assertEqual(
            [x[:2] for x in pull["items"]],
            [x["data"]["span"] for x in push["diagnostics"]],
        )
        self.assertEqual(pull["incomplete"], 0)
        self.assertTrue(
            all(
                x["data"]["source"] == history.digest(text.encode())
                for x in push["diagnostics"]
            )
        )

    def test_local_sample_shape(self):
        data = json.loads((b.HERE / "burst_times.json").read_bytes())
        self.assertEqual(data["unit"], "ns")
        self.assertEqual(len(data["rounds"]), 3)
        for r in data["rounds"]:
            self.assertEqual(set(r), set(b.MODES))
            for mode, samples in r.items():
                self.assertEqual(set(samples), set(self.runs[mode]) - {"control"})
                self.assertTrue(all(type(n) is int and n > 0 for n in samples.values()))
