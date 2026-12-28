//! Whether facts `polynomial >= 0` over integers contradict each other.
//!
//! Known equalities are substituted, intervals bound every product, and the
//! products that are left are eliminated one after the other as if they were
//! unknowns of their own. Each step follows from the facts, so a contradiction
//! is one; a set without one found may still have none.
use super::poly::{gcd, Mono, Poly};
use std::collections::BTreeMap;

const ROWS: usize = 240;
const EQUALITIES: usize = 32;
const ROUNDS: usize = 4;
/// Facts that are multiplied with each other when nothing else helps.
const FACTORS: usize = 10;
const SMALL: i128 = 1 << 40;

type Terms = BTreeMap<Mono, i128>;
/// `terms + constant >= 0`, the strongest constant for each sum.
type Rows = BTreeMap<Terms, i128>;
type Bounds = BTreeMap<u32, Interval>;

#[derive(Clone, Copy, Default)]
struct Interval {
    low: Option<i128>,
    high: Option<i128>,
}

struct Contradiction;

/// `terms + constant >= 0` in smallest whole numbers. Every product of
/// unknowns is an integer, so the constant is rounded down.
fn put(rows: &mut Rows, mut terms: Terms, constant: i128) -> Result<(), Contradiction> {
    terms.retain(|_, number| *number != 0);
    if terms.is_empty() {
        return if constant < 0 {
            Err(Contradiction)
        } else {
            Ok(())
        };
    }
    let common = terms
        .values()
        .fold(0, |g, number| gcd(g, number.unsigned_abs()));
    let Ok(common) = i128::try_from(common) else {
        return Ok(());
    };
    for number in terms.values_mut() {
        *number /= common;
    }
    let constant = constant.div_euclid(common);
    let known = rows.entry(terms).or_insert(constant);
    *known = constant.min(*known);
    Ok(())
}

/// A fact that cannot be written is left out, which claims less.
fn put_poly(rows: &mut Rows, fact: Option<Poly>) -> Result<(), Contradiction> {
    let Some(fact) = fact else {
        return Ok(());
    };
    let (terms, constant) = fact.numbers();
    put(rows, terms, constant)
}

/// An unknown that two opposite rows fix, with its value.
fn equality(rows: &Rows) -> Result<Option<(u32, Poly)>, Contradiction> {
    for (terms, constant) in rows {
        let opposite: Option<Terms> = terms
            .iter()
            .map(|(mono, number)| Some((mono.clone(), number.checked_neg()?)))
            .collect();
        let Some(other) = opposite.and_then(|terms| rows.get(&terms)) else {
            continue;
        };
        match constant.checked_add(*other) {
            Some(sum) if sum < 0 => return Err(Contradiction),
            Some(0) => {}
            _ => continue,
        }
        for (mono, number) in terms.iter().rev() {
            let [name] = mono[..] else {
                continue;
            };
            let alone = |other: &Mono| other == mono || !other.contains(&name);
            if !terms.keys().all(alone) {
                continue;
            }
            let mut rest = terms.clone();
            rest.remove(mono);
            let value = Poly::of(rest, *constant).and_then(|rest| rest.scale(-1, *number));
            if let Some(value) = value {
                return Ok(Some((name, value)));
            }
        }
    }
    Ok(None)
}

fn times(left: Option<i128>, right: Option<i128>) -> Option<i128> {
    left?.checked_mul(right?)
}

fn power(value: Option<i128>, exponent: u32) -> Option<i128> {
    value?.checked_pow(exponent)
}

