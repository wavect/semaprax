use super::*;

fn program() -> ResolvedProgram {
    crate::hir::resolve(
        &crate::check(
            r#"module cursor.facts;
@id("cursor.identity") fn identity<T>(value: T) -> T { value }
@id("cursor.add") fn add(left: i64, right: i64) -> i64 { left + right }
@id("cursor.main") fn main() -> i64 requires true ensures result >= 0 {
    let value = add(1, 2);
    if value > 0 { identity<i64>(value) } else { 0 }
}"#,
            "cursor-facts.spx",
        )
        .unwrap(),
    )
    .unwrap()
}
fn build(function: &ResolvedFunction, old: bool) -> Result<Arena<'_>, Diagnostic> {
    let mut physical = physical_storage::PhysicalReservation::new(usize::MAX);
    let mut budget = ReplayBudget::unobserved();
    if old {
        before_cursor::build::<errors::Legacy>(
            function,
            capacity::Payer::Selected(&mut physical),
            &mut budget,
        )
    } else {
        super::build::<errors::Legacy>(
            function,
            capacity::Payer::Selected(&mut physical),
            &mut budget,
        )
    }
}
fn compare(function: &ResolvedFunction) {
    match (build(function, false), build(function, true)) {
        (Ok(actual), Ok(original)) => {
            assert!(actual.balanced());
            assert!(original.balanced());
            let actual = actual.entries().collect::<Vec<_>>();
            let original = original.entries().collect::<Vec<_>>();
            assert_eq!(actual.len(), original.len());
            for ((key, fact), (old_key, old_fact)) in actual.into_iter().zip(original) {
                assert_eq!(key, old_key);
                match (fact, old_fact) {
                    (Some(fact), Some(old)) => {
                        assert_eq!(fact.callee, old.callee);
                        assert_eq!(fact.instance, old.instance);
                        assert_eq!(fact.arguments, old.arguments);
                        assert_eq!(fact.type_arguments, old.type_arguments);
                    }
                    (None, None) => {}
                    _ => panic!("complete fact presence changed"),
                }
            }
        }
        (Err(actual), Err(original)) => assert_eq!(actual, original),
        _ => panic!("complete original collector verdict changed"),
    }
}
#[test]
fn actual_full_fact_owners_and_duplicate_error_match_the_complete_original_entry() {
    let program = program();
    for function in &program.functions {
        compare(function);
    }
    let mut main = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == "cursor.main")
        .unwrap()
        .clone();
    let duplicate = main.requires[0].clone();
    main.ensures.push(duplicate);
    assert!(build(&main, true).is_err());
    compare(&main);
}
#[test]
fn original_514_frame_boundary_is_unchanged_on_raw_collector_census_inputs() {
    // These deliberately assembled census inputs test the structural cursor,
    // not source/HIR admission or execution of an over-depth program.
    let program = crate::hir::resolve(
        &crate::check(
            "module cursor.depth; @id(\"cursor.depth.main\") fn main() -> i64 { 0 }",
            "cursor-depth.spx",
        )
        .unwrap(),
    )
    .unwrap();
    let template = &program.functions[0];
    let ResolvedExprKind::Block { tail, .. } = &template.body.kind else {
        panic!("source block");
    };
    let mut root = tail.as_ref().clone();
    root.id = ExpressionId::from_owned("depth.1".into());
    for depth in 1..=515 {
        if depth >= 513 {
            let mut function = template.clone();
            function.body = root.clone();
            assert_eq!(build(&function, true).is_ok(), depth <= 514);
            compare(&function);
        }
        let mut layer = template.body.clone();
        layer.id = ExpressionId::from_owned(format!("depth.{}", depth + 1));
        let ResolvedExprKind::Block { tail, .. } = &mut layer.kind else {
            unreachable!();
        };
        **tail = root;
        root = layer;
    }
}

