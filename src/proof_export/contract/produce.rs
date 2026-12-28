//! The search for a combination (Fourier-Motzkin) and for loop heads. Neither
//! is trusted: what they find is checked by [`super::replay`], here and by every
//! consumer.

use std::collections::{BTreeMap, BTreeSet};

use crate::hir::ResolvedFunction;

use super::replay::{self, holds, Callees, Fact, Head, Heads, Linear, Obligation, Seen};

/// Rows kept at once; past it the obligation is left unproved.
const ROWS: usize = 4_000;
/// Facts tried for one loop head, and walks spent on one function's heads.
const CANDIDATES: usize = 64;
const ROUNDS: usize = 48;

/// Of the rows with the same terms, keep the one that says most.
fn strongest(rows: Vec<Row>) -> Vec<Row> {
    let mut kept: BTreeMap<Vec<(u32, i128)>, Row> = BTreeMap::new();
    for row in rows {
        let terms = row.sum.terms.iter().map(|(&v, &c)| (v, c)).collect();
        match kept.get(&terms) {
            Some(other) if other.sum.constant >= row.sum.constant => {}
            _ => drop(kept.insert(terms, row)),
        }
    }
    kept.into_values().collect()
}

#[derive(Clone)]
struct Row {
    sum: Linear,
    /// How often each fact was added; the last index is the negated goal.
    weights: BTreeMap<usize, i128>,
}

pub(super) type Combination = (Vec<(usize, u64)>, u64);

fn divisor(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.abs()
}

/// `of_low * low + of_high * high`, in lowest terms.
fn joined(low: &Row, of_low: i128, high: &Row, of_high: i128) -> Option<Row> {
    let mut sum = Linear::default()
        .add(&low.sum, of_low)?
        .add(&high.sum, of_high)?;
    let mut weights = BTreeMap::new();
    for (row, scale) in [(low, of_low), (high, of_high)] {
        for (&index, &weight) in &row.weights {
            let entry = weights.entry(index).or_insert(0i128);
            *entry = entry.checked_add(weight.checked_mul(scale)?)?;
        }
    }
    let by = sum
        .terms
        .values()
        .chain(weights.values())
        .fold(sum.constant, |by, &value| divisor(by, value));
    if by > 1 {
        sum.constant /= by;
        sum.terms.values_mut().for_each(|value| *value /= by);
        weights.values_mut().for_each(|value| *value /= by);
    }
    Some(Row { sum, weights })
}

fn found(obligation: &Obligation, row: &Row) -> Option<Combination> {
    let goal = obligation.facts.len();
    let mut facts = Vec::new();
    let mut goal_multiplier = 0;
    for (&index, &weight) in &row.weights {
        let weight = u64::try_from(weight).ok()?;
        if index == goal {
            goal_multiplier = weight;
        } else {
            facts.push((index, weight));
        }
    }
    holds(obligation, &facts, goal_multiplier).then_some((facts, goal_multiplier))
}

/// A combination showing the goal of `obligation`: the facts and `goal >= 1`
/// together contradict themselves.
pub(super) fn combination(obligation: &Obligation) -> Option<Combination> {
    let negated = Linear::constant(1).add(&obligation.goal, -1)?;
    let mut rows: Vec<Row> = obligation
        .facts
        .iter()
        .chain([&negated])
        .enumerate()
        .map(|(index, sum)| Row {
            sum: sum.clone(),
            weights: BTreeMap::from([(index, 1)]),
        })
        .collect();
    loop {
        rows = strongest(rows);
        for row in &rows {
            if row.sum.terms.is_empty() && row.sum.constant >= 1 {
                if let Some(combination) = found(obligation, row) {
                    return Some(combination);
                }
            }
        }
        // The variable whose removal adds the fewest rows.
        let variables: BTreeSet<u32> = rows
            .iter()
            .flat_map(|row| row.sum.terms.keys().copied())
            .collect();
        let variable = variables.into_iter().min_by_key(|variable| {
            let signs = rows.iter().filter_map(|row| row.sum.terms.get(variable));
            let above = signs.clone().filter(|&&value| value > 0).count();
            let below = signs.filter(|&&value| value < 0).count();
            above * below
        })?;
        let (with, mut rest): (Vec<Row>, Vec<Row>) = rows
            .into_iter()
            .partition(|row| row.sum.terms.contains_key(&variable));
        let (above, below): (Vec<Row>, Vec<Row>) = with
            .into_iter()
            .partition(|row| row.sum.terms[&variable] > 0);
        for high in &above {
            for low in &below {
                let of_low = high.sum.terms[&variable];
                let of_high = low.sum.terms[&variable].checked_neg()?;
                rest.extend(joined(low, of_low, high, of_high));
                if rest.len() > ROWS {
                    return None;
                }
            }
        }
        rows = rest;
    }
}

fn fact(terms: &[(&str, i64)], constant: i128) -> Option<Fact> {
    let terms = terms.iter().map(|&(n, c)| (n.to_owned(), c)).collect();
    let constant = i64::try_from(constant).ok()?;
    Some(Fact { terms, constant })
}

