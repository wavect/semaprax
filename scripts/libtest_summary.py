"""Read the final status and counters printed by Rust's libtest harness."""

import re


_SUMMARY = re.compile(
    r"test result: (?P<result>\S+)\. (?P<passed>[0-9]+) passed; "
    r"(?P<failed>[0-9]+) failed; (?P<ignored>[0-9]+) ignored; "
    r"(?P<measured>[0-9]+) measured; (?P<filtered_out>[0-9]+) filtered out"
    r"(?:; finished in [0-9]+(?:\.[0-9]+)?s)?[ \t\r\n]*"
)


def parse_summary(line):
    match = _SUMMARY.fullmatch(line)
    if match is None:
        return None
    return {"result": match["result"], **{
        field: int(match[field])
        for field in ("passed", "failed", "ignored", "measured", "filtered_out")
    }}


def passed_selection(summary, expected_tests):
    return (summary["result"] == "ok" and summary["passed"] == expected_tests
            and summary["failed"] == summary["ignored"] == summary["measured"] == 0)
