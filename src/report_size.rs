//! Byte counts for canonical reports with a decimal `used_bytes` field.

pub(crate) const fn decimal_digits(value: usize) -> usize {
    decimal_digits_u64(value as u64)
}

pub(crate) const fn decimal_digits_u64(value: u64) -> usize {
    match value.checked_ilog10() {
        Some(exponent) => exponent as usize + 1,
        None => 1,
    }
}

/// Count all bytes including the value of `used_bytes`. Start at one digit
/// to choose the smaller answer when two lengths are self-consistent.
pub(crate) fn with_used_bytes(fixed: usize) -> usize {
    let mut total = fixed.saturating_add(1);
    loop {
        let next = fixed.saturating_add(decimal_digits(total));
        if next == total {
            return total;
        }
        total = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_boundaries_match_rendered_numbers() {
        let mut power = 1usize;
        loop {
            for value in [power - 1, power, power + 1, usize::MAX] {
                assert_eq!(decimal_digits(value), value.to_string().len());
            }
            let Some(next) = power.checked_mul(10) else {
                break;
            };
            power = next;
        }
    }

    #[test]
    fn use_the_first_stable_length_across_digit_transitions() {
        for fixed in 0..=10_000 {
            let expected = (1..=5)
                .map(|width| fixed + width)
                .find(|total| fixed + total.to_string().len() == *total)
                .unwrap();
            assert_eq!(with_used_bytes(fixed), expected);
        }
        assert_eq!(with_used_bytes(usize::MAX - 1), usize::MAX);
        assert_eq!(with_used_bytes(usize::MAX), usize::MAX);
    }
}
