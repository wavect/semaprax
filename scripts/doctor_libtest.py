"""Verify one named provisioned suite from libtest's captured-output format."""

import re
from collections import Counter


_RUNNING = re.compile(r"running (\d+) tests?")
_RECORD = re.compile(r"test (?P<name>\S+)(?: - should panic)? \.\.\. (?P<verdict>\S.*?)\s*")
_SUMMARY = re.compile(
    r"test result: (?P<verdict>\S+)\. (?P<passed>\d+) passed; "
    r"(?P<failed>\d+) failed; (?P<ignored>\d+) ignored; "
    r"(?P<measured>\d+) measured; (?P<filtered>\d+) filtered out"
    r"(?:; finished in [0-9]+(?:\.[0-9]+)?s)?\s*"
)
_CAPTURE_SECTIONS = {"successes:": "ok", "failures:": "FAILED"}
_FOOTER_NAME = re.compile(r"    (\S+)")


def libtest_failures(expected, stdout, exit_code):
    """Require the exact inventory to pass in one complete harness run."""
    expected = tuple(expected)
    reasons = []
    if exit_code != 0:
        reasons.append(f"test harness exited {exit_code}")
    if not expected or len(set(expected)) != len(expected):
        reasons.append("expected test inventory must be nonempty and unique")

    running = []
    records = []
    summaries = []
    phase = "before"
    footer = None
    names = []
    for line in stdout.splitlines():
        summary = _SUMMARY.fullmatch(line)
        if phase == "output":
            # Captured test text can contain record-looking lines. The final
            # section header lists the named outcomes before the summary.
            if line in _CAPTURE_SECTIONS:
                footer = _CAPTURE_SECTIONS[line]
                names.clear()
            elif footer is not None and line.strip():
                name = _FOOTER_NAME.fullmatch(line)
                if name:
                    names.append(name[1])
                elif summary and Counter(names) == Counter(
                    name for name, verdict in records if verdict == footer
                ):
                    summaries.append(summary)
                    phase = "after"
                else:
                    footer = None
            continue
        run = _RUNNING.fullmatch(line)
        record = _RECORD.fullmatch(line)
        if run:
            running.append(int(run[1]))
            if phase == "before":
                phase = "records"
        elif record:
            if phase != "records":
                reasons.append(f"test {record['name']} reported outside the harness run")
            records.append((record["name"], record["verdict"]))
        elif summary:
            if phase == "before":
                reasons.append("test harness summary appeared before the run")
            summaries.append(summary)
            phase = "after"
        elif phase == "records" and line in _CAPTURE_SECTIONS:
            phase = "output"
            footer = _CAPTURE_SECTIONS[line]

    if running != [len(expected)]:
        reasons.append(f"expected one libtest run of {len(expected)} test(s); saw {running}")
    if not summaries:
        reasons.append("test harness printed no `test result:` summary; the selection did not run")
    elif len(summaries) != 1:
        reasons.append(f"expected one libtest summary; saw {len(summaries)}")
    for summary in summaries:
        if summary["verdict"] != "ok":
            reasons.append(f"test harness verdict is {summary['verdict']!r}, not 'ok'")
        if int(summary["failed"]):
            reasons.append(f"{summary['failed']} test(s) failed")
        if int(summary["ignored"]):
            reasons.append(
                f"{summary['ignored']} test(s) were ignored rather than run; "
                "a skip is not a passing confinement result"
            )
        if int(summary["measured"]):
            reasons.append(f"{summary['measured']} benchmark(s) ran outside the selection")

    passed = sum(int(summary["passed"]) for summary in summaries)
    if passed != len(expected):
        reasons.append(
            f"{passed} test(s) passed, expected exactly {len(expected)}; "
            "a narrowed or unmatched selection is not a passing result"
        )

    ok = Counter(name for name, verdict in records if verdict == "ok")
    for name, verdict in records:
        if verdict != "ok":
            reasons.append(f"test {name} reported {verdict!r}, not 'ok'")
    for name in expected:
        if not ok[name]:
            reasons.append(f"expected test {name} did not report ok")
    for name in sorted(ok.keys() - set(expected)):
        reasons.append(f"unexpected test {name} ran outside the selection")
    if any(count > 1 for count in ok.values()):
        reasons.append("a test name reported ok more than once")
    return reasons
