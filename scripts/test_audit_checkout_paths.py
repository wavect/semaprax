import unittest
from unittest.mock import patch

from audit_checkout_paths import Refusal, audit


def data(*paths):
    return b"".join(path.encode("utf-8") + b"\0" for path in paths)


class CheckoutPaths(unittest.TestCase):
    def test_clean_and_order(self):
        self.assertEqual(audit(data("src/main.rs", "docs/guide.md"))["findings"], [])
        self.assertEqual(audit(data("a/One", "A/two")), audit(data("A/two", "a/One")))

    def test_windows_hazards(self):
        result = audit(data("CON.txt", "dir/Lpt¹.log", "bad?.rs", "ends./x", "tab\tfile"))
        self.assertEqual([x["kind"] for x in result["findings"]].count("reserved_device_name"), 2)
        self.assertEqual([x["kind"] for x in result["findings"]].count("forbidden_character"), 2)
        self.assertIn("trailing_dot_or_space", [x["kind"] for x in result["findings"]])

    def test_file_and_directory_collisions(self):
        for paths in [("dir/A", "DIR/a"), ("dir", "DIR/child"), ("Case/a", "case/b")]:
            with self.subTest(paths=paths):
                self.assertIn(
                    "case_or_type_collision", [x["kind"] for x in audit(data(*paths))["findings"]]
                )
        self.assertEqual(audit(data("dir/a", "dir/b"))["findings"], [])

    def test_resource_limits_and_deduplication(self):
        for limit, value, raw in [
            ("MAX_PATHS", 1, data("a", "b")),
            ("MAX_PATH_BYTES", 2, data("abc")),
            ("MAX_DEPTH", 1, data("a/b")),
            ("MAX_PREFIX_BYTES", 2, data("abc")),
            ("MAX_OUTPUT_BYTES", 20, data("a")),
            ("MAX_FINDINGS", 1, data("CON", "PRN")),
        ]:
            with (
                self.subTest(limit=limit),
                patch("audit_checkout_paths." + limit, value),
                self.assertRaises(Refusal),
            ):
                audit(raw)
        findings = audit(data("A/one", "a/two", "a/three"))["findings"]
        self.assertEqual(len([f for f in findings if f["kind"] == "case_or_type_collision"]), 1)
        self.assertEqual(audit(data("CON .txt"))["findings"][0]["kind"], "reserved_device_name")

    def test_bad_streams(self):
        for raw in [b"a", b"a\0a\0", b"\0", b"a/../b\0", b"\xff\0"]:
            with self.subTest(raw=raw), self.assertRaises(Refusal):
                audit(raw)


if __name__ == "__main__":
    unittest.main()
