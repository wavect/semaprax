"""Independent JSON grammar and binary64 controls for the checked consumer."""

import json
import math


def column(text):
    values = json.loads(text, parse_int=float)
    if type(values) is not list or any(type(x) is not float or not math.isfinite(x) for x in values):
        raise ValueError("expected finite numbers")
    return values


def main():
    assert column("[0,41,999999999999999,1000000000000000]") == [0, 41, 10**15 - 1, 10**15]
    assert column("[]") == []
    assert column(" [1.5, -2, 3e4] ") == [1.5, -2.0, 30000.0]
    big, zero, tiny, under = column("[9007199254740993,-0,5e-324,1e-500]")
    assert big == 2**53 and zero == 0 and math.copysign(1, zero) < 0
    assert tiny == math.ulp(0.0) and under == 0.0
    for invalid in ("[0,1e309]", "[0,1e+]", "[01]", "[1.]", "[0,π]", "[[1]]",
                    "[null]", "[1,]", "[2]x", "[1"):
        try:
            column(invalid)
        except ValueError:
            continue
        raise AssertionError(invalid)
    print("JSON reference cases passed")


if __name__ == "__main__":
    main()
