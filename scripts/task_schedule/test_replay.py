"""Contract examples for the task-schedule trace replayer."""

import copy
import unittest

from replay import replay


# Each row records sequence, kind, slot, ready, pending, succeeded, active,
# and failure limit immediately before the event.
SUCCESS = [
    [0, "open", -1, 1, 3, 0, 0, 2],
    [1, "dispatch", 0, 1, 3, 0, 0, 2],
    [2, "success", 0, 0, 2, 0, 1, 2],
    [3, "dispatch", 1, 2, 2, 1, 0, 2],
    [4, "drain", -1, 0, 0, 1, 1, 2],
    [5, "success", 1, 0, 0, 1, 1, 2],
    [6, "join", -1, 0, 0, 3, 0, 2],
    [7, "cleanup", 1, 0, 0, 3, 0, 2],
    [8, "cleanup", 0, 0, 0, 3, 0, 2],
    [9, "close", -1, 0, 0, 3, 0, 2],
]

# Both workers have started when the later-indexed task fails first. The
# dependent third task is cancelled, then the earlier failure wins.
COMPETING = [
    [0, "open", -1, 3, 7, 0, 0, 3],
    [1, "dispatch", 0, 3, 7, 0, 0, 3],
    [2, "dispatch", 1, 2, 6, 0, 1, 3],
    [3, "failure", 1, 0, 4, 0, 2, 3],
    [4, "cancel", 1, 0, 4, 0, 1, 1],
    [5, "drain", -1, 0, 0, 0, 1, 1],
    [6, "failure", 0, 0, 0, 0, 1, 1],
    [7, "cancel", 0, 0, 0, 0, 0, 0],
    [8, "join", -1, 0, 0, 0, 0, 0],
    [9, "cleanup", 0, 0, 0, 0, 0, 0],
    [10, "cleanup", 1, 0, 0, 0, 0, 0],
    [11, "close", -1, 0, 0, 0, 0, 0],
]


class ReplayTests(unittest.TestCase):
    def test_dependency_success_and_drain_before_last_settlement(self):
        self.assertEqual(replay([0, 1], 1, copy.deepcopy(SUCCESS)), {
            "first_failure": 2,
            "started": [0, 1],
            "settled": [0, 1],
            "cleanup": [1, 0],
            "peak_active": 1,
        })

    def test_competing_failures_cancel_dependent_and_choose_earliest(self):
        self.assertEqual(replay([0, 0, 3], 2, copy.deepcopy(COMPETING)), {
            "first_failure": 0,
            "started": [0, 1],
            "settled": [1, 0],
            "cleanup": [0, 1],
            "peak_active": 2,
        })

    def test_truncated_traces_fail_closed(self):
        for end in (0, 1, 4, 6, 9):
            with self.subTest(end=end), self.assertRaises(ValueError):
                replay([0, 1], 1, copy.deepcopy(SUCCESS[:end]))

    def test_sequence_and_event_order_are_checked(self):
        cases = []
        rows = copy.deepcopy(SUCCESS)
        rows[3][0] = 4
        cases.append(rows)
        rows = copy.deepcopy(SUCCESS)
        rows[6], rows[7] = rows[7], rows[6]
        rows[6][0], rows[7][0] = 6, 7
        cases.append(rows)
        rows = copy.deepcopy(SUCCESS)
        rows[4], rows[5] = rows[5], rows[4]
        rows[4][0], rows[5][0] = 4, 5
        cases.append(rows)
        for rows in cases:
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                replay([0, 1], 1, rows)

    def test_forged_pre_event_state_is_rejected(self):
        for column, value in ((3, 0), (4, 0), (5, 1), (6, 1), (7, 1)):
            rows = copy.deepcopy(SUCCESS)
            rows[1][column] = value
            with self.subTest(column=column), self.assertRaises(ValueError):
                replay([0, 1], 1, rows)

    def test_forged_failure_or_cancellation_is_rejected(self):
        for index, kind, slot in ((2, "failure", 1), (4, "cancel", 0),
                                  (6, "success", 1)):
            rows = copy.deepcopy(COMPETING)
            rows[index][1:3] = [kind, slot]
            with self.subTest(index=index), self.assertRaises(ValueError):
                replay([0, 0, 3], 2, rows)

    def test_duplicate_or_out_of_order_cleanup_is_rejected(self):
        for slots in ((1, 1), (0, 1)):
            rows = copy.deepcopy(SUCCESS)
            rows[7][2], rows[8][2] = slots
            with self.subTest(slots=slots), self.assertRaises(ValueError):
                replay([0, 1], 1, rows)

    def test_invalid_input_shapes_and_values(self):
        cases = [
            ([0, 1], 0, SUCCESS),
            ([0, -1], 1, SUCCESS),
            ([0, 1 << 32], 1, SUCCESS),
            ([0, 1], 1, [[0, "open"]]),
            ([0, 1], 1, [[0, "open", -1, -1, 3, 0, 0, 2]]),
        ]
        for dependencies, workers, rows in cases:
            with self.subTest(dependencies=dependencies, workers=workers, rows=rows):
                with self.assertRaises(ValueError):
                    replay(dependencies, workers, copy.deepcopy(rows))


if __name__ == "__main__":
    unittest.main()
