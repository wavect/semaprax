//! Keep the original owned source derivations as independent controls. All
//! inputs, comparison strings and budget setup predate allocator observation.
use super::Key;
use crate::ast::{TypeDeclaration, TypeDeclarationKind};
use crate::bounded_output::{
    active_refused, reserve_active_required, set_active_floor, with_limit_usage_refusal,
    ReservationRefusal,
};
use crate::test_allocation_observer::{measure, Metrics};
use crate::vec_ops::{field_unique, field_update};

#[derive(Clone, Copy, Debug)]
enum Use {
    Unique,
    Update,
    Validate,
}
impl Use {
    fn apply(self, record: &TypeDeclaration, name: &str, owned: bool) -> Option<String> {
        match (self, owned) {
            (Self::Unique, true) => field_unique::source(record, name)?.identity(),
            (Self::Unique, false) => field_unique::source_identity(record, name),
            (Self::Update, true) => field_update::source(record, name)?.identity(),
            (Self::Update, false) => field_update::source_identity(record, name),
            (Self::Validate, true) => field_update::source(record, name).map(|_| String::new()),
            (Self::Validate, false) => {
                field_update::validate_source(record, name).map(|_| String::new())
            }
        }
    }
}

fn compare(record: &TypeDeclaration, name: &str, op: Use, accepted: bool) -> usize {
    let run = |owned, available: usize, floor: usize| {
        with_limit_usage_refusal(available + floor, || {
            assert!(set_active_floor(floor));
            let result = op.apply(record, name, owned);
            if active_refused() {
                assert!(!reserve_active_required(0));
                assert!(!reserve_active_required(1));
            }
            result
        })
    };
    let (expected, overflow, paid, first) = run(true, usize::MAX, 0);
    assert!(!overflow && first.is_none());
    assert_eq!(expected.is_some(), accepted, "{op:?} {name}");

    let observe = |owned| -> Metrics {
        let (((), heap), refused, used, first) = with_limit_usage_refusal(paid, || {
            measure(|| {
                let actual = op.apply(record, name, owned);
                assert_eq!(actual, expected);
                drop(actual);
            })
        });
        assert_eq!((refused, used, first), (false, paid, None));
        assert!(!heap.invalid && heap.live == 0);
        assert_eq!(heap.allocated, heap.freed);
        heap
    };
    let old = observe(true);
    let new = observe(false);
    assert!(new.allocated <= old.allocated && new.highwater <= old.highwater);
    if accepted {
        eprintln!("OPT3293 {op:?} {name} debit={paid} owned={old:?} borrowed={new:?}");
        let TypeDeclarationKind::Record { fields } = &record.kind else {
            panic!()
        };
        let id = &fields.iter().find(|f| f.name == name).unwrap().stable_id;
        let word = std::mem::size_of::<usize>();
        let backing = (2 * word + id.len()).div_ceil(word) * word;
        assert_eq!(old.allocations, new.allocations + 2);
        assert_eq!(old.reallocations, new.reallocations);
        assert_eq!(
            old.allocated - new.allocated,
            std::mem::size_of::<Key>() + backing
        );
    }

    // Use the ordinary zero-floor first refusals to locate the boundaries.
    // Optional formatting can stop at a protected floor without selecting
    // overflow. Compare that complete result rather than assuming stickiness.
    let mut available = 0;
    loop {
        let old = run(true, available, 0);
        assert_eq!(old, run(false, available, 0));
        assert_eq!(run(true, available, 7), run(false, available, 7));
        if available == paid {
            assert_eq!(old, (expected.clone(), false, paid, None));
            assert_eq!(old, run(false, paid, 7));
            break;
        }
        let (None, true, used, Some(ReservationRefusal { requested, .. })) = old else {
            panic!("expected sticky refusal at {available} of {paid}");
        };
        let next = used + requested;
        assert!(available < next && next <= paid);
        for floor in [0, 7] {
            let short = run(true, next - 1, floor);
            assert_eq!(short, run(false, next - 1, floor));
            if next == paid && accepted {
                assert!(short.0.is_none() && short.1);
                assert_eq!(short.3.unwrap().requested, requested);
            }
        }
        available = next;
    }
    paid
}

fn record() -> TypeDeclaration {
    let source = r#"module sample; @id("r") record Row {
        @id("r.s") sku: string, @id("r.n") key: i64, @id("r.f") score: f64,
    } @id("main") fn main()->i64 {0}"#;
    crate::check(source, "row.spx").unwrap().types.remove(0)
}

#[test]
fn borrowed_source_fields_preserve_each_payment_and_release() {
    let mut row = record();
    let TypeDeclarationKind::Record { fields } = &mut row.kind else {
        panic!()
    };
    fields[1].stable_id = "λ:\0日本".into();
    compare(&row, "key", Use::Unique, true);
    compare(&row, "sku", Use::Unique, true);
    let encoded = compare(&row, "key", Use::Update, true);
    let checked = compare(&row, "key", Use::Validate, true);
    let wire = field_update::source(&row, "key")
        .unwrap()
        .identity()
        .unwrap();
    assert_eq!(encoded, checked + wire.len());
    compare(&row, "score", Use::Update, true);
    compare(&row, "score", Use::Unique, false);
    compare(&row, "sku", Use::Validate, false);
    for invalid in ["", "key:asc", "missing", "0key", &"k".repeat(257)] {
        for op in [Use::Unique, Use::Update, Use::Validate] {
            compare(&row, invalid, op, false);
        }
    }
}

#[test]
fn borrowed_source_fields_keep_duplicate_and_legacy_rules() {
    let mut row = record();
    let TypeDeclarationKind::Record { fields } = &mut row.kind else {
        panic!()
    };
    fields[1].stable_id = fields[0].stable_id.clone();
    compare(&row, "key", Use::Unique, false);
    compare(&row, "key", Use::Update, true);
    compare(&row, "sku", Use::Unique, true);

    let mut copy = record();
    let TypeDeclarationKind::Record { fields } = &mut copy.kind else {
        panic!()
    };
    fields[0].ty = crate::ast::Type::Bool;
    compare(&copy, "key", Use::Unique, true);
    compare(&copy, "key", Use::Validate, false);
    compare(&copy, "key", Use::Update, false);

    let mut legacy = record();
    let TypeDeclarationKind::Record { fields } = &mut legacy.kind else {
        panic!()
    };
    fields[0].ty = crate::ast::Type::Bytes;
    fields[2].ty = crate::ast::Type::Bytes;
    compare(&legacy, "key", Use::Unique, false);
    compare(&legacy, "key", Use::Update, true);
    compare(&legacy, "key", Use::Validate, true);
}
