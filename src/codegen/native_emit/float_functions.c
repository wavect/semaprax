static __attribute__((unused)) uint64_t spx_f64_to_bits(double value) {
    union { double value; uint64_t bits; } carrier = { .value = value };
    return carrier.bits;
}

static __attribute__((unused)) double spx_f64_of_bits(uint64_t bits) {
    union { double value; uint64_t bits; } carrier = { .bits = bits };
    return carrier.value;
}

static __attribute__((unused)) double spx_f64_abs(double value) {
    return spx_f64_of_bits(spx_f64_to_bits(value) & UINT64_C(0x7fffffffffffffff));
}

static __attribute__((unused)) double spx_f64_trunc(double value) {
    const uint64_t bits = spx_f64_to_bits(value);
    const unsigned exponent = (unsigned)(bits >> 52) & 0x7ffu;
    if (exponent >= 1075u) return value; /* integral, infinite or NaN */
    if (exponent < 1023u) return spx_f64_of_bits(bits & UINT64_C(0x8000000000000000));
    return spx_f64_of_bits(bits & ~((UINT64_C(1) << (1075u - exponent)) - UINT64_C(1)));
}

static __attribute__((unused)) double spx_f64_floor(double value) {
    const double whole = spx_f64_trunc(value);
    return whole > value ? whole - 1.0 : whole;
}

static __attribute__((unused)) double spx_f64_ceil(double value) {
    const double whole = spx_f64_trunc(value);
    return whole < value ? whole + 1.0 : whole;
}

static __attribute__((unused)) double spx_f64_sqrt(double value) {
#if defined(__SSE2__) && !defined(SPX_F64_SQRT_PORTABLE)
    double root;
    __asm__("sqrtsd %1, %0" : "=x"(root) : "x"(value));
    return root;
#elif defined(__aarch64__) && !defined(SPX_F64_SQRT_PORTABLE)
    double root;
    __asm__("fsqrt %d0, %d1" : "=w"(root) : "w"(value));
    return root;
#else
    const uint64_t bits = spx_f64_to_bits(value);
    uint64_t mantissa = bits & UINT64_C(0x000fffffffffffff);
    int exponent = (int)((bits >> 52) & UINT64_C(0x7ff));
    uint64_t remainder = 0;
    uint64_t root = 0;
    if (value != value || value == 0.0 || bits == UINT64_C(0x7ff0000000000000)) return value;
    if ((bits >> 63) != 0) return spx_f64_of_bits(UINT64_C(0x7ff8000000000000));
    if (exponent == 0) {
        exponent = 1;
        while ((mantissa >> 52) == 0) { mantissa <<= 1; exponent -= 1; }
    } else {
        mantissa |= UINT64_C(1) << 52;
    }
    exponent -= 1023;
    if (exponent % 2 != 0) { mantissa <<= 1; exponent -= 1; }
    /* Integer root of mantissa * 2^54: 53 result bits and one rounding bit.
       That root is never an exact tie, so adding one half rounds correctly. */
    for (int step = 0; step < 54; step += 1) {
        const uint64_t pair = step < 27 ? (mantissa >> (52 - 2 * step)) & UINT64_C(3) : UINT64_C(0);
        const uint64_t trial = (root << 2) | UINT64_C(1);
        remainder = (remainder << 2) | pair;
        root <<= 1;
        if (remainder >= trial) { remainder -= trial; root |= UINT64_C(1); }
    }
    root = (root + UINT64_C(1)) >> 1;
    return spx_f64_of_bits(((uint64_t)(exponent / 2 + 1022) << 52) + root);
#endif
}

