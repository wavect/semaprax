//! The search for a combination (Fourier-Motzkin). It is not trusted: what it
//! finds is checked by [`super::replay::holds`], here and by every consumer.

use std::collections::{BTreeMap, BTreeSet};

use super::replay::{holds, Linear, Obligation};

/// Rows kept at once; past it the obligation is left unproved.
const ROWS: usize = 4_000;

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
