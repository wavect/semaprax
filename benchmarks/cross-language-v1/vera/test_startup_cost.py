"""Offline controls. No compiler, Vera, solver or benchmark process is invoked."""

import copy
import unittest
from unittest.mock import patch

import startup_cost as cost


class StartupControls(unittest.TestCase):
    def setUp(self):
        self.prior = cost.read(cost.HERE / "resident-session.json", cost.SESSION)
        self.session = copy.deepcopy(self.prior)
        self.comparison = cost.read(cost.HERE / "resident-cli.json", cost.COMPARISON)
        # Synthetic matching pins let these structural controls run after edits
        # without presenting an old timing as current checkout evidence.
        tools = cost.checkout_tools(self.prior)
        self.session["tools"] = tools
        self.comparison["tools"].update(copy.deepcopy(tools))
        self.comparison["tools"]["comparison"] = cost.digest(
            (cost.HERE / "compare_worker.py").read_bytes()
        )

    def test_paired_rotations(self):
        result = cost.audit(self.session, self.comparison, self.prior)
        row = result["cases"]["distinct"]
        self.assertEqual(row["fast_minus_vera_ns"]["total_ns"], 497220208 - 366820375)
        self.assertEqual(row["fast_minus_vera_ns"]["elapsed_ns"], 166921375 - 324843708)
        self.assertEqual(row["estimated_break_even"]["first_nonpositive_batch"], 2)
        self.assertEqual(row["fast_minus_historical_fast_ns"]["total_ns"], 0)
        self.assertEqual(
            row["median_paired_delta_ns"]["total_ns"], 499996750 - 366820375
        )
        for i, pair in enumerate(row["pairs"]):
            self.assertEqual(pair["order"], self.prior["rotation"][i])
            for mode in pair["order"]:
                self.assertEqual(
                    pair["samples"][mode],
                    self.prior["cases"]["distinct"]["timings"][mode][i],
                )

    def test_model_boundaries(self):
        for total, preview, first, last, possible in [
            (0, 0, 1, None, True),
            (-4, 2, 1, 3, True),
            (5, -5, 2, None, True),
            (6, -5, 3, None, True),
            (1, 0, None, None, False),
            (10, 5, None, None, False),
            (18, -1, 19, None, False),
            (17, -1, 18, None, True),
        ]:
            with self.subTest(total=total, preview=preview):
                value = cost.estimate(dict(total_ns=total, elapsed_ns=preview))
                self.assertEqual(value["first_nonpositive_batch"], first)
                self.assertEqual(value["last_nonpositive_batch"], last)
                self.assertEqual(value["attainable_within_limit"], possible)

    def test_mismatch_and_shared_stale_pins(self):
        for name in ("compiler", "library", "comparison"):
            bad = copy.deepcopy(self.comparison)
            bad["tools"][name] = cost.digest(b"wrong")
            with self.assertRaises(ValueError):
                cost.audit(self.session, bad)
        for key in ("drivers", "batch", "review"):
            session, comparison = copy.deepcopy((self.session, self.comparison))
            for tools in (session["tools"], comparison["tools"]):
                pins = tools["engine"]["engine"] if key == "review" else tools
                pins[key][next(iter(pins[key]))] = cost.digest(b"stale")
            with self.assertRaisesRegex(ValueError, "source pins"):
                cost.audit(session, comparison)
        self.comparison["tools"]["cli"] = self.session["tools"]["compiler"]
        with self.assertRaisesRegex(ValueError, "independent"):
            cost.audit(self.session, self.comparison)

    def test_missing_or_changed_work(self):
        for name in self.session["cases"]:
            for section, key in [
                ("setup", "worker_starts"),
                ("setup", "proofs"),
                ("acceleration", "worker_trace"),
                ("setup_cache", "worker_graph"),
                ("acceleration", "compared_bytes"),
            ]:
                bad = copy.deepcopy(self.session)
                bad["cases"][name]["counts"]["fast"][section][key] -= 1
                with self.assertRaises(ValueError):
                    cost.audit(bad, self.comparison)
            for change in (
                lambda rows: rows.pop(),
                lambda rows: rows.reverse(),
                lambda rows: rows[2].update(status=True),
                lambda rows: rows[0].update(output=cost.digest(b"wrong")),
            ):
                bad = copy.deepcopy(self.comparison)
                change(bad["cases"][name]["requests"])
                with self.assertRaisesRegex(ValueError, "CLI work"):
                    cost.audit(self.session, bad)

    def test_same_producer_binds_every_report_position(self):
        # Simulate the archived checkout even after local source changes.
        tools = self.prior["tools"]
        self.session["tools"] = copy.deepcopy(tools)
        self.comparison["tools"].update(copy.deepcopy(tools))
        with patch.object(
            cost, "checkout_tools", side_effect=lambda _: copy.deepcopy(tools)
        ):
            cost.audit(self.session, self.comparison)
            first, second = self.session["cases"]["distinct"]["reports"][:2]
            swap = {first: second, second: first}
            for case in self.session["cases"].values():
                # Preserve all repeated-source equivalences and distinct counts.
                case["reports"] = [swap.get(value, value) for value in case["reports"]]
            with self.assertRaisesRegex(ValueError, "archived report digest drift"):
                cost.audit(self.session, self.comparison)
            self.session["cases"] = copy.deepcopy(self.prior["cases"])
            self.session["cases"]["distinct"]["reports"][-1] = cost.digest(b"changed")
            with self.assertRaisesRegex(ValueError, "archived report digest drift"):
                cost.audit(self.session, self.comparison)

            # A different worker changes the identities inside every cold reply.
            for capture in (self.session, self.comparison):
                capture["tools"]["compiler"] = cost.digest(b"rebuilt worker")
            for case in self.session["cases"].values():
                case["reports"] = [cost.digest(v.encode()) for v in case["reports"]]
            cost.audit(self.session, self.comparison)

    def test_incomplete_or_inconsistent_samples(self):
        for change in (
            lambda case: case["timings"]["baseline"].pop(),
            lambda case: case["timings"]["fast"][0].update(total_ns=1),
            lambda case: case["timings"]["vera"][1].update(elapsed_ns=True),
            lambda case: case["medians"]["vera"].update(total_ns=100),
            lambda case: case["reports"].reverse(),
            lambda case: case["sources"]["semaprax"].reverse(),
            lambda case: case["order"].pop(),
            lambda case: case["verified"].clear(),
        ):
            bad = copy.deepcopy(self.session)
            change(bad["cases"]["repeated"])
            with self.assertRaises(ValueError):
                cost.audit(bad, self.comparison)
        self.session["rotation"].reverse()
        with self.assertRaisesRegex(ValueError, "rotation"):
            cost.audit(self.session, self.comparison)

    def test_historical_and_wire_drift(self):
        self.prior["cases"]["repeated"]["medians"]["fast"]["total_ns"] += 1
        with self.assertRaisesRegex(ValueError, "historical"):
            cost.audit(self.session, self.comparison, self.prior)
        path = cost.HERE / "resident-session.json"
        with self.assertRaisesRegex(ValueError, "reference"):
            cost.read(path, cost.COMPARISON)
        with patch(
            "pathlib.Path.open", unittest.mock.mock_open(read_data=b'{"a":1,"a":2}\n')
        ):
            with self.assertRaisesRegex(ValueError, "noncanonical"):
                cost.read(path)


if __name__ == "__main__":
    unittest.main()
