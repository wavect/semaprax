//! Polynomials with rational coefficients over unknown integers.
//!
//! Every value of a proof is one, so `s + i` and `(i + 1) * i / 2` with
//! `s == i * (i - 1) / 2` are the same polynomial. Each operation gives `None`
//! where a number does not fit `i128` or the result is too large to be useful.
use std::collections::{BTreeMap, BTreeSet};

/// The unknowns that are multiplied, in order; none for the constant.
pub(super) type Mono = Vec<u32>;

const TERMS: usize = 96;
const DEGREE: usize = 6;
/// Residue vectors tried to show that a division is exact.
const RESIDUES: u128 = 4096;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Poly {
    /// No coefficient is zero.
    terms: BTreeMap<Mono, i128>,
    /// Positive, and without a divisor that all coefficients have too.
    den: i128,
}

pub(super) fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Poly {
    fn new(mut terms: BTreeMap<Mono, i128>, den: i128) -> Option<Self> {
        terms.retain(|_, number| *number != 0);
        if terms.len() > TERMS || terms.keys().any(|mono| mono.len() > DEGREE) || den <= 0 {
            return None;
        }
        let common = terms.values().fold(den.unsigned_abs(), |g, number| {
            gcd(g, number.unsigned_abs())
        });
        let common = i128::try_from(common).ok()?;
        for number in terms.values_mut() {
            *number /= common;
        }
        Some(Self {
            terms,
            den: den / common,
        })
    }

    pub(super) fn constant(value: i128) -> Self {
        let mut terms = BTreeMap::new();
        if value != 0 {
            terms.insert(Vec::new(), value);
        }
        Self { terms, den: 1 }
    }

    pub(super) fn unknown(name: u32) -> Self {
        Self {
            terms: BTreeMap::from([(vec![name], 1)]),
            den: 1,
        }
    }

    /// The constant that this is.
    pub(super) fn value(&self) -> Option<i128> {
        match self.terms.len() {
            0 => Some(0),
            1 if self.den == 1 => self.terms.get(&Vec::new()).copied(),
            _ => None,
        }
    }

    /// The numbers of this times its positive denominator: those of the
    /// products of unknowns, and the constant.
    pub(super) fn numbers(&self) -> (BTreeMap<Mono, i128>, i128) {
        let mut terms = self.terms.clone();
        let constant = terms.remove(&Vec::new()).unwrap_or(0);
        (terms, constant)
    }

    pub(super) fn of(mut terms: BTreeMap<Mono, i128>, constant: i128) -> Option<Self> {
        terms.insert(Vec::new(), constant);
        Self::new(terms, 1)
    }

    pub(super) fn add(&self, other: &Self) -> Option<Self> {
        let common = i128::try_from(gcd(self.den.unsigned_abs(), other.den.unsigned_abs())).ok()?;
        let (of_self, of_other) = (other.den / common, self.den / common);
        let mut terms = BTreeMap::new();
        for (mono, number) in &self.terms {
            terms.insert(mono.clone(), number.checked_mul(of_self)?);
        }
        for (mono, number) in &other.terms {
            let sum = terms.entry(mono.clone()).or_insert(0i128);
            *sum = sum.checked_add(number.checked_mul(of_other)?)?;
        }
        Self::new(terms, self.den.checked_mul(of_self)?)
    }

    /// This times `number / den`.
    pub(super) fn scale(&self, number: i128, den: i128) -> Option<Self> {
        let sign = den.signum();
        let mut terms = BTreeMap::new();
        for (mono, known) in &self.terms {
            let known = known.checked_mul(number)?.checked_mul(sign)?;
            terms.insert(mono.clone(), known);
        }
        Self::new(terms, self.den.checked_mul(den.checked_abs()?)?)
    }

    pub(super) fn sub(&self, other: &Self) -> Option<Self> {
        self.add(&other.scale(-1, 1)?)
    }

    pub(super) fn plus(&self, value: i128) -> Option<Self> {
        self.add(&Self::constant(value))
    }

    pub(super) fn mul(&self, other: &Self) -> Option<Self> {
        let mut terms = BTreeMap::new();
        for (left, a) in &self.terms {
            for (right, b) in &other.terms {
                let mut mono: Mono = left.iter().chain(right).copied().collect();
                mono.sort_unstable();
                let sum = terms.entry(mono).or_insert(0i128);
                *sum = sum.checked_add(a.checked_mul(*b)?)?;
            }
        }
        Self::new(terms, self.den.checked_mul(other.den)?)
    }

    /// This with `by` in place of the unknown `name`.
    pub(super) fn substitute(&self, name: u32, by: &Self) -> Option<Self> {
        let mut found = Self::constant(0);
        for (mono, number) in &self.terms {
            let rest: Mono = mono.iter().copied().filter(|at| *at != name).collect();
            let times = mono.len() - rest.len();
            let mut term = Self::new(BTreeMap::from([(rest, *number)]), self.den)?;
            for _ in 0..times {
                term = term.mul(by)?;
            }
            found = found.add(&term)?;
        }
        Some(found)
    }

    /// This divided by `by`, when no remainder is left whatever the unknowns
    /// are. A polynomial has the same remainder for unknowns with the same
    /// remainders, so those are tried.
    pub(super) fn exactly_divided(&self, by: i128) -> Option<Self> {
        let modulus = self.den.checked_mul(by.checked_abs()?)?;
        if modulus == 0 {
            return None;
        }
        if self.terms.values().any(|number| number % modulus != 0) {
            let names: BTreeSet<u32> = self.terms.keys().flatten().copied().collect();
            let names: Vec<u32> = names.into_iter().collect();
            let exponent = u32::try_from(names.len()).ok()?;
            let count = modulus.unsigned_abs().checked_pow(exponent)?;
            if count > RESIDUES {
                return None;
            }
            for mut at in 0..count {
                let mut values = BTreeMap::new();
                for name in &names {
                    // Both are below `RESIDUES`, or `count` is 1.
                    values.insert(*name, (at % modulus.unsigned_abs()) as i128);
                    at /= modulus.unsigned_abs();
                }
                let mut sum = 0i128;
                for (mono, number) in &self.terms {
                    let mut term = number % modulus;
                    for name in mono {
                        term = term.checked_mul(values[name])? % modulus;
                    }
                    sum = sum.checked_add(term)? % modulus;
                }
                if sum != 0 {
                    return None;
                }
            }
        }
        self.scale(1, by)
    }
}

#[cfg(test)]
mod tests {
    use super::Poly;

    #[test]
    fn half_a_product_of_neighbours_is_exact() {
        let i = Poly::unknown(0);
        let next = i.plus(1).unwrap();
        let half = |a: &Poly, b: &Poly| a.mul(b).unwrap().exactly_divided(2);
        let before = half(&i, &i.plus(-1).unwrap()).unwrap();
        assert_eq!(half(&next, &i), before.add(&i));
        assert_eq!(i.exactly_divided(2), None);
        assert_eq!(
            before.substitute(0, &Poly::constant(5)).unwrap().value(),
            Some(10)
        );
        assert_eq!(
            Poly::constant(-7).exactly_divided(7).unwrap().value(),
            Some(-1)
        );
    }
}
