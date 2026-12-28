use super::*;
#[test]
fn repeated_scalar_and_borrowed_field_reads_exhaust_no_owning_budget() {
    let source = include_str!("../../../tests/fixtures/scoped-vec-field-reads.spx");
    let program = hir::resolve(&crate::check(source, "scoped.spx").unwrap()).unwrap();
    let entry = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == "app.main")
        .unwrap();
    let admitted = program
        .functions
        .iter()
        .map(|f| (f.id.as_str(), f))
        .collect();
    let (outcome, _, _, usage) = evaluate_resolved_entry_with_utf8_budget(
        entry,
        &[],
        &admitted,
        &program,
        1_000_000,
        false,
        Utf8MaterializationBudget::Fixed {
            used_materializations: MAX_OWNED_UTF8_LOGICAL_ALLOCATIONS - 1,
            used_bytes: MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES - 3,
        },
    );
    assert!(matches!(outcome, Ok(Value::Int(42))), "{outcome:?}");
    assert_eq!(
        usage,
        (
            MAX_OWNED_UTF8_LOGICAL_ALLOCATIONS,
            MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES
        )
    );
}

const ROWS: &str = r#"module rows.sum;

@id("rows.item")
record Item {
    @id("rows.item.name")
    name: string,
    @id("rows.item.count")
    count: i64,
    @id("rows.item.price")
    price: i64,
}

@id("app.main")
fn main() -> i64
{
    let mut items: Vec<Item> = vec_with_capacity<Item>(8usize);
    for i in 0..5 {
        let item = Item { name: string_from_i64(i), count: i, price: i * i };
        items = vec_push<Item>(items, item);
    }
    let mut total = 0;
    for borrow item in items {
        if item.count > 1 {
            total = total + item.count * item.price;
        }
        if string_len(string_from_str(item.name)) == 1 { total = total + 1; }
    }
    total
}
"#;

/// The values, the statuses and the steps are those of a compiler that asked the
/// declarations at every read.
#[test]
fn repeated_reads_keep_their_values_steps_and_failures() {
    let read_past_the_end = "    items[7].count\n}\n";
    let mut cases = vec![
        (ROWS.to_owned(), Some(104), 318),
        (ROWS.replace("    total\n}\n", read_past_the_end), None, 319),
    ];
    // Operations that read the text where the row has it.
    let names = "    let mut names: Map<string, i64> = map_new(4);
    names = map_add(names, \"3\", 1);
    let mut total = 0;";
    for (condition, expected, steps) in [
        ("item.name == \"3\"", Some(100), 294),
        ("\"3\" != item.name", Some(103), 303),
        ("item.name == items[4].name", Some(100), 299),
        ("item.name == items[7].name", None, 154),
        ("string_from_str(item.name) == \"3\"", Some(100), 304),
        (
            "string_contains(string_from_str(item.name), \"3\")",
            Some(100),
            309,
        ),
        (
            "string_compare(string_from_str(item.name), string_from_str(items[2].name)) < 0",
            Some(101),
            337,
        ),
        ("str_len_bytes(item.name) == 1", Some(104), 316),
        ("names.contains_key(item.name)", Some(100), 304),
        ("names.get_or(item.name, 9) == 9", Some(103), 328),
    ] {
        let source = ROWS
            .replace("string_len(string_from_str(item.name)) == 1", condition)
            .replace("    let mut total = 0;", names);
        cases.push((source, expected, steps));
    }
    for (source, expected, steps) in cases {
        let program = hir::resolve(&crate::check(&source, "rows.spx").unwrap()).unwrap();
        let functions = program.functions.iter();
        let admitted = functions.map(|f| (f.id.as_str(), f)).collect();
        let (outcome, used, _, _) = evaluate_resolved_entry_with_utf8_budget(
            program
                .functions
                .iter()
                .find(|f| f.id.as_str() == "app.main")
                .unwrap(),
            &[],
            &admitted,
            &program,
            1_000_000,
            false,
            Utf8MaterializationBudget::UnlimitedLegacy,
        );
        match (outcome, expected) {
            (Ok(Value::Int(value)), Some(expected)) => assert_eq!(value, expected),
            (Err(Flow::Failure(status)), None) => {
                assert_eq!((status.domain_id(), status.code()), ("semaprax.vec.v1", 2));
            }
            (outcome, _) => panic!("{outcome:?}"),
        }
        assert_eq!(used, steps);
    }
}

/// The check of later reads refuses every row that the full check refuses.
#[test]
fn a_forged_row_is_refused_by_both_checks() {
    let program = hir::resolve(&crate::check(ROWS, "rows.spx").unwrap()).unwrap();
    let id = |text: &str| hir::DeclarationId::new(text);
    let item = id("rows.item");
    let element = ResolvedType::Nominal {
        declaration: item.clone(),
        arguments: Vec::new(),
    };
    let fields = program.declarations.record_fields(&item).unwrap();
    let read = FieldRead::of(
        &program.declarations,
        &element,
        &id("rows.item.price"),
        false,
    )
    .unwrap();
    let genuine = || OwnedRecordValue {
        record: item.clone(),
        fields: FieldMap::from([
            (id("rows.item.name"), Value::String("a".to_owned())),
            (id("rows.item.count"), Value::Int(1)),
            (id("rows.item.price"), Value::Int(2)),
        ]),
    };
    let price = id("rows.item.price");
    let mut other_record = genuine();
    other_record.record = id("rows.other");
    let mut missing = genuine();
    missing.fields.remove(&price);
    let mut renamed = genuine();
    renamed.fields.remove(&price);
    renamed.fields.insert(id("rows.item.cost"), Value::Int(2));
    let mut additional = genuine();
    additional
        .fields
        .insert(id("rows.item.cost"), Value::Int(2));
    let mut mistyped = genuine();
    mistyped.fields.insert(price, Value::Usize(2));
    for (row, admitted) in [
        (genuine(), true),
        (other_record, false),
        (missing, false),
        (renamed, false),
        (additional, false),
        (mistyped, false),
    ] {
        assert_eq!(
            owned_vec::record_matches_fields(&program.declarations, &row, &item, fields),
            admitted
        );
        assert_eq!(read.value(&row) == Some(&Value::Int(2)), admitted);
        let row = Value::Record(Arc::new(row));
        assert_eq!(
            owned_vec::element_value_matches_type(&program.declarations, &row, &element),
            admitted
        );
    }
}