/// Facts that might hold at a head: bounds of each changed variable against its
/// value on entry, zero and the condition's constants, orders between it and
/// another variable, and `item == k * other + c` as both sides start out.
fn candidates(seen: &Seen, changed: &BTreeSet<String>) -> Vec<Fact> {
    let mut found = Vec::new();
    let mut add = |fact: Option<Fact>| {
        if let Some(fact) = fact {
            if !found.contains(&fact) {
                found.push(fact);
            }
        }
    };
    let items: Vec<_> = seen
        .variables
        .iter()
        .filter(|(name, _)| changed.contains(*name))
        .collect();
    for &(name, start) in &items {
        let name = name.as_str();
        if let Some(start) = *start {
            add(fact(&[(name, -1)], start));
            add(start.checked_neg().and_then(|c| fact(&[(name, 1)], c)));
        }
        add(fact(&[(name, -1)], 0));
        for &literal in &seen.literals {
            add(literal.checked_neg().and_then(|c| fact(&[(name, 1)], c)));
            add(fact(&[(name, -1)], literal));
        }
    }
    for &(name, _) in &items {
        for other in seen.variables.keys().filter(|other| *other != name) {
            let (name, other) = (name.as_str(), other.as_str());
            add(fact(&[(name, 1), (other, -1)], 0));
            add(fact(&[(name, -1), (other, 1)], 0));
        }
    }
    for &(name, start) in &items {
        for (other, from) in seen.variables.iter().filter(|(o, _)| *o != name) {
            let (Some(start), Some(from)) = (*start, *from) else {
                continue;
            };
            let (name, other) = (name.as_str(), other.as_str());
            for k in [1i64, 2, 3, -1] {
                let Some(c) = from
                    .checked_mul(k.into())
                    .and_then(|scaled| start.checked_sub(scaled))
                else {
                    continue;
                };
                add(c
                    .checked_neg()
                    .and_then(|c| fact(&[(name, 1), (other, -k)], c)));
                add(fact(&[(name, -1), (other, k)], c));
            }
        }
    }
    found.truncate(CANDIDATES);
    found
}

fn shown(obligation: &Obligation) -> bool {
    combination(obligation).is_some()
}

/// Which clauses are shown with `heads`, if every head fact is.
fn settled(function: &ResolvedFunction, callees: &Callees<'_>, heads: &Heads) -> Option<Vec<bool>> {
    let rows = replay::obligations(function, callees, heads);
    let kept = !rows.refused && rows.kept.iter().all(|kept| shown(&kept.obligation));
    kept.then(|| {
        rows.clauses
            .iter()
            .map(|clause| clause.as_ref().is_ok_and(|all| all.iter().all(shown)))
            .collect()
    })
}

/// Loop heads for `function`: list what a pass changes, then drop the candidate
/// facts that are not shown until the rest are, and then those that no clause
/// needs. Nothing when the body stays outside the rule.
pub(super) fn heads<'a>(function: &'a ResolvedFunction, callees: &'a Callees<'a>) -> Heads {
    let mut heads = Heads::new();
    let mut stable = false;
    for _ in 0..ROUNDS {
        let rows = replay::obligations(function, callees, &heads);
        if rows.seen.is_empty() {
            return Heads::new();
        }
        if !rows.unstable.is_empty() {
            let mut grown = BTreeSet::new();
            for (site, name) in rows.unstable {
                let head: &mut Head = heads.entry(site.clone()).or_default();
                head.changed.insert(name);
                grown.insert(site);
            }
            for site in grown {
                if let (Some(head), Some(seen)) = (heads.get_mut(&site), rows.seen.get(&site)) {
                    head.facts = candidates(seen, &head.changed);
                }
            }
            continue;
        }
        if rows.refused {
            return Heads::new();
        }
        let failing: BTreeSet<(&str, usize)> = rows
            .kept
            .iter()
            .filter(|kept| !shown(&kept.obligation))
            .map(|kept| (kept.site.as_str(), kept.fact))
            .collect();
        if failing.is_empty() {
            stable = true;
            break;
        }
        for &(site, index) in failing.iter().rev() {
            if let Some(head) = heads.get_mut(site) {
                head.facts.remove(index);
            }
        }
    }
    let Some(wanted) = stable.then(|| settled(function, callees, &heads)).flatten() else {
        return Heads::new();
    };
    let sites: Vec<String> = heads.keys().cloned().collect();
    for site in sites {
        for index in (0..heads[&site].facts.len()).rev() {
            let mut fewer = heads.clone();
            if let Some(head) = fewer.get_mut(&site) {
                head.facts.remove(index);
            }
            let enough = settled(function, callees, &fewer).is_some_and(|now| {
                let mut both = wanted.iter().zip(now);
                both.all(|(&before, now)| now || !before)
            });
            if enough {
                heads = fewer;
            }
        }
    }
    heads
}
