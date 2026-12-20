"""Oracles, generated-driver equivalence and failure classification."""

from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import matched_drivers as matched  # noqa: E402
import collection_pairs as pairs  # noqa: E402
from collections_spx.check import validate_constructors  # noqa: E402
from measure_drivers import equivalent  # noqa: E402


class CollectionPairs(unittest.TestCase):
    def test_driver_only_changes_the_entry(self):
        old = b"module sample {\n" + pairs.MARKER + b"        return 0\n    }\n}\n"
        source = pairs.kodo_driver(old, "v019", [([-1, 1],), ([],)])
        self.assertTrue(source.startswith(b"module sample {\n" + pairs.MARKER))
        self.assertEqual(source.count(b"print_int(list_length("), 2)
        self.assertIn(b"list_push(items_0_0, 0 - 1)", source)
        self.assertIn(b"bubble_sort(items_1_0)", source)
        for arg in [[1] * 33, [True], ["1"], [1001]]:
            with self.assertRaises(ValueError):
                pairs.kodo_driver(old, "v019", [(arg,)])
        for src in [b"", old + old, old + b"tail"]:
            with self.assertRaises(ValueError):
                pairs.kodo_driver(src, "v019", [([1],)])

    def test_single_observation_requires_an_exact_native_record(self):
        old = b"module sample {\n" + pairs.MARKER + b"        return 0\n    }\n}\n"
        args = ([2, 1],)
        driver = matched.single_source(old, "v019", args)
        self.assertEqual(driver.count(b"print_int("), 1)
        self.assertIn(b"print_int(list_length(sorted_values))", driver)
        self.assertIn(b"bubble_sort(values)", driver)
        entry = dict(
            source_sha256=matched.sha(b"source"),
            stdout_sha256=matched.sha(b"2\n"),
            binary_sha256=matched.sha(b"binary"),
            build_status=0,
            run_status=0,
        )
        record = dict(
            input=list(args),
            expected=[2, 1, 2],
            semaprax=[2, 1, 2],
            programs=[entry, {}, {}],
        )

        def check(data):
            return matched.validate_vector("v019", args, data, b"source")

        self.assertEqual(check(record), [2])
        for bad in [
            dict(programs=[]),
            dict(input=[[1, 2]]),
            dict(semaprax=[2, 2, 1]),
            *[
                dict(programs=[dict(entry, **change), {}, {}])
                for change in (
                    dict(build_status=1),
                    dict(run_status=False),
                    dict(source_sha256=matched.sha(b"other")),
                    dict(stdout_sha256=matched.sha(b"0")),
                    dict(binary_sha256=""),
                )
            ],
        ]:
            with self.assertRaises(ValueError):
                check(dict(record, **bad))

    def test_shared_duplicate_policy_is_precise(self):
        inputs = ([1, 1, 1], 1)
        self.assertEqual(
            pairs.classify("v018", inputs, [0], [1], [0]), "other_matching_duplicate"
        )
        for task, ko, spx in [
            ("v014", [1], [0]),
            ("v018", [3], [0]),
            ("v018", [-1], [0]),
            ("v018", [1], [1]),
            ("v018", [0, 0], [0]),
        ]:
            with self.assertRaises(ValueError):
                pairs.classify(task, inputs, [0], ko, spx)
        with self.assertRaises(ValueError):
            pairs.classify("v018", ([1, 2], 1), [0], [1], [0])
        with self.assertRaises(ValueError):
            pairs.classify("v019", ([2, 1],), [2, 1, 2], [2, 2, 1], [2, 1, 2])
        self.assertEqual(pairs.oracle("v020", ([], [])), [0])

    def test_execution_must_be_real_and_complete(self):
        base = dict(
            outcome="matched",
            build_status=0,
            run_status=0,
            stdout="0\n",
            stderr="",
            source_sha256="hash",
            binary_sha256="bin",
        )
        for change in [
            dict(outcome="build_failed"),
            dict(run_status=1),
            dict(stderr="x"),
            dict(stdout="0\n1\n"),
            dict(stdout="00\n"),
            dict(stdout="0"),
            dict(stdout=""),
            dict(stdout="-0\n"),
        ]:
            with (
                patch.object(pairs, "native", return_value=dict(base, **change)),
                self.assertRaises(ValueError),
            ):
                pairs.observe(None, "kodo", b"ignored", [0])

    def test_constructor_graph_metadata(self):
        item = {
            "kind": "vec_constructor",
            "element": {"kind": "primitive", "name": "i64"},
            "count": 1,
        }
        doc = {
            "schema": "semaprax.graph.v81",
            "nodes": [{"id": "app.main", "body": [item]}],
        }
        validate_constructors(doc, ([1],))
        for bad in [True, 2, None]:
            item["count"] = bad
            with self.assertRaises(ValueError):
                validate_constructors(doc, ([1],))

    def test_measurement_refuses_algorithm_and_input_drift(self):
        current = (pairs.vectors.HERE / "v011.spx").read_bytes()
        previous = current.replace(
            b"    let values = vec_of<i64>(1, 2, 3, 4, 5);\n",
            b"    let mut values_building = vec_with_capacity<i64>(5usize);\n"
            + b"".join(
                f"    values_building = vec_push<i64>(values_building, {i});\n".encode()
                for i in range(1, 6)
            )
            + b"    let values = values_building;\n",
        )
        equivalent("v011", previous, current)
        for old, new in [
            (previous, current.replace(b"1, 2,", b"2, 1,")),
            (previous, current.replace(b"total = 0", b"total = 1")),
            (previous.replace(b"building, 1", b"building, 0"), current),
        ]:
            with self.assertRaises(ValueError):
                equivalent("v011", old, new)
