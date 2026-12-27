//! Requested Rust backing through Drop, including realloc overlap. The AST,
//! declaration index and independent comparison wire predate each observation.
//! These are descriptor costs, not the peak of a whole Project validation.
use super::buffer;
use crate::ast::TypeDeclaration;
use crate::bounded_output::{reserve_active_required, with_limit_usage};
use crate::hir::{self, DeclarationId, DeclarationIndex, ResolvedType};
use crate::test_allocation_observer::{current_metrics, measure, Metrics};
use crate::vec_ops::{field_unique, field_update, sort_keys};

fn observed(ceiling: usize, work: impl FnOnce()) -> Metrics {
    let (((), metrics), refused, _) = with_limit_usage(ceiling, || measure(work));
    assert!(!refused && !metrics.invalid, "{metrics:?}");
    assert_eq!(metrics.live, 0, "{metrics:?}");
    assert_eq!(metrics.allocated, metrics.freed, "{metrics:?}");
    assert!(metrics.highwater > 0 && metrics.highwater <= metrics.allocated);
    assert!(metrics.allocated <= ceiling, "{metrics:?}");
    metrics
}

struct Operation<T> {
    name: &'static str,
    source: fn(&TypeDeclaration, &str) -> Option<T>,
    source_identity: fn(&TypeDeclaration, &str) -> Option<String>,
    encode: fn(&T) -> Option<String>,
    decode: fn(&str) -> Option<T>,
    replay: fn(&DeclarationIndex, &ResolvedType, &str) -> Option<T>,
}

const SORT: Operation<sort_keys::Descriptor> = Operation {
    name: sort_keys::NAME,
    source: sort_keys::source,
    source_identity: sort_keys::source_identity,
    encode: sort_keys::Descriptor::identity,
    decode: sort_keys::decode,
    replay: sort_keys::replay,
};
const UNIQUE: Operation<field_unique::Descriptor> = Operation {
    name: field_unique::NAME,
    source: field_unique::source,
    source_identity: field_unique::source_identity,
    encode: field_unique::Descriptor::identity,
    decode: field_unique::decode,
    replay: field_unique::replay,
};
const UPDATE: Operation<field_update::Descriptor> = Operation {
    name: field_update::NAME,
    source: field_update::source,
    source_identity: field_update::source_identity,
    encode: field_update::Descriptor::identity,
    decode: field_update::decode,
    replay: field_update::replay,
};

fn site<T: std::fmt::Debug + Eq>(
    record: &str,
    op: Operation<T>,
    selector: &str,
    expected_width: usize,
) -> usize {
    let source =
        format!("module measured;\n{record}\n@id(\"measured.main\") fn main() -> i64 {{ 0 }}\n");
    let program = crate::check(&source, "measured.spx").unwrap();
    let declaration = &program.types[0];
    let resolved = hir::resolve(&program).unwrap();
    let index = &resolved.declarations;
    let element = ResolvedType::Nominal {
        declaration: index
            .declaration_by_text(&declaration.stable_id)
            .unwrap()
            .id
            .clone(),
        arguments: vec![],
    };
    let (width, allocation) = measure(|| buffer(declaration, op.name, selector));
    assert_eq!(allocation, Metrics::default());
    assert_eq!(width, 4096);
    let (width, allocation) = measure(|| super::selected_buffer(declaration, op.name, selector));
    assert_eq!(allocation, Metrics::default());
    assert_eq!(width, expected_width);
    let ceiling = 8 * width;
    let build = || (op.source)(declaration, selector).unwrap();
    let expected = build();
    let wire = (op.encode)(&expected).unwrap();
    assert!(wire.capacity() <= width);

    observed(ceiling, || {
        let current = (op.source_identity)(declaration, selector).unwrap();
        assert_eq!(current, wire);
        assert!(current.capacity() <= width);
    });
    // Keep the historical construction and decode windows separate. The
    // latter starts with a complete wire and ends after the decoded Drop.
    let construction = observed(ceiling, || {
        let descriptor = build();
        let encoded = (op.encode)(&descriptor).unwrap();
        assert_eq!(encoded, wire);
    });
    let decode = observed(ceiling, || {
        let decoded = (op.decode)(&wire).unwrap();
        assert_eq!(decoded, expected);
    });
    // Also overlap construction, retained identity backing, test-only decode,
    // production replay (including selector reconstruction), and re-encoding.
    let joined = observed(ceiling, || {
        let original = build();
        let encoded = (op.encode)(&original).unwrap();
        let retained = DeclarationId::paid_borrowed(&encoded, |n| {
            reserve_active_required(n).then_some(()).ok_or(())
        })
        .unwrap();
        let decoded = (op.decode)(retained.as_str()).unwrap();
        let replayed = (op.replay)(index, &element, retained.as_str()).unwrap();
        let rebuilt = (op.encode)(&replayed).unwrap();
        assert_eq!(original, decoded);
        assert_eq!(decoded, replayed);
        assert_eq!(rebuilt, wire);
        let backing = retained.owned_allocation_bytes();
        assert!(backing <= width && rebuilt.capacity() <= width);
        assert!(current_metrics().live >= encoded.capacity() + rebuilt.capacity() + backing);
    });
    eprintln!(
        "{} {} selector={} wire={} width={width} construction={construction:?} decode={decode:?} joined={joined:?}",
        declaration.stable_id, op.name, selector.len(), wire.len()
    );
    wire.len()
}

