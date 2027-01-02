"""Independent executable reference for the documented examples; Python 3."""
import math

LIMIT = 4096


def apply(base, indices, values, operation):
    if len(base) > LIMIT or len(indices) > LIMIT or len(indices) != len(values):
        return 1, []
    if any(i < 0 or i >= len(base) for i in indices):
        return 2, []
    if operation == "add" and not all(math.isfinite(x) for x in (*base, *values)):
        return 3, []
    output = list(base)
    for i, value in zip(indices, values):
        if operation == "replace":
            output[i] = value
        elif operation == "add":
            output[i] += value
            if not math.isfinite(output[i]):
                return 3, []
        else:
            output[i] = operation(output[i], value)
    return 0, output


def tests():
    base, indices, values = [10, 20, 30], [2, 0, 2], [3, 4, 5]
    assert apply(base, indices, values, "replace") == (0, [4, 20, 5])
    assert apply(base, indices, values, lambda a, b: a * 10 + b) == (0, [104, 20, 3035])
    assert apply([10., 20., 30.], indices, [3., 4., 5.], "add") == (0, [14., 20., 38.])
    assert apply([7, 9], [], [], "replace") == (0, [7, 9])
    assert apply([10], [0, 1], [0, 0], lambda a, b: a // b) == (2, [])
    assert apply([1], [4], [], "replace") == (1, [])
    large = float.fromhex("0x1p+1023")
    assert apply([large], [0], [large], "add") == (3, [])
    assert base == [10, 20, 30]


if __name__ == "__main__":
    tests()
    print("reference cases passed")
