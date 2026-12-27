//! #3311. Retain the previous root walk for the historical inspector.
use super::*;
use crate::bounded_output::cfg_reservation::CfgReservation;
use crate::bounded_output::{active_remaining, set_active_floor, with_limit_usage_refusal};
use crate::test_allocation_observer::{current_metrics, measure, Metrics};
use std::mem::size_of;

pub(super) fn previous(
    root: &ValueId,
    aliases: &cfg_directory::Map<ValueId, Place>,
    ownership: &cfg_directory::Map<ValueId, OwnershipMode>,
    memo: &mut cfg_directory::Map<ValueId, bool>,
    provisional: Option<&ValueId>,
    payer: &crate::bounded_output::cfg_reservation::CfgReservation,
) -> Result<bool, Diagnostic> {
    if let Some(result) = memo.get(root) {
        return Ok(*result);
    }
    let mut current = root.clone();
    let mut chain = Vec::new();
    let mut seen = cfg_directory::Set::new(payer)?;
    let result = loop {
        if let Some(result) = memo.get(&current) {
            break *result;
        }
        if !cfg_directory::set_insert(&mut seen, current.clone(), Some(payer))? {
            return Err(error("shared-loan alias provenance contains a cycle"));
        }
        let Some(parent) = aliases.get(&current) else {
            break ownership.get(&current) == Some(&OwnershipMode::Own)
                || provisional == Some(&current);
        };
        storage::push(&mut chain, current, Some(payer))?;
        current = parent.root.clone();
    };
    cfg_directory::map_insert(memo, current, result, Some(payer))?;
    for alias in chain {
        cfg_directory::map_insert(memo, alias, result, Some(payer))?;
    }
    Ok(result)
}

thread_local! {
    static LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) struct Count<'a>(pub(super) &'a cfg_directory::Map<ValueId, Place>);
impl Count<'_> {
    pub(super) fn get(&self, id: &ValueId) -> Option<&Place> {
        LOOKUPS.with(|n| n.set(n.get() + 1));
        self.0.get(id)
    }
}