#[test]
fn complete_original_capacity_entry_and_producer_are_byte_bound() {
    use sha2::{Digest, Sha256};
    let sha = |text: &str| {
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
        )
    };
    let capacity_old = include_str!(
        "../../../../../docs/evidence/expression-fact-arena-cursor-v1/capacity.before.rs.txt"
    );
    let producer_old = include_str!(
        "../../../../../docs/evidence/expression-fact-arena-cursor-v1/producer.before.rs.txt"
    );
    let arena_old = include_str!(
        "../../../../../docs/evidence/expression-fact-arena-cursor-v1/arena.before.rs.txt"
    );
    assert_eq!(
        sha(capacity_old),
        "ee3bbd81a54e829a6859f5636ed272bc8a9f28177f4f8f4cf99b590243c967bd"
    );
    assert_eq!(
        sha(producer_old),
        "8186fb1a71dff699b07640e6f545b6a725ec1803ce6d7c83bad70e94c8b95441"
    );
    assert_eq!(
        sha(arena_old),
        "836f873c4a23a62dcb52eb1768b08f36581c7212c1b047cd06561791961dfb4b"
    );
    let capacity_now =
        capacity::type_cursor_tests::immediate_before(include_str!("../capacity.rs"));
    assert!(capacity_now.starts_with(capacity_old));
    let owner_start = capacity_now.find("/// One funded function owns").unwrap();
    let owner_end = capacity_now
        .find("\n#[cfg(test)]\n#[path = \"capacity/cursor_tests.rs\"]")
        .unwrap();
    assert_eq!(
        sha(&capacity_now[owner_start..owner_end]),
        "f1404ed792ce1a02121eaf193cdecd8fd4f37f806371566c56e5ee564ad31a17"
    );
    assert_eq!(include_str!("producer_before_cursor.rs"), producer_old);
    let old_entry = include_str!("before_cursor.rs");
    assert_eq!(
        old_entry
            .strip_prefix("use super::producer_before_cursor as producer;\nuse super::*;\n\n")
            .unwrap(),
        &arena_old[arena_old.find("pub(super) fn build<").unwrap()..]
    );
    let arena_now = ci_str!("../arena.rs");
    let registration = "\n#[cfg(test)]\n#[path = \"arena/cursor_tests.rs\"]\nmod cursor_tests;\n#[cfg(test)]\n#[path = \"arena/producer_before_cursor.rs\"]\nmod producer_before_cursor;\n\n#[cfg(test)]\n#[path = \"arena/before_cursor.rs\"]\nmod before_cursor;\n";
    assert_eq!(arena_now.matches(registration).count(), 1);
    assert_eq!(
        arena_now.replace(registration, "").replace(
            "capacity::ArenaCapacity::new(function, payer)",
            "capacity::FactCapacity::with_payer(function, payer)"
        ),
        arena_old
    );
    let producer_live = include_str!("producer.rs");
    // Reconstruct the complete preceding producer before every unchanged
    // digest and original cursor inverse below; already-old/drifted input fails.
    let after = r#"            facts.prepare_insert_work_with_capacity::<P>(
                function,
                &current.id,
                budget,
                capacity,
            )?;"#;
    assert_eq!(producer_live.matches(after).count(), 1);
    let producer_previous = producer_live.replacen(
        after,
        r#"            facts.prepare_insert_work(function, &current.id, budget)?;"#,
        1,
    );
    let producer_now = producer_previous.as_str();
    assert_eq!(
        sha(producer_now),
        "98ff536df6532dc0d9f0b52c89533a9cdf21506789da8e4c9eb43adec339db48"
    );
    let inverse: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../docs/evidence/expression-fact-arena-cursor-v1/producer-inverses.json"
    ))
    .unwrap();
    let mut restored = producer_now.to_owned();
    for change in inverse.as_array().unwrap() {
        let current = change["current"].as_str().unwrap();
        let previous = change["previous"].as_str().unwrap();
        assert_eq!(restored.matches(current).count(), 1);
        restored = restored.replacen(current, previous, 1);
    }
    assert_eq!(restored, producer_old);
}

#[test]
fn shallow_actual_fact_owner_releases_all_backing_and_costs_less_than_the_full_original() {
    let program = program();
    let function = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == "cursor.main")
        .unwrap();
    let mut charges = Vec::new();
    for old in [true, false] {
        let (metrics, refused, charged) =
            crate::bounded_output::with_limit_usage(usize::MAX, || {
                crate::test_allocation_observer::measure(|| drop(build(function, old).unwrap())).1
            });
        assert!(!refused && !metrics.invalid);
        assert_eq!(metrics.live, 0);
        assert_eq!(metrics.allocated, metrics.freed);
        assert!(metrics.allocated <= charged && metrics.highwater <= charged);
        charges.push(charged);
    }
    assert!(charges[1] < charges[0], "actual shallow collector billing");
}

