//! Per-buffer forecast for a uniquely resolved source record. No HIR or wire
//! value can establish eligibility. See docs/DESCRIPTOR-FORECAST-V1.md.
use crate::ast::{FieldDeclaration, Type, TypeDeclaration, TypeDeclarationKind};
use crate::vec_ops::{field_unique, field_update, sort_keys};

const BUFFER: usize = 4096;
const ID: usize = 64;
const FIELDS: usize = 8;

// One decimal byte count followed by ':' and the unescaped UTF-8 bytes.
const fn part(bytes: usize) -> usize {
    assert!(bytes < 1000);
    let digits = if bytes < 10 {
        1
    } else if bytes < 100 {
        2
    } else {
        3
    };
    bytes + 1 + digits
}

const ELEMENT: usize = "nominal:".len() + part(ID) + ":0:".len();
const LAYOUT: usize =
    part("owned-record".len()) + part(ELEMENT) + 21 + FIELDS * (part(ID) + part("string".len()));
const SORT: usize =
    sort_keys::PREFIX.len() + part(ELEMENT) + part(LAYOUT) + 2 + FIELDS * (part(ID) + 1);
const FIELD_TAIL: usize = part(ELEMENT) + part(LAYOUT) + part(ID);

const _: () = {
    assert!(field_unique::PREFIX.len() + FIELD_TAIL <= SORT);
    assert!(field_update::PREFIX.len() + FIELD_TAIL <= SORT);
    assert!(2 * SORT <= BUFFER);
    assert!(2 * (field_unique::MAX_FIELD_BYTES + ":asc".len()) <= BUFFER);
    assert!(2 * sort_keys::MAX_SELECTOR_BYTES <= BUFFER);
    assert!(FIELDS * std::mem::size_of::<sort_keys::Key>() <= BUFFER);
    assert!(BUFFER <= sort_keys::MAX_DESCRIPTOR_BYTES);
};

/// The caller binds the exact operand type to its unique authored declaration
/// and checks the call shape. Returning a price never authorizes a call.
pub(super) fn buffer(declaration: &TypeDeclaration, operation: &str, selector: &str) -> usize {
    if covered(declaration, operation, selector) {
        BUFFER
    } else {
        sort_keys::MAX_DESCRIPTOR_BYTES
    }
}

fn identity(id: &str) -> bool {
    !id.is_empty() && id.len() <= ID
}

fn covered(declaration: &TypeDeclaration, operation: &str, selector: &str) -> bool {
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return false;
    };
    if !declaration.explicit_id
        || !identity(&declaration.stable_id)
        || !field_unique::literal(&declaration.name)
        || !declaration.type_parameters.is_empty()
        || !declaration.invariants().is_empty()
        || !(1..=FIELDS).contains(&fields.len())
        || !crate::hir::DeclarationId::shared_backing_bytes(SORT).is_some_and(|n| n <= BUFFER)
    {
        return false;
    }
    // Even a rejected wire can select every field in a different order
    // before resolve tests the reconstructed literal against MAX_SELECTOR_BYTES.
    let mut replay = 0;
    for (i, field) in fields.iter().enumerate() {
        if !field.explicit_id
            || !identity(&field.stable_id)
            || field.stable_id == declaration.stable_id
            || !field_unique::literal(&field.name)
            || fields[..i]
                .iter()
                .any(|old| old.name == field.name || old.stable_id == field.stable_id)
            || !(matches!(field.ty, Type::String | Type::Bytes)
                || crate::vec_ops::ast_element_is_admitted(&field.ty))
        {
            return false;
        }
        replay += field.name.len() + ",:desc".len();
    }
    if replay > BUFFER / 2 {
        return false;
    }
    let owned = crate::source_verify::owned_leaf_declaration_admitted(declaration, &|_| false);
    if !owned && !crate::source_verify::copy_record_declaration_admitted(declaration) {
        return false;
    }
    if operation == sort_keys::NAME {
        return sort_selector(fields, selector);
    }
    let Some(key) = fields.iter().find(|field| field.name == selector) else {
        return false;
    };
    match operation {
        field_unique::NAME => {
            let legacy =
                fields.len() == 3 && fields.iter().filter(|f| f.ty == Type::Bytes).count() == 2;
            !legacy && field_unique::source_key(&key.ty)
        }
        field_update::NAME => owned && crate::vec_ops::ast_element_is_admitted(&key.ty),
        _ => false,
    }
}

