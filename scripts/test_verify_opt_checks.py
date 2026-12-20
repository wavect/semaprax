import unittest

from verify_opt_checks import inventory, verify


def fixture(target, names):
    return [
        f"Running tests/{target}.rs (target/debug/deps/{target}-012abc)",
        f"running {len(names)} tests",
        *(f"test {name} ... ok" for name in sorted(names)),
        f"test result: ok. {len(names)} passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.01s",
    ]


class Coverage(unittest.TestCase):
    def test_inventory(self):
        tests = inventory()
        log = [line for target, names in tests.items() for line in fixture(target, names)]
        verify(log, tests)
        with self.assertRaises(ValueError):
            verify(log[:-1], tests)

    def test_bad_runs(self):
        tests = {"bin": {"a", "b"}}
        header, start, a, b, summary = fixture("bin", tests["bin"])
        cases = [
            [],
            fixture("bin", []),
            fixture("bin", ["a"]),
            fixture("other", ["a", "b"]),
            [header, start, a, a, summary],
            [header, start, b, summary],
            [header, start, a, b],
            [header, start, a, b, summary] * 2,
            [header, start, a, b, summary.replace("2 passed", "0 passed")],
            [header, start, a, b, summary.replace("0 ignored", "1 ignored")],
            *(
                [header, start, a, b.replace("ok", status), summary]
                for status in ("ignored", "FAILED")
            ),
        ]
        for log in cases:
            with self.subTest(log=log), self.assertRaises(ValueError):
                verify(log, tests)


if __name__ == "__main__":
    unittest.main()