#[test]
fn candidate_terminal_restores_the_complete_prior_source() {
    use sha2::{Digest, Sha256};
    let current = include_str!("../paid_candidate.rs");
    let digest = |text: &str| {
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
        )
    };
    assert_eq!(
        digest(current),
        "7cea0749a46c6225dcede768627e965863996faa882fd7589067598e3e1ede90"
    );
    let original = include_str!("terminal_tests.rs")
        .split_once("pub(super) fn previous(")
        .unwrap()
        .1
        .split_once("\nthread_local!")
        .unwrap()
        .0;
    let (front, body) = current.split_once("fn ultimate_root_is_own(").unwrap();
    let tail = body.split_once("\nmod retained;").unwrap().1;
    let front = front.replace(
        "    use terminal_tests::previous as ultimate_root_is_own;\n",
        "",
    );
    let tail = tail
        .strip_suffix("\n#[cfg(test)]\nmod terminal_tests;\n")
        .unwrap();
    let restored = format!("{front}fn ultimate_root_is_own({original}\nmod retained;{tail}");
    assert_eq!(
        digest(&restored),
        "930376cd913d66e228500bd9c32563905001916e452e944a60d68cf4f6e4d4fb"
    );
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PathCase {
    Direct,
    Cached,
    Chain,
    CachedParent,
    Cycle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Answer {
    Value(bool),
    Cycle,
    Refused,
}

#[derive(Debug)]
struct Observation {
    answer: Answer,
    memo: [Option<bool>; 3],
    payment: usize,
    heap: Metrics,
    gets: usize,
    refused_bytes: Option<usize>,
}

// Construct all directories inside the same captured ledger. Set the floor
// only after seeding. The debit here covers the query alone, while the
// physical observer includes the complete setup and final destruction.
fn run(
    case: PathCase,
    mode: Option<OwnershipMode>,
    provisional: bool,
    old: bool,
    available: usize,
) -> Observation {
    let ids = [0, 1, 2].map(|i| ValueId::intrinsic_parameter("root.é\0", i));
    let (((answer, memo, payment), heap), refused, used, first) =
        with_limit_usage_refusal(1 << 20, || {
            measure(|| {
                let payer = CfgReservation::acquire().unwrap();
                let mut aliases = cfg_directory::Map::new(&payer).unwrap();
                let mut ownership = cfg_directory::Map::new(&payer).unwrap();
                let mut memo = cfg_directory::Map::new(&payer).unwrap();
                let terminal = if matches!(case, PathCase::Direct | PathCase::Cached) {
                    &ids[0]
                } else {
                    let last = if case == PathCase::Cycle { 0 } else { 2 };
                    for (a, b) in [(0, 1), (1, last)] {
                        let value = Place {
                            root: ids[b].clone(),
                            projections: Vec::new(),
                        };
                        cfg_directory::map_insert(
                            &mut aliases,
                            ids[a].clone(),
                            value,
                            Some(&payer),
                        )
                        .unwrap();
                    }
                    &ids[2]
                };
                if let Some(mode) = mode {
                    cfg_directory::map_insert(&mut ownership, terminal.clone(), mode, Some(&payer))
                        .unwrap();
                }
                if matches!(case, PathCase::Cached | PathCase::CachedParent) {
                    let seed = usize::from(case == PathCase::CachedParent);
                    cfg_directory::map_insert(&mut memo, ids[seed].clone(), false, Some(&payer))
                        .unwrap();
                }
                let before = active_remaining().unwrap();
                assert!(set_active_floor(before - available));
                LOOKUPS.with(|n| n.set(0));
                let probe = if old { previous } else { ultimate_root_is_own };
                let query = |memo: &mut cfg_directory::Map<ValueId, bool>| {
                    probe(
                        &ids[0],
                        &aliases,
                        &ownership,
                        memo,
                        provisional.then_some(terminal),
                        &payer,
                    )
                };
                let snapshot = |memo: &cfg_directory::Map<ValueId, bool>| {
                    ids.each_ref().map(|id| memo.get(id).copied())
                };
                let answer = match query(&mut memo) {
                    Ok(value) => Answer::Value(value),
                    Err(error) if payer.first().is_some() => {
                        assert_eq!(error, storage::marker());
                        let reason = payer.first().unwrap();
                        let paid = current_metrics().allocated;
                        let partial = snapshot(&memo);
                        assert_eq!(payer.reserve(0), Err(reason));
                        // A late partial publication may have memoized the
                        // first alias. Reads still hit without paying, but the
                        // caller's sticky refusal cannot be cleared.
                        assert_eq!(query(&mut memo), partial[0].ok_or_else(storage::marker));
                        assert_eq!(payer.reserve(1), Err(reason));
                        assert_eq!(payer.first(), Some(reason));
                        assert_eq!(partial, snapshot(&memo));
                        assert_eq!(paid, current_metrics().allocated);
                        Answer::Refused
                    }
                    Err(error) => {
                        assert_eq!(
                            error,
                            Diagnostic::io_static(
                                "SPX-H006",
                                "shared-loan alias provenance contains a cycle"
                            )
                        );
                        Answer::Cycle
                    }
                };
                (
                    answer,
                    snapshot(&memo),
                    before - active_remaining().unwrap(),
                )
            })
        });
    let gets = LOOKUPS.with(std::cell::Cell::get);
    assert_eq!(refused, answer == Answer::Refused);
    assert_eq!(refused, first.is_some());
    assert!(payment <= available && used >= payment);
    assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
    Observation {
        answer,
        memo,
        payment,
        heap,
        gets,
        refused_bytes: first.map(|f| f.requested),
    }
}

#[test]
fn candidate_terminal_exact_alias_lookups_payment_and_drop() {
    use OwnershipMode::{Borrow, Own};
    use PathCase::*;
    // Independent AVL layouts: key, payload, two links and height. Both
    // initializer and heap are charged. The short chain pays four Vec slots.
    let header = size_of::<cfg_directory::Set<ValueId>>();
    let seen = size_of::<(ValueId, [usize; 2], u8)>();
    let memo = size_of::<(ValueId, bool, [usize; 2], u8)>();
    // Both terminal-walk variants use the live directory. Reconcile
    // each against its independent pre-#3332 node on the measured host.
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(seen, size_of::<(ValueId, [usize; 3])>());
        assert_eq!(memo + 8, size_of::<(ValueId, bool, [usize; 3])>());
    }
    let chain = 4 * size_of::<ValueId>();
    for (case, mode, provisional, value) in [
        (Direct, Some(Own), false, true),
        (Direct, Some(Borrow), false, false),
        (Direct, None, false, false),
        (Direct, None, true, true),
        (Cached, Some(Own), true, false),
        (Chain, Some(Own), false, true),
        (Chain, Some(Borrow), true, true),
        (Chain, None, false, false),
        (CachedParent, Some(Own), true, false),
        (Cycle, None, false, false),
    ] {
        let run = |old, cap| run(case, mode, provisional, old, cap);
        let old = run(true, 65536);
        let new = run(false, 65536);
        let (expected, gets, published) = match case {
            Direct => (2 * memo, 1, [Some(value), None, None]),
            Cached => (0, 0, [Some(false), None, None]),
            Chain => (header + chain + 6 * (seen + memo), 3, [Some(value); 3]),
            CachedParent => (
                header + chain + 2 * (seen + memo),
                1,
                [Some(false), Some(false), None],
            ),
            Cycle => (header + chain + 4 * seen, 2, [None; 3]),
        };
        let direct = usize::from(case == Direct);
        let saved = direct * (header + 2 * seen);
        assert_eq!(
            new.answer,
            if case == Cycle {
                Answer::Cycle
            } else {
                Answer::Value(value)
            }
        );
        assert_eq!(old.answer, new.answer);
        assert_eq!(new.memo, published);
        assert_eq!(old.memo, new.memo);
        assert_eq!(new.gets, gets);
        assert_eq!(new.payment, expected);
        assert_eq!(old.payment, expected + saved);
        assert_eq!(old.heap.allocations, new.heap.allocations + direct);
        assert_eq!(old.heap.allocated, new.heap.allocated + direct * seen);
        assert_eq!(old.heap.reallocations, new.heap.reallocations);
        assert!(new.heap.highwater <= old.heap.highwater);
        eprintln!("OPT3311 {case:?} {mode:?} provisional={provisional} old={old:?} new={new:?}");
        for (prior, full) in [(false, &new), (true, &old)] {
            let exact = run(prior, full.payment);
            assert_eq!(exact.answer, full.answer);
            assert_eq!(exact.memo, full.memo);
            assert_eq!(exact.payment, full.payment);
            if full.payment == 0 {
                continue;
            }
            for cap in [0, full.payment - 1] {
                let short = run(prior, cap);
                assert_eq!(short.answer, Answer::Refused);
                if cap == 0 {
                    assert_eq!(short.payment, 0);
                    assert_eq!(
                        short.refused_bytes,
                        Some(if case == Direct && !prior {
                            2 * memo
                        } else {
                            header
                        })
                    );
                    // The single alias query now precedes the first storage
                    // payment. The sticky retry must not repeat the lookup.
                    if !prior {
                        assert_eq!(short.gets, 1);
                    }
                } else {
                    let last = if case == Cycle { 2 * seen } else { 2 * memo };
                    assert_eq!(short.refused_bytes, Some(last));
                    assert_eq!(short.payment, full.payment - last);
                }
                assert!(short.memo[0].is_none() || (case == Chain && cap > 0));
                if case == Chain && cap > 0 {
                    // Terminal first, then aliases in original forward order.
                    assert_eq!(short.memo, [Some(value), None, Some(value)]);
                }
            }
        }
    }
}

#[test]
fn candidate_terminal_is_used_by_the_retained_receiver_with_unchanged_work() {
    let (program, index) = boundary_tests::fixture_with_uses(2, true);
    let function = &program.functions[index];
    let ((), refused, _, _) = with_limit_usage_refusal(1 << 26, || {
        let owner = CfgReservation::acquire().unwrap();
        let mut old = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
        old.allocation = Some(&owner);
        assert!(super::inspect(&program, function, &owner, &mut old).unwrap());
        let subject = funded_flat::subject_for_test(&program, function, &owner).unwrap();
        let mut work = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
        work.allocation = Some(&owner);
        LOOKUPS.with(|n| n.set(0));
        let inventory = inspect_retained(subject, &owner, &mut work)
            .unwrap()
            .unwrap();
        assert!(LOOKUPS.with(std::cell::Cell::get) > 0);
        assert_eq!(work.used, old.used);
        let plan = paid_plan::build_retained(&program, function, &mut work, inventory).unwrap();
        assert_eq!(plan, function.loan_plan);
    });
    assert!(!refused);
}