#[test]
fn whole_path_rotation_bound_pays_actual_insertion_and_preserves_complete_payloads() {
    let program = program();
    let function = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == "cursor.main")
        .unwrap();
    let facts = expression_facts(function).unwrap();
    let payload = facts.values().find_map(|fact| fact.as_ref()).unwrap();
    let mut keys = (0..256)
        .map(|index| {
            ExpressionId::from_owned(format!(
                "full.opaque.{}.{index:04}",
                "prefix".repeat(index % 9)
            ))
        })
        .collect::<Vec<_>>();
    keys.sort();
    let orders = [
        (0..keys.len()).collect::<Vec<_>>(),
        (0..keys.len()).rev().collect::<Vec<_>>(),
        (0..128).flat_map(|i| [i, 255 - i]).collect::<Vec<_>>(),
        (0..256).map(|i| (i * 73 + 19) % 256).collect::<Vec<_>>(),
    ];
    for order in orders {
        let mut physical = physical_storage::PhysicalReservation::new(usize::MAX);
        let mut capacity =
            capacity::FactCapacity::with_payer(function, capacity::Payer::Selected(&mut physical))
                .unwrap();
        let mut arena = Arena::new(&mut capacity).unwrap();
        let mut saved = 0;
        for index in order {
            arena.reserve_next(&mut capacity).unwrap();
            for duplicate in [false, true] {
                let mut budget = ReplayBudget::unobserved();
                let remaining = budget.remaining;
                arena
                    .prepare_insert_work(function, &keys[index], &mut budget)
                    .unwrap();
                let allowance = remaining - budget.remaining;
                let mut original = ReplayBudget::unobserved();
                let old_remaining = original.remaining;
                arena
                    .prepare_insert_work_before_rotation_bound(
                        function,
                        &keys[index],
                        &mut original,
                    )
                    .unwrap();
                let old_allowance = old_remaining - original.remaining;
                assert!(allowance <= old_allowance);
                saved += old_allowance - allowance;
                let work = capacity.remaining_arena_work();
                assert_eq!(
                    arena
                        .insert(keys[index].clone(), Some(payload.clone()), &mut capacity)
                        .unwrap(),
                    !duplicate
                );
                assert!(
                    work - capacity.remaining_arena_work() <= allowance,
                    "complete actual insertion exceeds prepaid bound"
                );
                assert!(arena.balanced());
            }
        }
        assert!(saved > 0);
        let entries = arena.entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), keys.len());
        for ((key, fact), expected_key) in entries.into_iter().zip(&keys) {
            assert_eq!(key, expected_key);
            let fact = fact.as_ref().unwrap();
            assert_eq!(fact.callee, payload.callee);
            assert_eq!(fact.instance, payload.instance);
            assert_eq!(fact.arguments, payload.arguments);
            assert_eq!(fact.type_arguments, payload.type_arguments);
        }
    }
}

#[test]
fn prepared_insertion_rejects_foreign_key_owners_and_cannot_revive_after_refusal() {
    let program = program();
    let function = &program.functions[0];
    for foreign in ["same.opaque.é\0key", "different.opaque.é\0key"] {
        let key = ExpressionId::from_owned("same.opaque.é\0key".into());
        let foreign = ExpressionId::from_owned(foreign.into());
        let mut physical = physical_storage::PhysicalReservation::new(usize::MAX);
        let mut capacity =
            capacity::FactCapacity::with_payer(function, capacity::Payer::Selected(&mut physical))
                .unwrap();
        let mut arena = Arena::new(&mut capacity).unwrap();
        arena.reserve_next(&mut capacity).unwrap();
        let mut budget = ReplayBudget::unobserved();
        arena
            .prepare_insert_work(function, &key, &mut budget)
            .unwrap();
        assert!(arena.insert(foreign, None, &mut capacity).is_err());
        assert_eq!(arena.len(), 0);
        assert!(arena.insert(key.clone(), None, &mut capacity).is_err());
        assert!(arena
            .prepare_insert_work(function, &key, &mut budget)
            .is_err());
        assert_eq!(arena.len(), 0);
    }
}

// #3244: isolate the backing decision. This does not price a new selector,
// change the production dispatcher or measure a complete replay invoice.
mod range_layout {
    use super::*;
    use crate::test_allocation_observer::{measure, Metrics};
    use std::borrow::Cow;
    use std::mem::{align_of, size_of};
    use std::ptr;

