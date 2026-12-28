use super::*;
use crate::test_allocation_observer::measure;

#[test]
fn compact_descriptor_covers_only_bounded_names_fields_ids_and_selectors() {
    assert_eq!(
        (SMALL_ELEMENT, SMALL_LAYOUT, SMALL_SORT, SMALL_SELECTOR),
        (42, 276, 507, 349)
    );
    let source = r#"module shapes;
@id("rows.r") record R {
    @id("rows.s") text: string,
    @id("rows.n") count: i64,
}
@id("rows.anchor") fn anchor() -> i64 { 0 }
"#;
    let mut row = crate::parse(source, "shapes.spx").unwrap().types.remove(0);
    let price = |row: &TypeDeclaration, op: &str, selector: &str, expected| {
        let ((old, new), heap) = measure(|| {
            (
                buffer(row, op, selector),
                selected_buffer(row, op, selector),
            )
        });
        assert_eq!(heap, Default::default());
        assert_eq!(
            old,
            if expected == COMPACT {
                BUFFER
            } else {
                expected
            }
        );
        assert_eq!(new, expected);
    };
    for bad in [
        "",
        "text",
        "text:asc,",
        "x:asc",
        "text:asc,text:desc",
        "text:a",
    ] {
        price(&row, sort_keys::NAME, bad, sort_keys::MAX_DESCRIPTOR_BYTES);
    }
    price(&row, "other", "text", sort_keys::MAX_DESCRIPTOR_BYTES);
    price(
        &row,
        field_update::NAME,
        "text",
        sort_keys::MAX_DESCRIPTOR_BYTES,
    );
    price(
        &row,
        field_unique::NAME,
        "text:asc",
        sort_keys::MAX_DESCRIPTOR_BYTES,
    );
    let one = |r: &TypeDeclaration, expected| price(r, sort_keys::NAME, "count:asc", expected);
    row.stable_id = "é".repeat(14);
    one(&row, COMPACT);
    row.stable_id.push('x');
    one(&row, BUFFER);
    row.stable_id.pop();
    fn fields(row: &mut TypeDeclaration) -> &mut Vec<FieldDeclaration> {
        let TypeDeclarationKind::Record { fields } = &mut row.kind else {
            unreachable!()
        };
        fields
    }
    // Even the unselected last field controls stale replay capacity.
    for i in 2..5 {
        let mut next = fields(&mut row)[0].clone();
        next.name = format!("{}{}", "x".repeat(63), i);
        next.stable_id = format!("{}{}", "f".repeat(27), i);
        fields(&mut row).push(next);
    }
    one(&row, COMPACT);
    fields(&mut row)[4].stable_id.push('x');
    one(&row, BUFFER);
    fields(&mut row)[4].stable_id.pop();
    fields(&mut row)[4].name.push('x');
    one(&row, BUFFER);
    fields(&mut row)[4].name.pop();
    let mut sixth = fields(&mut row)[0].clone();
    sixth.stable_id = "sixth".into();
    sixth.name = "sixth".into();
    fields(&mut row).push(sixth);
    one(&row, BUFFER);
    fields(&mut row)[5].explicit_id = false;
    one(&row, sort_keys::MAX_DESCRIPTOR_BYTES);
}
