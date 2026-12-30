//! Coefficients for a bounded countdown affine fold.

pub(super) fn coefficients(count: u64, multiplier: u64, modulus: u64) -> (u64, u64) {
    // (a,b,c,k) represents x' = a*x + b*t + c (mod m), t' = t-k.
    // Widen before multiplication; m <= 2^32 and k <= 2^24.
    fn compose(
        after: (u128, u128, u128, u128),
        before: (u128, u128, u128, u128),
        m: u128,
    ) -> (u128, u128, u128, u128) {
        let (a, b, c, k) = after;
        let (d, e, f, j) = before;
        (
            a * d % m,
            (a * e + b) % m,
            (a * f + c + b * ((m - j % m) % m)) % m,
            k + j,
        )
    }

    let m = u128::from(modulus);
    let mut result = (1 % m, 0, 0, 0);
    let mut power = (u128::from(multiplier) % m, 1 % m, (m - 1) % m, 1);
    let mut remaining = count;
    while remaining != 0 {
        if remaining & 1 != 0 {
            result = compose(power, result, m);
        }
        remaining /= 2;
        if remaining != 0 {
            power = compose(power, power, m);
        }
    }
    let (a, b, c, _) = result;
    (a as u64, ((b * u128::from(count) + c) % m) as u64)
}

#[test]
fn matches_individual_steps_at_residue_and_count_boundaries() {
    for modulus in [1u64, 2, 7, 24, 65537, (1 << 32) - 1, 1 << 32] {
        for multiplier in [0, 1, 2, 31, 1 << 31] {
            for count in [0, 1, 2, 3, 7, 16, 29, 128, 257] {
                let (scale, offset) = coefficients(count, multiplier, modulus);
                assert!(scale < modulus && offset < modulus);
                for seed in [0, modulus / 2, modulus - 1] {
                    let mut expected = seed;
                    for n in (0..count).rev() {
                        expected = (expected * multiplier + n) % modulus;
                    }
                    assert_eq!(
                        (scale * seed + offset) % modulus,
                        expected,
                        "count={count} multiplier={multiplier} modulus={modulus} seed={seed}"
                    );
                }
            }
        }
    }
    // With multiplier one, only the triangular offset remains.
    let count = 1u64 << 24;
    assert_eq!(
        coefficients(count, 1, 97),
        (1, (count * (count - 1) / 2) % 97)
    );
}
