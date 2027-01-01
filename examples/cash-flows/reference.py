#!/usr/bin/env python3
"""Independent decimal oracle for the examples; no SEMAPRAX runtime required."""
from decimal import Decimal, localcontext

D = Decimal


def npv(cash, rate):
    return sum((amount / (1 + rate) ** period for period, amount in enumerate(cash)), D(0))


def factor(rate, periods):
    return 1 / sum((1 / (1 + rate) ** period for period in range(1, periods + 1)), D(0))


def bracket(cash, lo, hi, budget):
    left, right = npv(cash, lo), npv(cash, hi)
    if all(amount == 0 for amount in cash):
        return 2, lo, hi
    if left == 0:
        return 0, lo, lo
    if right == 0:
        return 0, hi, hi
    if left * right > 0:
        return 3, lo, hi
    for _ in range(budget):
        mid = (lo + hi) / 2
        value = npv(cash, mid)
        if value == 0:
            return 0, mid, mid
        if hi - lo <= D('1e-10'):
            return 0, lo, hi
        if left * value > 0:
            lo, left = mid, value
        else:
            hi = mid
    return (0 if hi - lo <= D('1e-10') else 4), lo, hi


if __name__ == '__main__':
    with localcontext() as ctx:
        ctx.prec = 80
        one = list(map(D, ('-100', '110')))
        two = list(map(D, ('-100', '230', '-132')))
        assert npv(list(map(D, ('-100', '40', '60'))), D('0')) == 0
        assert npv(list(map(D, ('-100', '40', '60'))), D('-.5')) == 220
        assert npv(list(map(D, ('-100', '40', '60'))), D('-.99')) == 603900
        assert factor(D('0'), 2) == D('0.5')
        assert D('0.5') < factor(D('1e-12'), 2) < D('0.500000000001')
        assert npv(list(map(D, (-10, 2, 4, 6, 8))), D(1)) == D('-6.75')
        for cash, lo, hi, expected in ((one, '0', '.3', '.1'), (two, '.05', '.15', '.1'), (two, '.15', '.25', '.2')):
            status, a, b = bracket(cash, D(lo), D(hi), 40)
            assert status == 0 and a <= D(expected) <= b
        assert bracket([D(1)] * 3, D(0), D(1), 40)[0] == 3
        assert bracket([D(0)] * 3, D(0), D(1), 40)[0] == 2
        assert bracket(one, D(0), D('.3'), 1)[0] == 4
        print('decimal reference cases passed')
