"""Shared fixture loading for the Rattle lane tests."""
from __future__ import annotations

import copy
import pathlib
import sys

SUITE = pathlib.Path(__file__).resolve().parents[2]
if str(SUITE) not in sys.path:
    sys.path.insert(0, str(SUITE))

from rattle.common import load  # noqa: E402

FIXTURES = SUITE / "rattle" / "fixtures"


def fixture(name: str) -> tuple[dict, str]:
    doc, digest = load(FIXTURES / name)
    return copy.deepcopy(doc), digest