// Matching an admitted name supplies the identifier check. The bit set
// rejects repeats even when they request different directions.
fn sort_selector(fields: &[FieldDeclaration], selector: &str) -> bool {
    if selector.len() > sort_keys::MAX_SELECTOR_BYTES {
        return false;
    }
    let mut seen = 0u8;
    for item in selector.split(',') {
        let Some((name, "asc" | "desc")) = item.split_once(':') else {
            return false;
        };
        let Some(index) = fields.iter().position(|field| field.name == name) else {
            return false;
        };
        let bit = 1u8 << index;
        if seen & bit != 0 {
            return false;
        }
        seen |= bit;
    }
    true
}

// Compact descriptor tier (#3357). Keep the original predicate and price as
// the first gate, including its whole-record test for stale replay selectors.
const COMPACT: usize = 1024;
const SMALL_FIELDS: usize = 5;
const SMALL_ID: usize = 28;
const SMALL_NAME: usize = 64;
const SMALL_ELEMENT: usize = "nominal:".len() + part(SMALL_ID) + ":0:".len();
const SMALL_LAYOUT: usize = part("owned-record".len())
    + part(SMALL_ELEMENT)
    + 21
    + SMALL_FIELDS * (part(SMALL_ID) + part("string".len()));
const SMALL_SORT: usize = sort_keys::PREFIX.len()
    + part(SMALL_ELEMENT)
    + part(SMALL_LAYOUT)
    + 2
    + SMALL_FIELDS * (part(SMALL_ID) + 1);
const SMALL_SELECTOR: usize = SMALL_FIELDS * (SMALL_NAME + ",:desc".len()) - 1;

const _: () = {
    let tail = part(SMALL_ELEMENT) + part(SMALL_LAYOUT) + part(SMALL_ID);
    assert!(field_unique::PREFIX.len() + tail <= SMALL_SORT);
    assert!(field_update::PREFIX.len() + tail <= SMALL_SORT);
    assert!(2 * SMALL_SORT <= COMPACT);
    assert!(2 * SMALL_SELECTOR <= COMPACT);
    assert!(2 * (SMALL_NAME + ":asc".len()) <= COMPACT);
    assert!(SMALL_FIELDS * std::mem::size_of::<sort_keys::Key>() <= COMPACT);
    assert!(COMPACT <= BUFFER);
};

pub(super) fn selected_buffer(
    declaration: &TypeDeclaration,
    operation: &str,
    selector: &str,
) -> usize {
    let prior = buffer(declaration, operation, selector);
    if prior != BUFFER || !super::compact_enabled() {
        return prior;
    }
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return prior;
    };
    // A stale sort can name every distinct field before the layout mismatch
    // is detected. Check all names and IDs, not just the selected fields.
    if fields.len() > SMALL_FIELDS
        || declaration.stable_id.len() > SMALL_ID
        || selector.len() > SMALL_SELECTOR
        || fields
            .iter()
            .any(|field| field.name.len() > SMALL_NAME || field.stable_id.len() > SMALL_ID)
        || !crate::hir::DeclarationId::shared_backing_bytes(SMALL_SORT)
            .is_some_and(|bytes| bytes <= COMPACT)
    {
        return prior;
    }
    COMPACT
}
#[cfg(test)]
#[path = "descriptor_bound/compact_tests.rs"]
mod compact_tests;
// End compact descriptor tier.

#[cfg(test)]
#[path = "descriptor_bound/physical_tests.rs"]
mod physical_tests;