    #[derive(Clone, Copy)]
    enum Arguments<'hir> {
        Slice(&'hir [ResolvedExpr]),
        Range(&'hir ResolvedExprKind),
    }

    impl<'hir> Arguments<'hir> {
        fn range(kind: &'hir ResolvedExprKind) -> Option<Self> {
            match kind {
                ResolvedExprKind::ByteRange { .. } => Some(Self::Range(kind)),
                _ => None,
            }
        }

        fn len(self) -> usize {
            match self {
                Self::Slice(args) => args.len(),
                Self::Range(_) => 3,
            }
        }

        fn get(self, index: usize) -> Option<&'hir ExpressionId> {
            match self {
                Self::Slice(args) => args.get(index).map(|arg| &arg.id),
                Self::Range(ResolvedExprKind::ByteRange {
                    source, start, end, ..
                }) => match index {
                    0 => Some(&source.id),
                    1 => Some(&start.id),
                    2 => Some(&end.id),
                    _ => None,
                },
                Self::Range(_) => None,
            }
        }

        fn iter(self) -> Ids<'hir> {
            Ids {
                arguments: self,
                index: 0,
            }
        }
    }

    struct Ids<'hir> {
        arguments: Arguments<'hir>,
        index: usize,
    }

    impl<'hir> Iterator for Ids<'hir> {
        type Item = &'hir ExpressionId;

        fn next(&mut self) -> Option<Self::Item> {
            let item = self.arguments.get(self.index)?;
            self.index += 1;
            Some(item)
        }
    }

    // Mirror every other field, including the owned-or-borrowed callee.
    struct Fact<'hir> {
        callee: Cow<'hir, DeclarationId>,
        instance: Option<&'hir FunctionInstanceId>,
        arguments: Arguments<'hir>,
        type_arguments: call_payload::Types<'hir>,
    }

    struct Candidate<'hir> {
        key: ExpressionId,
        fact: Option<Fact<'hir>>,
        left: usize,
        right: usize,
        parent: usize,
        next: usize,
        height: u8,
    }

    fn candidate<'hir>(node: &Node<'hir>, range: &'hir ResolvedExpr) -> Candidate<'hir> {
        Candidate {
            key: node.key.clone(),
            fact: node.fact.as_ref().map(|fact| Fact {
                callee: fact.callee.clone(),
                instance: fact.instance,
                arguments: match fact.arguments {
                    call_payload::Arguments::Slice(args) => Arguments::Slice(args),
                    call_payload::Arguments::Range(_) => {
                        assert_eq!(node.key, range.id);
                        Arguments::range(&range.kind).unwrap()
                    }
                },
                type_arguments: fact.type_arguments,
            }),
            left: node.left,
            right: node.right,
            parent: node.parent,
            next: node.next,
            height: node.height,
        }
    }

    fn compare(rows: &[Node<'_>], held: &[Candidate<'_>], range: &ResolvedExpr) {
        let mut seen = [false; 4];
        assert_eq!(rows.len(), held.len());
        for (old, new) in rows.iter().zip(held) {
            assert_eq!(old.key, new.key);
            assert_eq!(
                (old.left, old.right, old.parent, old.next, old.height),
                (new.left, new.right, new.parent, new.next, new.height)
            );
            let (before, after) = match (&old.fact, &new.fact) {
                (Some(before), Some(after)) => (before, after),
                (None, None) => {
                    seen[0] = true;
                    continue;
                }
                _ => panic!("changed fact presence"),
            };
            assert_eq!(before.callee, after.callee);
            assert_eq!(before.instance, after.instance);
            assert_eq!(before.type_arguments, after.type_arguments);
            let args = after.arguments;
            match (before.arguments, args) {
                (call_payload::Arguments::Slice(old), Arguments::Slice(new)) => {
                    assert!(ptr::eq(old, new));
                    seen[if old.is_empty() { 1 } else { 2 }] = true;
                }
                (call_payload::Arguments::Range(_), Arguments::Range(kind)) => {
                    assert!(ptr::eq(kind, &range.kind));
                    let ResolvedExprKind::ByteRange {
                        source, start, end, ..
                    } = kind
                    else {
                        panic!("substituted range")
                    };
                    assert_eq!(args.len(), 3);
                    for (i, child) in [source, start, end].into_iter().enumerate() {
                        assert!(ptr::eq(args.get(i).unwrap(), &child.id));
                    }
                    seen[3] = true;
                }
                _ => panic!("changed argument kind"),
            }
            assert_eq!(before.arguments.len(), args.len());
            let mut ids = args.iter();
            for (i, original) in before.arguments.iter().enumerate() {
                assert!(ptr::eq(original, args.get(i).unwrap()));
                assert!(ptr::eq(original, ids.next().unwrap()));
            }
            assert!(args.get(args.len()).is_none());
            assert!(args.get(usize::MAX).is_none());
            assert!(ids.next().is_none() && ids.next().is_none());
        }
        assert_eq!(seen, [true; 4], "non-call, empty, nonempty and range");
    }

    // Same whole-vector replacement as Arena::reserve_next. Measure only
    // the two backing alternatives over already resolved, identical inputs.
    fn observe<T>(rows: impl ExactSizeIterator<Item = T>, inspect: impl FnOnce(&[T])) -> Metrics {
        let last = rows.len().next_power_of_two();
        let bytes = (2 * last - 1) * size_of::<T>();
        let (((), metrics), refused, paid) = crate::bounded_output::with_limit_usage(bytes, || {
            measure(|| {
                let mut payer = physical_storage::PhysicalReservation::new(bytes);
                let mut held = Vec::new();
                for row in rows {
                    if held.len() == held.capacity() {
                        let target = physical_storage::replay_growth_capacity(
                            held.capacity(),
                            held.len() + 1,
                        )
                        .unwrap();
                        payer.reserve_array::<T>(target).unwrap();
                        let mut replacement = Vec::new();
                        replacement.try_reserve_exact(target).unwrap();
                        assert_eq!(replacement.capacity(), target);
                        replacement.append(&mut held);
                        held = replacement;
                    }
                    held.push(row);
                }
                assert_eq!(payer.charged(), bytes);
                inspect(std::hint::black_box(&held));
                drop(held);
            })
        });
        assert!(!refused && !metrics.invalid);
        assert_eq!(paid, bytes);
        assert_eq!(metrics.allocations, last.ilog2() as usize + 1);
        assert_eq!(metrics.reallocations, 0);
        assert_eq!(metrics.allocated, bytes);
        assert_eq!(metrics.highwater, (last + last / 2) * size_of::<T>());
        assert_eq!(metrics.freed, bytes);
        assert_eq!(metrics.live, 0);
        metrics
    }

    fn layout<T>() -> (usize, usize) {
        (size_of::<T>(), align_of::<T>())
    }

    #[test]
    fn held_range_preserves_mixed_facts_and_measures_replacement_through_drop() {
        let current = [
            layout::<call_payload::Arguments<'_>>(),
            layout::<call_payload::ArgumentIds<'_>>(),
            layout::<Option<CallFact<'_>>>(),
            layout::<Node<'_>>(),
        ];
        let alternate = [
            layout::<Arguments<'_>>(),
            layout::<Ids<'_>>(),
            layout::<Option<Fact<'_>>>(),
            layout::<Candidate<'_>>(),
        ];
        eprintln!(
            "(bytes, alignment) arguments, iterator, optional fact, node: {current:?} -> {alternate:?}"
        );
        let checked = crate::check(
            r#"module ranges;
@id("ranges.one") fn one()->usize {1usize}
@id("ranges.add") fn add(a:usize,b:usize)->usize {a+b}
@id("ranges.read") fn read(input:borrow Bytes)->usize {
 let view=bytes_as_slice(input);
 let part=byte_range(view,0usize,1usize);
 add(byte_len(part),one())
}
@id("ranges.main") fn main()->i64 {0}"#,
            "ranges.spx",
        )
        .unwrap();
        let program = crate::hir::resolve(&checked).unwrap();
        let function = program
            .functions
            .iter()
            .find(|f| f.id.as_str() == "ranges.read")
            .unwrap();
        let mut range = None;
        crate::hir::function_value::walk(function, |expr| {
            if matches!(expr.kind, ResolvedExprKind::ByteRange { .. }) {
                assert!(range.replace(expr).is_none());
            } else {
                assert!(Arguments::range(&expr.kind).is_none());
            }
        });
        let range = range.unwrap();
        let (arena, refused, _) =
            crate::bounded_output::with_limit_usage(usize::MAX, || build(function, false).unwrap());
        assert!(!refused && arena.balanced());
        let rows = &arena.nodes;
        let old = observe(
            rows.iter().map(|n| Node {
                key: n.key.clone(),
                fact: n.fact.clone(),
                left: n.left,
                right: n.right,
                parent: n.parent,
                next: n.next,
                height: n.height,
            }),
            |held| assert_eq!(held.len(), rows.len()),
        );
        let new = observe(rows.iter().map(|node| candidate(node, range)), |held| {
            compare(rows, held, range)
        });
        assert_eq!(old.allocations, new.allocations);
        eprintln!(
            "mixed rows={} current={old:?} alternate={new:?}",
            rows.len()
        );
    }
}

// #3285: keep every complete historical collector on its original Node layout.
#[path = "successor_tests.rs"]
mod successor;

#[path = "callee_tests.rs"]
mod callee;
