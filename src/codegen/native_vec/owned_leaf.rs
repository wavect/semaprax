//! Private compact owning rows. Descriptor identity is emitted from checked HIR.
use crate::hir::{ResolvedProgram, ResolvedType};

pub(in crate::codegen) struct Layout {
    pub(in crate::codegen) symbol: String,
    pub(in crate::codegen) kinds: Vec<u32>,
    pub(in crate::codegen) offsets: Vec<u32>,
    pub(in crate::codegen) stride: u32,
    capacity: u64,
    pub(in crate::codegen) tag: u32,
    identity: String,
}

/// Kinds above this one are nested-vector rows of scalar `kind - ROW_KIND`.
pub(in crate::codegen) const ROW_KIND: u32 = 16;

/// The kind of a vector in a field whose elements own texts.
const OWNER_KIND: u32 = ROW_KIND + 9;

/// The scalar tag of a nested vector's row type.
pub(in crate::codegen) fn row_tag(row: &ResolvedType) -> Option<u32> {
    if !crate::vec_ops::resolved_copy_vec(row) {
        return None;
    }
    Some(match crate::vec_ops::nested::resolved_cell(row) {
        ResolvedType::I64 => 1,
        ResolvedType::I32 => 2,
        ResolvedType::U8 => 3,
        ResolvedType::Usize => 4,
        ResolvedType::Char => 5,
        ResolvedType::F32 => 6,
        ResolvedType::F64 => 7,
        ResolvedType::Bool => 8,
        _ => return None,
    })
}

/// Row storage is spliced into the leaf runtime only for programs that use a
/// nested vector, so every other program keeps its exact runtime text.
fn with_rows(runtime: &str) -> String {
    let mut runtime = runtime.to_owned();
    for (before, after, count) in [
        ("width = kind == 10 ? 16 : 8;", "width = spx_leaf_width(kind);", 1),
        ("other = d->kinds[j] == 10 ? 16 : 8;", "other = spx_leaf_width(d->kinds[j]);", 1),
        ("if (!kind || kind > 10 ||", "if (!kind || (kind > 10 && (kind < 17 || kind > 24)) ||", 1),
        (
            "static __attribute__((unused)) spx_leaf_storage_v1 *spx_leaf_storage(",
            include_str!("row_storage.c"),
            1,
        ),
        (
            "        if (d->kinds[k] == 10) { spx_bytes_v1 value; memcpy(&value, p, sizeof(value)); spx_bytes_drop(&value); }\n    }\n    memset(row, 0, d->stride);",
            "        if (d->kinds[k] == 10) { spx_bytes_v1 value; memcpy(&value, p, sizeof(value)); spx_bytes_drop(&value); }\n        if (d->kinds[k] > 16) { spx_leaf_row_v1 value; memcpy(&value, p, sizeof(value)); free(value.ptr); }\n    }\n    memset(row, 0, d->stride);",
            1,
        ),
    ] {
        assert_eq!(runtime.matches(before).count(), count, "nested Vec runtime anchor changed");
        let mut after = after.to_owned();
        if before.starts_with("static") {
            after.push_str(before);
        }
        runtime = runtime.replace(before, &after);
    }
    runtime.push_str(include_str!("rows.c"));
    runtime
}

/// What a record that owns a vector adds to the runtime of [`with_rows`]: a
/// wider row, and a copy of the bare payload of each such field.
fn with_row_fields(mut runtime: String) -> String {
    for (before, after) in [
        ("d->stride > 128", "d->stride > 192"),
        (
            "static __attribute__((unused)) spx_status_token spx_leaf_clone(\n",
            "/* Replaces a bare payload by a copy of the same length and capacity. */\nstatic __attribute__((unused)) bool spx_leaf_payload_copy(spx_leaf_row_v1 *row) {\n    if (!row->capacity) return true;\n    spx_bytes_v1 *copy = calloc((size_t)row->capacity, sizeof(uint64_t));\n    if (!copy) return false;\n    if (row->len) memcpy(copy, row->ptr, (size_t)row->len * sizeof(uint64_t));\n    row->ptr = copy;\n    return true;\n}\nstatic __attribute__((unused)) spx_status_token spx_leaf_clone(\n",
        ),
        (
            "        } else {\n            spx_bytes_v1 value; memcpy(&value, from, sizeof(value)); spx_bytes_require_valid(value);\n            spx_bytes_v1 copy = {0};",
            "        } else if (kind > 16) {\n            spx_leaf_row_v1 value; memcpy(&value, from, sizeof(value));\n            if (!spx_leaf_payload_copy(&value)) goto allocation_failure;\n            memcpy(to, &value, sizeof(value));\n        } else {\n            spx_bytes_v1 value; memcpy(&value, from, sizeof(value)); spx_bytes_require_valid(value);\n            spx_bytes_v1 copy = {0};",
        ),
        (
            "            if (d->kinds[k] == 10) { spx_bytes_v1 value; memcpy(&value, p, sizeof(value)); spx_bytes_drop(&value); }\n        }\n        memset(out, 0, d->stride); return failure;",
            "            if (d->kinds[k] == 10) { spx_bytes_v1 value; memcpy(&value, p, sizeof(value)); spx_bytes_drop(&value); }\n            if (d->kinds[k] > 16) { spx_leaf_row_v1 value; memcpy(&value, p, sizeof(value)); free(value.ptr); }\n        }\n        memset(out, 0, d->stride); return failure;",
        ),
    ] {
        assert_eq!(
            runtime.matches(before).count(),
            1,
            "Vec field runtime anchor changed"
        );
        runtime = runtime.replace(before, after);
    }
    runtime.push_str(include_str!("row_fields.c"));
    runtime
}