#[cfg(test)]
mod tests {
    use super::{
        buffer, field_unique, field_update, sort_keys, FieldDeclaration, Type, TypeDeclaration,
        TypeDeclarationKind, BUFFER, ELEMENT, FIELDS, FIELD_TAIL, LAYOUT, SORT,
    };
    use crate::test_allocation_observer::measure;
    use sort_keys::MAX_DESCRIPTOR_BYTES as FULL;

    fn row() -> TypeDeclaration {
        let source = r#"module rows;
@id("rows.r") record R {
    @id("rows.s") text: string,
    @id("rows.n") count: i64,
}
@id("rows.anchor") fn anchor() -> i64 { 0 }
"#;
        crate::parse(source, "rows.spx").unwrap().types.remove(0)
    }

    fn fields(row: &mut TypeDeclaration) -> &mut Vec<FieldDeclaration> {
        let TypeDeclarationKind::Record { fields } = &mut row.kind else {
            unreachable!()
        };
        fields
    }

    fn price(row: &TypeDeclaration, operation: &str, selector: &str, expected: usize) {
        let (actual, allocations) = measure(|| buffer(row, operation, selector));
        assert_eq!(allocations, Default::default());
        assert_eq!(actual, expected);
    }

    #[test]
    fn descriptor_bound_wire_widths_and_utf8_cutoffs() {
        assert_eq!((ELEMENT, LAYOUT, SORT), (78, 717, 1368));
        assert_eq!(field_update::PREFIX.len() + FIELD_TAIL, 894);
        let mut r = row();
        r.stable_id = "é".repeat(32);
        fields(&mut r)[0].stable_id = "🙂".repeat(16);
        price(&r, sort_keys::NAME, "text:desc,count:asc", BUFFER);
        r.stable_id.push('x');
        price(&r, sort_keys::NAME, "count:asc", FULL);
        r.stable_id.pop();
        fields(&mut r)[0].stable_id.push('x');
        price(&r, field_update::NAME, "count", FULL);
    }

    #[test]
    fn descriptor_bound_rejects_uncertain_or_ineligible_layouts() {
        let mut r = row();
        for bad in [
            "",
            "text",
            "text:asc,",
            "x:asc",
            "text:asc,text:desc",
            "text:a",
        ] {
            price(&r, sort_keys::NAME, bad, FULL);
        }
        price(&r, "other", "count", FULL);
        price(&r, field_update::NAME, "text", FULL);
        price(&r, field_update::NAME, "count", BUFFER);
        price(&r, field_unique::NAME, "text", BUFFER);
        price(&r, field_unique::NAME, "count:asc", FULL);
        fields(&mut r)[0].ty = Type::F32;
        price(&r, field_unique::NAME, "text", FULL);
        price(&r, field_update::NAME, "count", FULL);
        price(&r, sort_keys::NAME, "count:asc", BUFFER);
        fields(&mut r)[0].explicit_id = false;
        price(&r, sort_keys::NAME, "count:asc", FULL);
        fields(&mut r)[0].explicit_id = true;
        fields(&mut r)[0].stable_id = "rows.n".into();
        price(&r, sort_keys::NAME, "count:asc", FULL);
        fields(&mut r)[0].stable_id = "rows.s".into();
        fields(&mut r)[0].name = "count".into();
        price(&r, sort_keys::NAME, "count:asc", FULL);
    }

    #[test]
    fn descriptor_bound_replay_includes_fields_absent_from_the_selector() {
        let mut r = row();
        let items = fields(&mut r);
        let seed = items[0].clone();
        items.resize(FIELDS, seed);
        for (i, field) in items.iter_mut().enumerate() {
            field.name = format!("{}{}", "a".repeat(249), i);
            field.stable_id = format!("rows.f{i}");
        }
        let one = format!("{}:asc", items[0].name);
        // All eight names plus eight worst-case direction separators fit
        // exactly. A stale wire could mention the last name too.
        price(&r, sort_keys::NAME, &one, BUFFER);
        fields(&mut r)[7].name.push('x');
        price(&r, sort_keys::NAME, &one, FULL);
    }
}
