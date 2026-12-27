use super::{source, source_identity, Key};
use crate::ast::{TypeDeclaration, TypeDeclarationKind};
use crate::bounded_output::{
    active_refused, reserve_active_required, set_active_floor, with_limit_usage_refusal,
    ReservationRefusal,
};
use crate::test_allocation_observer::{measure, Metrics};

type Encode = fn(&TypeDeclaration, &str) -> Option<String>;

fn owned(record: &TypeDeclaration, policy: &str) -> Option<String> {
    source(record, policy)?.identity()
}

fn run(
    record: &TypeDeclaration,
    policy: &str,
    encode: Encode,
    limit: usize,
    floor: usize,
) -> (Option<String>, bool, usize, Option<ReservationRefusal>) {
    with_limit_usage_refusal(limit, || {
        assert!(set_active_floor(floor));
        let result = encode(record, policy);
        if active_refused() {
            assert!(!reserve_active_required(0));
        }
        result
    })
}

fn observe(
    record: &TypeDeclaration,
    policy: &str,
    encode: Encode,
    expected: &str,
    paid: usize,
) -> Metrics {
    // The source, comparison wire and ledger predate this observation.
    let (((), heap), refused, used, first) = with_limit_usage_refusal(paid, || {
        measure(|| {
            let wire = encode(record, policy).unwrap();
            assert_eq!(wire.as_str(), expected);
            drop(wire);
        })
    });
    assert_eq!((refused, used, first), (false, paid, None));
    assert!(!heap.invalid && heap.live == 0);
    assert_eq!(heap.allocated, heap.freed);
    heap
}

fn compare(record: &TypeDeclaration, policy: &str) {
    let (wire, refused, paid, first) = run(record, policy, owned, usize::MAX, 0);
    assert!(!refused && first.is_none());
    let wire = wire.unwrap();
    let descriptor = source(record, policy).unwrap();
    let count = descriptor.keys.len();
    let before = observe(record, policy, owned, &wire, paid);
    let after = observe(record, policy, source_identity, &wire, paid);
    eprintln!("OPT3283 {policy} debit={paid} owned={before:?} borrowed={after:?}");
    assert_eq!(before.allocations, after.allocations + count + 1);
    assert_eq!(before.reallocations, after.reallocations);
    let word = std::mem::size_of::<usize>();
    let backing: usize = descriptor
        .keys
        .iter()
        .map(|key| (2 * word + key.field.as_str().len()).div_ceil(word) * word)
        .sum();
    assert_eq!(
        before.allocated - after.allocated,
        count * std::mem::size_of::<Key>() + backing
    );
    assert!(after.highwater <= before.highwater);

    // Probe each of the two consecutive wire-sized requests independently.
    let prefix = paid - 2 * wire.len();
    for floor in [0, 5] {
        for available in [
            0,
            prefix,
            prefix + wire.len() - 1,
            prefix + wire.len(),
            paid - 1,
            paid,
            paid + 1,
        ] {
            let limit = available + floor;
            let old = run(record, policy, owned, limit, floor);
            let new = run(record, policy, source_identity, limit, floor);
            assert_eq!(old, new);
            if available < paid {
                assert!(new.0.is_none() && new.1);
                let refusal = new.3.unwrap();
                assert_eq!(refusal.floor, floor);
                if available >= prefix {
                    assert_eq!(refusal.requested, wire.len());
                    assert_eq!(
                        new.2,
                        prefix + usize::from(available >= prefix + wire.len()) * wire.len()
                    );
                }
            } else {
                assert_eq!(new.0.as_ref(), Some(&wire));
                assert_eq!((new.1, new.2, new.3), (false, paid, None));
            }
        }
    }
}

fn wide() -> TypeDeclaration {
    let fields = (0..8)
        .map(|n| format!("@id(\"sort.é{n}\") f{n}:i64,"))
        .collect::<Vec<_>>()
        .join(" ");
    let text = format!(
        "module sort; @id(\"r\") record R {{ {fields} }} @id(\"main\") fn main()->i64 {{0}}"
    );
    crate::check(&text, "sort.spx").unwrap().types.remove(0)
}

#[test]
fn borrowed_source_sort_exact_wire_charges_and_release() {
    let record = wide();
    let mut keys = Vec::new();
    for n in (0..8).rev() {
        let direction = if n % 2 == 0 { "asc" } else { "desc" };
        keys.push(format!("f{n}:{direction}"));
        compare(&record, &keys.join(","));
    }

    let text = include_str!("../../../examples/shiftsim-typed-record-successor/src/request.spx");
    let start = &text[text.find(r#"@id("shiftsim.patient")"#).unwrap()..];
    let record = &start[..start.find("\n}").unwrap() + 2];
    let text = format!("module sample;\n{record}\n@id(\"main\") fn main()->i64 {{0}}");
    let program = crate::check(&text, "patient.spx").unwrap();
    compare(
        &program.types[0],
        "priority:asc,arrival:asc,id:asc,service:asc,deadline:asc",
    );
}

#[test]
fn borrowed_source_sort_rejects_bad_names_and_preserves_detached_ids() {
    let mut record = wide();
    for policy in [
        "",
        "f0",
        "f0:",
        "f0:ascending",
        "f0:asc,",
        "f0:asc,f0:desc",
        "f0:asc,no:desc",
        "f0:asc,f1:desc,f2:asc,f3:asc,f4:asc,f5:asc,f6:asc,f7:asc,f8:asc",
        "f0:asc,é:asc",
        "1f:asc",
        "f0:asc:asc",
        &"x".repeat(1025),
    ] {
        let old = run(&record, policy, owned, usize::MAX, 0);
        assert!(old.0.is_none() && !old.1);
        assert_eq!(old, run(&record, policy, source_identity, usize::MAX, 0));
        for encode in [owned as Encode, source_identity] {
            let (wire, heap) = measure(|| encode(&record, policy));
            assert!(wire.is_none());
            assert!(!heap.invalid && heap.live == 0);
            assert_eq!(heap.allocated, heap.freed);
        }
    }
    // A detached source can contain duplicate IDs or names. Preserve the
    // derivation's exact behavior without granting such a source authority.
    let TypeDeclarationKind::Record { fields } = &mut record.kind else {
        panic!()
    };
    fields[0].stable_id = "λ:\0a".into();
    fields[1].stable_id = fields[0].stable_id.clone();
    fields[2].name = fields[0].name.clone();
    let policy = "f1:desc,f0:asc";
    compare(&record, policy);
    let wire = owned(&record, policy).unwrap();
    assert!(wire.ends_with("2:5:λ:\0ad5:λ:\0aa"));
    assert_eq!(source_identity(&record, policy), Some(wire));
}
