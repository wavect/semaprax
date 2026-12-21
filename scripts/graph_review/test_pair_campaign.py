import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

HAS_Z3 = importlib.util.find_spec("z3") is not None
if HAS_Z3:
    import z3
    import pair_campaign as campaign


@unittest.skipUnless(HAS_Z3, "requires z3")
class CampaignTests(unittest.TestCase):
    def test_grid_and_screen(self):
        class Terms:
            args = [z3.BitVec("a", 64)] * 4
            pre = []

        with patch.object(campaign.body_terms, "lower", return_value=Terms()):
            terms, vectors = campaign.grid({})
        self.assertEqual(len(vectors), 625)
        self.assertEqual(campaign.screen(terms, vectors[0]), "feasible")
        self.assertEqual(len(campaign.pair.targets(terms.args, 4)), 1296)
        terms.pre = [(z3.BoolVal(False), z3.BoolVal(True))]
        self.assertEqual(campaign.screen(terms, vectors[0]), "excluded")
        terms.pre = [(z3.Bool("unbound"), z3.BoolVal(True))]
        self.assertEqual(campaign.screen(terms, vectors[0]), "unknown")

    def test_campaign_tallies_witnesses_and_replay(self):
        class Terms:
            args = [z3.Bool("x"), z3.Bool("y"), z3.Bool("z")]
            pre = []

        node = {"id": "demo.flags"}

        def evaluate(_compiler, _work, _data, _info, _node, values):
            return {
                "outcome": {
                    "kind": "failed"
                    if values == ["false", "true", "true"]
                    else "returned"
                },
                "interpreter": "digest",
            }

        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            source = root / "source.spx"
            source.write_bytes(b"source")
            info = dict(
                source="source", graph="graph", revision="rev", compiler="compiler"
            )
            with (
                patch.object(campaign, "tool_ids", return_value={"tool": "digest"}),
                patch.object(
                    campaign.prove_body,
                    "snapshot",
                    return_value=(info, {"demo.flags": node}),
                ),
                patch.object(campaign.body_terms, "lower", return_value=Terms()),
                patch.object(campaign.conflict_sets, "concrete"),
                patch.object(campaign.regression, "evaluate", side_effect=evaluate),
                patch.object(
                    campaign.regression, "file_digest", return_value="compiler"
                ),
            ):
                result = campaign.generate(Path("/compiler"), source, root)
                Terms.pre = [(z3.BoolVal(False), z3.BoolVal(True))]
                empty = campaign.generate(Path("/compiler"), source, root)
                self.assertEqual(empty["status"], "incomplete")
                self.assertEqual(empty["rows"][0]["counts"]["excluded"], 8)
                Terms.pre = [(z3.BoolVal(False), z3.BoolVal(False))]
                unsafe = campaign.generate(Path("/compiler"), source, root)
                self.assertEqual(unsafe["status"], "incomplete")
                self.assertEqual(unsafe["rows"][0]["counts"]["unknown"], 8)
        row = result["rows"][0]
        self.assertEqual(row["assignments"], 8)
        self.assertEqual(
            row["counts"], dict(feasible=8, excluded=0, unknown=0, returned=7, failed=1)
        )
        self.assertEqual(result["status"], "failure")
        full = campaign.render(result, False, campaign.review.MAX_REPORT)
        compact = json.loads(
            campaign.render(result, True, campaign.review.MAX_REPORT, full)
        )
        self.assertEqual(
            compact["rows"][0]["witnesses"][0]["arguments"], ["false", "true", "true"]
        )
        self.assertEqual(compact["scope"], "finite boundary grid only")
        with self.assertRaises(ValueError):
            campaign.render(result, True, campaign.review.MAX_REPORT, b"stale")