#[test]
fn shiftsim_descriptor_construction_decode_and_replay_through_drop() {
    // Use the authored record slices without the surrounding Project's
    // imports, codec implementations or unrelated declarations.
    fn record<'a>(source: &'a str, marker: &str) -> &'a str {
        let start = &source[source.find(marker).unwrap()..];
        &start[..start.find("\n}").unwrap() + 2]
    }
    let patient = record(
        include_str!("../../../../examples/shiftsim-typed-record-successor/src/request.spx"),
        r#"@id("shiftsim.patient")"#,
    );
    let worker = record(
        include_str!("../../../../examples/shiftsim-typed-record-successor/src/model.spx"),
        r#"@id("shiftsim.worker")"#,
    );
    let order = "priority:asc,arrival:asc,id:asc,service:asc,deadline:asc";
    assert_eq!(site(patient, SORT, order, 1024), 409);
    assert_eq!(site(patient, UNIQUE, "id", 1024), 294);
    assert_eq!(site(worker, UPDATE, "free_at", 1024), 199);
}

#[test]
fn maximum_descriptor_inputs_round_trip_through_drop() {
    use std::fmt::Write;
    let mut record = format!("@id(\"{}\") record Wide {{\n", "r".repeat(64));
    let mut keys = Vec::new();
    for index in 0..8 {
        let id = format!("{}{}", "f".repeat(63), index);
        let width = if index == 0 { 256 } else { 103 };
        let name = format!("{}{}", "k".repeat(width - 1), index);
        writeln!(record, "@id(\"{id}\") {name}: string,").unwrap();
        keys.push(name);
    }
    record.push('}');
    let order = format!("{}:desc", keys.join(":desc,"));
    assert_eq!(order.len(), sort_keys::MAX_SELECTOR_BYTES);
    assert_eq!(keys[0].len(), field_unique::MAX_FIELD_BYTES);
    // The longest leaf spelling fills every field for sort and unique.
    // Update needs a Copy key and at least one other field that owns data.
    let copy = record.replace(": string,", ": usize,");
    for layout in [&record, &copy] {
        site(layout, SORT, &order, 4096);
        site(layout, UNIQUE, &keys[0], 4096);
    }
    let mixed = record.replacen(": string,", ": usize,", 1);
    site(&mixed, UPDATE, &keys[0], 4096);
}

#[test]
fn compact_descriptor_maximum_and_stale_all_field_replay_through_drop() {
    use std::fmt::Write;
    let mut record = format!("@id(\"{}\") record Small {{\n", "r".repeat(28));
    let mut names = Vec::new();
    for i in 0..5 {
        let name = format!("{}{}", "k".repeat(63), i);
        let id = format!("{}{}", "f".repeat(27), i);
        writeln!(record, "@id(\"{id}\") {name}: string,").unwrap();
        names.push(name);
    }
    record.push('}');
    let all = format!("{}:desc", names.join(":desc,"));
    assert_eq!(all.len(), 349);
    site(&record, SORT, &all, 1024);
    site(&record, UNIQUE, &names[0], 1024);
    site(
        &record.replacen(": string,", ": usize,", 1),
        UPDATE,
        &names[0],
        1024,
    );
    site(&record.replace(": string,", ": usize,"), SORT, &all, 1024);

    let source = format!("module stale;\n{record}\n@id(\"stale.main\") fn main() -> i64 {{ 0 }}\n");
    let program = crate::check(&source, "stale.spx").unwrap();
    let row = &program.types[0];
    let one = format!("{}:asc", names[0]);
    assert_eq!(super::selected_buffer(row, sort_keys::NAME, &one), 1024);
    let resolved = hir::resolve(&program).unwrap();
    let index = &resolved.declarations;
    let element = ResolvedType::Nominal {
        declaration: index
            .declaration_by_text(&row.stable_id)
            .unwrap()
            .id
            .clone(),
        arguments: vec![],
    };
    // Valid keys force reconstruction of all five names before a stale
    // element identity fails equality. Incoming wire bytes stay independent.
    let mut descriptor = sort_keys::source(row, &all).unwrap();
    descriptor.element.push('!');
    let stale = descriptor.identity().unwrap();
    observed(8 * 1024, || {
        assert!(sort_keys::replay(index, &element, &stale).is_none());
    });
}
