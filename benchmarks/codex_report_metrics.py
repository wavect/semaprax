"""Numeric projections shared by the offline Codex recounts."""

from __future__ import annotations

import math
import statistics
from collections.abc import Callable
from fractions import Fraction
from typing import Any


def _number(value: Any) -> bool:
    return type(value) is int or (type(value) is float and math.isfinite(value))


def report_number(value: Any) -> int | float | None:
    if not _number(value):
        return None
    if type(value) is int:
        # A derived integer can exceed the JSON encoder's decimal digit limit
        # even though its input counts fitted.
        try:
            str(value)
        except ValueError:
            return None
    return value


def duration(value: Any) -> int | float | None:
    number = report_number(value)
    return number if number is not None and number >= 0 else None


def _finite_result(calculate: Callable[[], int | float]) -> int | float | None:
    try:
        value = calculate()
    except OverflowError:
        return None
    return report_number(value)


def _known(values: list[Any]) -> bool:
    return bool(values) and all(_number(value) for value in values)


def known_total(values: list[Any]) -> int | float | None:
    return _finite_result(lambda: sum(values)) if _known(values) else None


def _median(values: list[Any]) -> int | float | None:
    median = _finite_result(lambda: statistics.median(values))
    if median is not None or len(values) % 2:
        return median
    # An even median can overflow its intermediate addition or conversion.
    # mean recovers the midpoint using exact arithmetic when representable.
    middle = len(values) // 2
    return _finite_result(lambda: statistics.mean(sorted(values)[middle - 1:middle + 1]))


def metric_summary(values: list[Any]) -> dict[str, int | float | None] | None:
    if not _known(values):
        return None
    return {
        "total": _finite_result(lambda: sum(values)),
        "mean_per_attempt": _finite_result(lambda: statistics.mean(values)),
        "median_per_attempt": _median(values),
    }


def per_accepted(values: list[Any], total: int | float | None, accepted: int) -> float | None:
    if not accepted:
        return None
    if total is not None:
        average = _finite_result(lambda: total / accepted)
        if average is not None:
            return average
    if not _known(values):
        return None
    # A finite ratio can survive an overflowing total.
    return _finite_result(lambda: float(sum(map(Fraction, values)) / accepted))