/// What a vector of texts in a row adds to the runtime of [`with_row_fields`]: its
/// payload is the storage of a leaf Vec, released and copied text by text.
fn with_owner_rows(mut runtime: String) -> String {
    let drop_row = "static __attribute__((unused)) void spx_leaf_drop_row(";
    let clone = "/* Replaces a bare payload by a copy of the same length and capacity. */\n";
    let (ends, copies) = include_str!("owner_rows.c")
        .split_once("/* Replaces such a payload")
        .expect("release and copy of the owners in a row");
    for (before, after, count) in [
        (
            "(kind < 17 || kind > 24)",
            "(kind < 17 || kind > 25)".to_owned(),
            1,
        ),
        (
            "free(value.ptr); }",
            "spx_leaf_payload_drop(d->kinds[k], value); }".to_owned(),
            2,
        ),
        (drop_row, format!("{ends}{drop_row}"), 1),
        (
            clone,
            format!("/* Replaces such a payload{copies}{clone}"),
            1,
        ),
        (
            "if (!spx_leaf_payload_copy(&value)) goto",
            "if (!(kind == 25 ? spx_leaf_rows_copy(&value) : spx_leaf_payload_copy(&value))) goto"
                .to_owned(),
            1,
        ),
        (
            "d->kinds[k] - 16",
            "(d->kinds[k] == 25 ? 12 : d->kinds[k] - 16)".to_owned(),
            2,
        ),
    ] {
        assert_eq!(
            runtime.matches(before).count(),
            count,
            "owner row runtime anchor changed"
        );
        runtime = runtime.replace(before, &after);
    }
    runtime
}

pub(in crate::codegen) fn program_uses_field_reads(program: &ResolvedProgram) -> bool {
    if crate::vec_ops::field_update::uses(program)
        || crate::vec_ops::sort_keys::uses(program)
        || crate::vec_ops::field_unique::uses(program)
        || crate::vec_ops::string_slot::resolved_uses(program)
        || crate::hir::row_loan::program_uses(program)
    {
        return true;
    }
    program
        .functions
        .iter()
        .chain(program.function_instances.iter().map(|i| &i.function))
        .any(|function| {
            std::iter::once(&function.body)
                .chain(&function.requires)
                .chain(&function.ensures)
                .any(crate::vec_field::expression_uses)
        })
}

pub(in crate::codegen) fn layout(
    program: &ResolvedProgram,
    element: &ResolvedType,
) -> Option<Layout> {
    let admitted = crate::hir::owned_leaf_collection::layout(&program.declarations, element)?;
    let legacy = crate::hir::owned_record_collection::is_admitted_owned_record_collection_element(
        &program.declarations,
        element,
    );
    let symbol = if *element == ResolvedType::String {
        "spx_leaf_string_v1".to_owned()
    } else if let Some(tag) = row_tag(element) {
        format!("spx_leaf_row_{tag}_v1")
    } else {
        format!(
            "{}_leaf_v1",
            super::super::native_emit::c_record_symbol(element)
        )
    };
    let types: Vec<_> = admitted.fields.map_or_else(
        || vec![element.clone()],
        |f| f.iter().map(|f| f.ty.clone()).collect(),
    );
    let mut offsets = Vec::with_capacity(types.len());
    let mut kinds = Vec::with_capacity(types.len());
    let mut stride = 0;
    let mut legacy_owner = 0;
    for ty in types {
        let kind = match ty {
            ResolvedType::I64 => 1,
            ResolvedType::I32 => 2,
            ResolvedType::U8 => 3,
            ResolvedType::Usize => 4,
            ResolvedType::Char => 5,
            ResolvedType::F32 => 6,
            ResolvedType::F64 => 7,
            ResolvedType::Bool => 8,
            ResolvedType::String => 9,
            ResolvedType::Bytes => 10,
            // A row stores its bare payload; the kind also names its scalar.
            // The words of a vector of Copy records have the tag of `i64`.
            _ => {
                use crate::hir::owned_leaf_collection::{owner_rows, record_rows};
                let index = &program.declarations;
                if owner_rows(index, &ty).is_some() {
                    OWNER_KIND
                } else {
                    let tag = record_rows(index, &ty).map(|_| 1);
                    ROW_KIND + tag.or_else(|| row_tag(&ty))?
                }
            }
        };
        kinds.push(kind);
        offsets.push(if legacy {
            if kind == 10 {
                let offset = legacy_owner * 16;
                legacy_owner += 1;
                offset
            } else {
                32
            }
        } else {
            stride
        });
        stride += match kind {
            10 => 16,
            kind if kind > ROW_KIND => 24,
            _ => 8,
        };
    }
    let mut identity = element.identity_key();
    if let Some(fields) = admitted.fields {
        for f in fields {
            identity.push('|');
            identity.push_str(f.id.as_str());
            identity.push(':');
            identity.push_str(&f.ty.identity_key());
        }
    }
    Some(Layout {
        symbol,
        kinds,
        offsets,
        stride,
        capacity: admitted.capacity(),
        tag: if legacy { 10 } else { 12 },
        identity,
    })
}

