"""Repeated checks of one structured task identifier."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe  # noqa: E402

SCHEMA = rb'{"type":"string","pattern":"(?i)^(?:task|job)-[[:digit:]]{3,5}$"}'
CASES = [
    ("upper", SCHEMA, b'"JOB-123"', True),
    ("escaped", SCHEMA, rb'"task-\u00301234"', True),
    ("short", SCHEMA, b'"job-11"', False),
    ("prefix", SCHEMA, b'"xjob-000"', False),
    ("long", SCHEMA, b'"task-123456"', False),
]
EXPECTED = [
    "valid",
    "valid",
    "invalid:=pattern",
    "invalid:=pattern",
    "invalid:=pattern",
]


if __name__ == "__main__":
    sys.exit(
        probe.main(
            CASES, EXPECTED, lambda source, count: probe.source(source, count, CASES)
        )
    )