/// The values of a product of unknowns.
fn product(mono: &Mono, bounds: &Bounds) -> Interval {
    let mut found = Interval {
        low: Some(1),
        high: Some(1),
    };
    let mut at = 0;
    while at < mono.len() {
        let name = mono[at];
        let exponent = mono[at..].iter().take_while(|next| **next == name).count();
        at += exponent;
        let Interval { low, high } = bounds.get(&name).copied().unwrap_or_default();
        // `DEGREE` bounds the exponent.
        let exponent = exponent as u32;
        let factor = if exponent % 2 == 1 {
            Interval {
                low: power(low, exponent),
                high: power(high, exponent),
            }
        } else if low.is_some_and(|low| low >= 0) {
            Interval {
                low: power(low, exponent),
                high: power(high, exponent),
            }
        } else if high.is_some_and(|high| high <= 0) {
            Interval {
                low: power(high, exponent),
                high: power(low, exponent),
            }
        } else {
            let ends = power(low, exponent).zip(power(high, exponent));
            Interval {
                low: Some(0),
                high: ends.map(|(low, high)| low.max(high)),
            }
        };
        let positive = |side: Interval| side.low.is_some_and(|low| low >= 0);
        let corners = [
            times(found.low, factor.low),
            times(found.low, factor.high),
            times(found.high, factor.low),
            times(found.high, factor.high),
        ];
        found = if let [Some(a), Some(b), Some(c), Some(d)] = corners {
            Interval {
                low: Some(a.min(b).min(c).min(d)),
                high: Some(a.max(b).max(c).max(d)),
            }
        } else if positive(found) && positive(factor) {
            Interval {
                low: times(found.low, factor.low),
                high: None,
            }
        } else {
            Interval::default()
        };
    }
    found
}

/// The most that the sum can be, without the term `skip`.
fn most(terms: &Terms, bounds: &Bounds, skip: Option<&Mono>) -> Option<i128> {
    let mut sum = 0i128;
    for (mono, number) in terms {
        if Some(mono) == skip {
            continue;
        }
        let range = product(mono, bounds);
        let end = if *number > 0 { range.high } else { range.low };
        sum = sum.checked_add(end?.checked_mul(*number)?)?;
    }
    Some(sum)
}

fn bound(rows: &Rows) -> Result<Bounds, Contradiction> {
    let mut bounds = Bounds::new();
    for _ in 0..ROUNDS {
        for (terms, constant) in rows {
            for (mono, number) in terms {
                let [name] = mono[..] else {
                    continue;
                };
                let rest = most(terms, &bounds, Some(mono));
                let Some(rest) = rest.and_then(|rest| rest.checked_add(*constant)) else {
                    continue;
                };
                let known = bounds.entry(name).or_default();
                if *number > 0 {
                    // number * name >= -rest
                    let low = rest.div_euclid(*number).checked_neg();
                    known.low = known.low.max(low);
                } else if let Some(number) = number.checked_neg() {
                    let high = rest.div_euclid(number);
                    known.high = Some(known.high.map_or(high, |known| known.min(high)));
                }
                if known
                    .low
                    .zip(known.high)
                    .is_some_and(|(low, high)| low > high)
                {
                    return Err(Contradiction);
                }
            }
        }
    }
    Ok(bounds)
}

/// Eliminate every product of unknowns in turn.
fn eliminate(mut rows: Rows, work: &mut u64) -> Result<(), Contradiction> {
    loop {
        let mut signs: BTreeMap<&Mono, (usize, usize)> = BTreeMap::new();
        for terms in rows.keys() {
            for (mono, number) in terms {
                let count = signs.entry(mono).or_default();
                if *number > 0 {
                    count.0 += 1;
                } else {
                    count.1 += 1;
                }
            }
        }
        // The fewest new rows for each one that goes.
        let next = signs
            .into_iter()
            .min_by_key(|(_, (above, below))| {
                (above * below + 2 * ROWS) - (above + below).min(2 * ROWS)
            })
            .map(|(mono, _)| mono.clone());
        let Some(next) = next else {
            return Ok(());
        };
        let (mut above, mut below, mut rest) = (Vec::new(), Vec::new(), Rows::new());
        for (terms, constant) in rows {
            match terms.get(&next).copied() {
                None => {
                    rest.insert(terms, constant);
                }
                Some(number) if number > 0 => above.push((terms, constant, number)),
                Some(number) => below.push((terms, constant, number)),
            }
        }
        rows = rest;
        for (upper, k, a) in &above {
            for (lower, l, b) in &below {
                *work = work.saturating_sub(1 + (upper.len() + lower.len()) as u64);
                if *work == 0 {
                    return Ok(());
                }
                let joined = Poly::of(upper.clone(), *k)
                    .and_then(|upper| upper.scale(b.checked_neg()?, 1))
                    .and_then(|upper| upper.add(&Poly::of(lower.clone(), *l)?.scale(*a, 1)?));
                put_poly(&mut rows, joined)?;
            }
        }
        if rows.len() > ROWS {
            return Ok(());
        }
    }
}

