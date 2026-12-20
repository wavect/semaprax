"""Check conversation totals against the explicit transfer accounting."""

import unittest
import conversation_trial as trial


class ConversationTests(unittest.TestCase):
    def test_components_and_replay_are_counted(self):
        report = trial.run()
        for unit in ("bytes", *trial.study.m.k.PINNED_TOKENIZERS):
            rows = report["cases"].values()
            for request in ("single", "multi"):
                for response in ("compact", "packed"):
                    total = report["totals"][unit][request + "_" + response]
                    live = sum(
                        row["baseline"][unit] + row[request][unit] + row[response][unit]
                        for row in rows
                    )
                    replay = sum(
                        row["baseline"][unit]
                        + row[request][unit]
                        + row["full"][unit]
                        + row[response][unit]
                        for row in rows
                    )
                    setup = (
                        report["schema_cost"]["multi"][unit]
                        if request == "multi"
                        else 0
                    ) + (
                        report["schema_cost"]["packed"][unit]
                        if response == "packed"
                        else 0
                    )
                    local = sum(
                        row["baseline"][unit]
                        + row[request][unit]
                        + row["reference"][unit]
                        + row[response][unit]
                        for row in rows
                    )
                    self.assertLess(local, replay)
                    self.assertEqual(total["local_replay_only"], local)
                    self.assertEqual(
                        total["local_cold_with_replay"],
                        setup + report["schema_cost"]["local"][unit] + live + local,
                    )
                    for key in ("", "local_"):
                        threshold = total[key + "first_cheaper_batch"]
                        per_batch = key + "additional_batch_with_replay"
                        gain = (
                            report["totals"][unit]["single_compact"][per_batch]
                            - total[per_batch]
                        )
                        if threshold is None:
                            self.assertLessEqual(gain, 0)
                        else:
                            self.assertGreater(threshold * gain, setup)
                            self.assertLessEqual((threshold - 1) * gain, setup)
                    self.assertEqual(total["setup"], setup)
                    self.assertEqual(total["live_only"], live)
                    self.assertEqual(total["replay_only"], replay)
                    self.assertEqual(
                        total["cold_with_replay"], total["setup"] + live + replay
                    )
                    self.assertEqual(
                        total["additional_batch_with_replay"], live + replay
                    )
            selected = report["totals"][unit]["multi_packed"]
            for prefix in ("", "local_"):
                total = selected[prefix + "reference_first_batch"]
                self.assertEqual(
                    total,
                    selected[prefix + "additional_batch_with_replay"]
                    + report["schema_cost"]["reference"][unit],
                )
                self.assertLess(total, selected[prefix + "cold_with_replay"])
                self.assertLess(
                    total,
                    report["totals"][unit]["single_compact"][
                        prefix + "additional_batch_with_replay"
                    ],
                )
                self.assertEqual(selected[prefix + "reference_first_cheaper_batch"], 1)
        case = report["separated_request_only"]
        self.assertLess(case["multi"]["bytes"], case["single"]["bytes"])