pub(super) fn emit_runtime(output: &mut impl super::super::COutput, program: &ResolvedProgram) {
    let field_reads = program_uses_field_reads(program);
    output.push_str(super::ROW_SORT);
    let row_fields = crate::vec_ops::nested::resolved_uses_fields(program);
    let runtime = if row_fields {
        let runtime = with_row_fields(with_rows(include_str!("owned_leaf.c")));
        if crate::vec_ops::nested::resolved_uses_owners(program) {
            with_owner_rows(runtime)
        } else {
            runtime
        }
    } else if crate::vec_ops::nested::resolved_uses(program) {
        with_rows(include_str!("owned_leaf.c"))
    } else {
        include_str!("owned_leaf.c").to_owned()
    };
    if field_reads {
        // Additive programs bind tag-10 descriptors at construction. Keep the
        // legacy runtime text and context layout exact for all older programs.
        let anchor = "    return e;\n}";
        assert_eq!(runtime.matches(anchor).count(), 1);
        output.push_str(&runtime.replacen(anchor,
            "    if (d->tag == 10 && e->owned_leaf_layout != d)\n        spx_runtime_invariant_failure(\"legacy owned record descriptor mismatch\");\n    return e;\n}", 1));
        output.push_str(include_str!("legacy_field.c"));
    } else {
        output.push_str(&runtime);
    }
    if crate::vec_ops::sort_keys::uses(program) {
        output.push_str(include_str!("owned_sort_keys.c"));
    }
    if crate::vec_ops::field_update::uses(program) {
        output.push_str(include_str!("field_update.c"));
    }
    let mut layouts = std::collections::BTreeMap::new();
    for f in program
        .functions
        .iter()
        .chain(program.function_instances.iter().map(|i| &i.function))
    {
        for root in std::iter::once(&f.body)
            .chain(f.requires.iter())
            .chain(f.ensures.iter())
        {
            let mut pending = vec![root];
            while let Some(expression) = pending.pop() {
                let element = match &expression.kind {
                    crate::hir::ResolvedExprKind::VecFieldRead { element, .. } => Some(element),
                    crate::hir::ResolvedExprKind::RowLoan { loan, .. } => Some(&loan.element),
                    _ => None,
                };
                if let Some(l) = element.and_then(|element| layout(program, element)) {
                    layouts.insert(l.symbol.clone(), l);
                }
                if field_reads {
                    if let crate::hir::ResolvedExprKind::Closure { body, .. } = &expression.kind {
                        pending.push(body);
                    }
                }
                crate::hir::push_resolved_expression_children_in_authored_order(
                    expression,
                    &mut pending,
                );
            }
            crate::hir::visit_resolved_calls(root, &mut |_, _, arguments| {
                for element in arguments {
                    if let Some(l) = layout(program, element) {
                        layouts.insert(l.symbol.clone(), l);
                    }
                }
            });
        }
    }
    for l in layouts.into_values() {
        let kinds = l
            .kinds
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let offsets = l
            .offsets
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let identity = super::super::native_emit::c_string(&l.identity);
        output.push_str(&format!("static __attribute__((unused)) const spx_leaf_layout_v1 {} = {{ .count = {}, .stride = {}, .capacity = {}, .tag = {}, .kinds = {{ {kinds} }}, .offsets = {{ {offsets} }}, .identity = \"{identity}\" }};\n", l.symbol, l.kinds.len(), l.stride, l.capacity, l.tag));
    }
}