fn search(facts: &[&Poly], factors: bool, work: &mut u64) -> Result<(), Contradiction> {
    let mut rows = Rows::new();
    for fact in facts {
        put_poly(&mut rows, Some((*fact).clone()))?;
    }
    for _ in 0..EQUALITIES {
        let Some((name, value)) = equality(&rows)? else {
            break;
        };
        *work = work.saturating_sub(rows.len() as u64);
        let mut next = Rows::new();
        for (terms, constant) in rows {
            let fact = Poly::of(terms, constant).and_then(|fact| fact.substitute(name, &value));
            put_poly(&mut next, fact)?;
        }
        rows = next;
    }
    if factors {
        let small: Vec<Poly> = rows
            .iter()
            .filter(|(terms, constant)| {
                terms.len() <= 3
                    && terms.keys().all(|mono| mono.len() == 1)
                    && (-SMALL..=SMALL).contains(*constant)
            })
            .take(FACTORS)
            .filter_map(|(terms, constant)| Poly::of(terms.clone(), *constant))
            .collect();
        for (at, left) in small.iter().enumerate() {
            for right in &small[at..] {
                put_poly(&mut rows, left.mul(right))?;
            }
        }
    }
    *work = work.saturating_sub((rows.len() * ROUNDS) as u64);
    let bounds = bound(&rows)?;
    for (terms, constant) in &rows {
        let sum = most(terms, &bounds, None).and_then(|sum| sum.checked_add(*constant));
        if sum.is_some_and(|sum| sum < 0) {
            return Err(Contradiction);
        }
    }
    let products: std::collections::BTreeSet<Mono> = rows
        .keys()
        .flat_map(|terms| terms.keys())
        .filter(|mono| mono.len() > 1)
        .cloned()
        .collect();
    for mono in products {
        let Interval { low, high } = product(&mono, &bounds);
        if let Some(low) = low.and_then(i128::checked_neg) {
            put(&mut rows, BTreeMap::from([(mono.clone(), 1)]), low)?;
        }
        if let Some(high) = high {
            put(&mut rows, BTreeMap::from([(mono, -1)]), high)?;
        }
    }
    eliminate(rows, work)
}

/// Whether no integers meet all `facts`.
pub(super) fn contradict(facts: &[Poly], work: &mut u64) -> bool {
    let facts: Vec<&Poly> = facts.iter().collect();
    search(&facts, false, work).is_err()
}

/// Whether `facts` give `goal >= 0`.
pub(super) fn prove(facts: &[Poly], goal: &Poly, work: &mut u64) -> bool {
    // `-goal - 1 >= 0`: a value is an integer.
    let Some(against) = goal.scale(-1, 1).and_then(|goal| goal.plus(-1)) else {
        return false;
    };
    let facts: Vec<&Poly> = facts.iter().chain([&against]).collect();
    search(&facts, false, work).is_err() || search(&facts, true, work).is_err()
}

#[cfg(test)]
mod tests {
    use super::super::poly::Poly;
    use super::{contradict, prove};

    #[test]
    fn a_pass_of_a_sum_follows_and_a_wrong_one_does_not() {
        let [n, i, s] = [0, 1, 2].map(Poly::unknown);
        let sum = |i: &Poly| {
            let product = i.mul(&i.plus(-1).unwrap()).unwrap();
            product.exactly_divided(2).unwrap()
        };
        let mut facts = vec![
            n.clone(),
            n.scale(-1, 1).unwrap().plus(1000).unwrap(),
            i.clone(),
            n.sub(&i).unwrap().plus(-1).unwrap(),
            s.sub(&sum(&i)).unwrap(),
            sum(&i).sub(&s).unwrap(),
        ];
        let work = &mut 1_000_000;
        let after = s.add(&i).unwrap();
        let next = sum(&i.plus(1).unwrap());
        assert!(prove(&facts, &after.sub(&next).unwrap(), work));
        assert!(prove(&facts, &next.sub(&after).unwrap(), work));
        let limit = after.scale(-1, 1).unwrap().plus(500_000).unwrap();
        assert!(prove(&facts, &limit, work));
        assert!(!prove(&facts, &limit.plus(-499_000).unwrap(), work));
        assert!(!prove(
            &facts,
            &after.sub(&next).unwrap().plus(-1).unwrap(),
            work
        ));
        assert!(!contradict(&facts, work));
        facts.push(i.sub(&n).unwrap());
        assert!(contradict(&facts, work));
    }
}
