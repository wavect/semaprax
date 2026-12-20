"""Controls for detecting lost, moved, duplicated, and reordered markers."""

import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "formatting_measure", Path(__file__).with_name("measure.py")
)
measure = importlib.util.module_from_spec(spec)
spec.loader.exec_module(measure)


class MarkerControls(unittest.TestCase):
    def test_loss_duplication_order_and_context_mutations_are_detected(self):
        for name, ailang, semaprax in measure.fixtures():
            if name not in ("internal_lf", "internal_crlf"):
                continue
            for source, comment in ((ailang, b"--"), (semaprax, b"//")):
                self.assertTrue(measure.exact_markers(source, source, comment))
                self.assertFalse(
                    measure.exact_markers(
                        source, source.replace(b"MARK_INNER", b"LOST"), comment
                    )
                )
                self.assertFalse(
                    measure.exact_markers(
                        source, source + comment + b" MARK_INNER\n", comment
                    )
                )
                swapped = (
                    source.replace(b"MARK_HEADER", b"TEMPORARY")
                    .replace(b"MARK_DECL", b"MARK_HEADER")
                    .replace(b"TEMPORARY", b"MARK_DECL")
                )
                self.assertFalse(measure.exact_markers(source, swapped, comment))
                moved = source.replace(comment + b" MARK_INNER", b'"MARK_INNER"')
                self.assertFalse(measure.exact_markers(source, moved, comment))
                self.assertFalse(
                    measure.exact_markers(
                        source, source.replace(b"MARK_STRING", b"MARK_MISSING"), comment
                    )
                )

    def test_duplicate_input_and_empty_input_refuse_vacuous_success(self):
        self.assertFalse(
            measure.exact_markers(
                b"// MARK_A\n// MARK_A\n", b"// MARK_A\n// MARK_A\n", b"//"
            )
        )
        self.assertFalse(measure.exact_markers(b"x", b"x", b"//"))

    def test_identical_comment_count_mutations(self):
        _, ailang, semaprax = next(
            row for row in measure.fixtures() if row[0] == "duplicate_comments"
        )
        for source, prefix in ((ailang, b"--"), (semaprax, b"//")):
            self.assertTrue(measure.repeated_comments_exact(source, source, prefix))
            self.assertFalse(
                measure.repeated_comments_exact(
                    source, source.replace(prefix + b" repeated phrase", b"", 1), prefix
                )
            )
            self.assertFalse(
                measure.repeated_comments_exact(
                    source, source + prefix + b" repeated phrase\n", prefix
                )
            )
            moved = source.replace(
                prefix + b" repeated phrase", b'"repeated phrase"', 1
            )
            self.assertFalse(measure.repeated_comments_exact(source, moved, prefix))

    def test_invalid_control_requires_real_failure_and_no_output_or_mutation(self):
        before = {"exit": 1, "valid": False}
        measure.require_control(before, 3, "ailang", True, b"")
        measure.require_control(before, 1, "semaprax", True, b"")
        for state, rc, language, unchanged, out in [
            ({"exit": 1, "valid": None}, 3, "ailang", True, b""),
            ({"exit": 0, "valid": False}, 3, "ailang", True, b""),
            (before, 2, "ailang", True, b""),
            (before, 0, "semaprax", True, b""),
            (before, 3, "ailang", False, b""),
            (before, 3, "ailang", True, b"partial"),
        ]:
            with self.assertRaises(ValueError):
                measure.require_control(state, rc, language, unchanged, out)

    def test_refusal_excerpt_is_bounded_and_explicitly_truncated(self):
        self.assertEqual(
            measure.refusal_excerpt(b"specific reason"),
            {"text": "specific reason", "truncated": False},
        )
        excerpt = measure.refusal_excerpt(b"a" * 513)
        self.assertEqual(excerpt, {"text": "a" * 512, "truncated": True})


if __name__ == "__main__":
    unittest.main()
