//! Native lowering for String Collections v1 (`docs/STRING-COLLECTIONS-V1.md`).
//!
//! A `Map<string, i64>` is one heap carrier, `spx_map_v1 *`, holding its
//! entries sorted by ascending bytewise key order. Keys are owned
//! length-delimited strings the map copies on insertion, so every key operand
//! stays borrowed. `map_add` and `map_set` receive the map through the call's
//! canonical argument epoch and hand the same carrier back as their result;
//! a failed call leaves the staged carrier untouched for the epilogue to
//! release. Fallible helpers write their out-parameter only on success.

use super::{backend_error, CEmitter, COutput, CValue};
use crate::diagnostic::Diagnostic;
use crate::hir::{ExpressionId, ResolvedType};
use crate::string_ops::StringOp;

/// Whether a value owns String text: a `string`, or a String Collections v1
/// map, whose keys are length-delimited Strings.
pub(super) fn owns_text(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::String | ResolvedType::StringMap)
        || crate::map_ops::is_typed_collection(ty)
}

/// Emit the map helpers when a length-delimited String profile reaches them;
/// every other program keeps its exact committed bytes.
pub(super) fn emit_runtime(
    output: &mut impl super::COutput,
    program: &crate::hir::ResolvedProgram,
    typed: bool,
) {
    output.push_str(RUNTIME_C);
    if typed || crate::string_ops::program_uses_operation(program, StringOp::MapRemove) {
        output.push_str(REMOVE_RUNTIME_C);
    }
}

/// Whether any resolved body or contract reaches String Collections v1: a
/// collection call or a `Map<string, i64>` value.
pub(super) fn program_uses_collections(
    program: &crate::hir::ResolvedProgram,
    include_instances: bool,
) -> bool {
    let mut pending = Vec::new();
    if program
        .types
        .iter()
        .any(|declaration| match &declaration.kind {
            crate::hir::ResolvedTypeDeclarationKind::Record { fields }
            | crate::hir::ResolvedTypeDeclarationKind::Class { fields, .. } => fields
                .iter()
                .any(|field| field.ty == ResolvedType::StringMap),
            _ => false,
        })
    {
        return true;
    }
    for function in super::string_runtime_functions(program, include_instances) {
        if function.return_type == ResolvedType::StringMap
            || function
                .params
                .iter()
                .any(|param| param.ty == ResolvedType::StringMap)
        {
            return true;
        }
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        if expression.ty == ResolvedType::StringMap {
            return true;
        }
        if let crate::hir::ResolvedExprKind::Call { callee, .. } = &expression.kind {
            if crate::string_ops::by_id(callee.as_str()).is_some_and(StringOp::is_collection) {
                return true;
            }
        }
        pending.extend(super::function_value::resolved_expr_children(expression));
    }
    false
}

impl<O: COutput> CEmitter<'_, O> {
    /// Lower one String Collections v1 call into `temporary`, whose storage
    /// the caller selected from the operation's result type.
    pub(super) fn emit_collection_op(
        &mut self,
        op: StringOp,
        arguments: &[CValue],
        temporary: &str,
        expression: &ExpressionId,
    ) -> Result<(), Diagnostic> {
        if !self.output_profile.string_runtime().length_delimited {
            return Err(backend_error(format!(
                "String Collections v1 operation `{}` requires a length-delimited native String profile",
                op.name()
            )));
        }
        let argument = |index: usize| arguments[index].code.as_str();
        let fallible = match op {
            StringOp::Compare => {
                self.line(&format!(
                    "{temporary} = spx_string_compare_v1({}, {});",
                    argument(0),
                    argument(1)
                ));
                return Ok(());
            }
            StringOp::MapLen => {
                self.line(&format!("{temporary} = {}->len;", argument(0)));
                return Ok(());
            }
            StringOp::MapHas => {
                self.line(&format!(
                    "{temporary} = spx_map_find_v1({}, {});",
                    argument(0),
                    argument(1)
                ));
                return Ok(());
            }
            StringOp::MapGetOr => {
                self.line(&format!(
                    "{temporary} = spx_map_get_or_v1({}, {}, {});",
                    argument(0),
                    argument(1),
                    argument(2)
                ));
                return Ok(());
            }
            StringOp::MapNew => format!("spx_map_new_v1(spx_ctx, {}, &{temporary})", argument(0)),
            StringOp::MapKeyAt => format!(
                "spx_map_key_at_v1(spx_ctx, {}, {}, &{temporary})",
                argument(0),
                argument(1)
            ),
            StringOp::MapValueAt => format!(
                "spx_map_value_at_v1(spx_ctx, {}, {}, &{temporary})",
                argument(0),
                argument(1)
            ),
            StringOp::MapRemove => {
                let plan = self
                    .bytes_plan
                    .ok_or_else(|| backend_error("map removal has no cleanup plan"))?;
                let (source, source_flag, _) = plan.call_argument(expression, 0)?;
                let (source, source_flag) = (source.to_owned(), source_flag.to_owned());
                if source != argument(0) {
                    return Err(backend_error(
                        "map removal operand is not its canonical call argument",
                    ));
                }
                self.line(&format!(
                    "{temporary} = spx_map_remove_v2({source}, {});",
                    argument(1)
                ));
                self.line(&format!("{source_flag} = false;"));
                self.line(&format!("{source} = NULL;"));
                return Ok(());
            }
            StringOp::MapAdd | StringOp::MapSet => {
                let plan = self
                    .bytes_plan
                    .ok_or_else(|| backend_error("map reopen has no cleanup plan"))?;
                let (source, source_flag, _) = plan.call_argument(expression, 0)?;
                let (source, source_flag) = (source.to_owned(), source_flag.to_owned());
                if source != argument(0) {
                    return Err(backend_error(
                        "map reopen operand is not its canonical call argument",
                    ));
                }
                self.line(&format!(
                    "spx_status = spx_map_add_v1(spx_ctx, {source}, {}, {}, {}, &{temporary});",
                    argument(1),
                    argument(2),
                    if op == StringOp::MapSet {
                        "true"
                    } else {
                        "false"
                    }
                ));
                self.emit_operation_failure_check()?;
                // The call consumed the staged generation; the result slot now
                // owns the same carrier.
                self.line(&format!("{source_flag} = false;"));
                self.line(&format!("{source} = NULL;"));
                return Ok(());
            }
            _ => {
                return Err(backend_error(
                    "operation is not part of String Collections v1",
                ))
            }
        };
        self.line(&format!("spx_status = {fallible};"));
        self.emit_operation_failure_check()?;
        Ok(())
    }
}

/// String Collections v1 helpers over the length-delimited String header.
pub(super) const RUNTIME_C: &str = r#"#define SPX_MAP_STATUS_DOMAIN_V1 "semaprax.map.v1"
#define SPX_MAP_MAX_CAPACITY_V1 UINT64_C(1048576)
/* `lead` is the first eight bytes of the key as a number that orders like them,
 * with zeros after a shorter key, so most comparisons read only the entry. */
typedef struct spx_map_entry_v1 { char *key; uint64_t lead; int64_t value; } spx_map_entry_v1;
typedef struct spx_map_key_v1 { const char *text; uint64_t lead; } spx_map_key_v1;
typedef struct spx_map_v1 {
    uint64_t len;
    uint64_t capacity;
    spx_map_rows rows;
    int edge;
} spx_map_v1;
static spx_map_entry_v1 *spx_map_rank_v1(const spx_map_v1 *map, uint64_t rank) {
    return spx_rows_at(&map->rows, sizeof(spx_map_entry_v1), rank);
}
static __attribute__((unused)) spx_status_token spx_map_failure_v1(
    struct spx_context *spx_ctx, uint32_t code
) {
    spx_status_token token = SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(spx_ctx, SPX_MAP_STATUS_DOMAIN_V1, code,
            SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &token))
        spx_runtime_invariant_failure("map status could not be recorded");
    return token;
}
static __attribute__((unused)) int spx_string_order_v1(const char *a, const char *b) {
    uint64_t a_len = spx_string_length_v10(a), b_len = spx_string_length_v10(b);
    uint64_t shared = a_len < b_len ? a_len : b_len;
    int order = shared == UINT64_C(0) ? 0 : memcmp(a, b, (size_t)shared);
    if (order != 0) return order < 0 ? -1 : 1;
    return a_len < b_len ? -1 : (a_len > b_len ? 1 : 0);
}
static __attribute__((unused)) int64_t spx_string_compare_v1(const char *a, const char *b) {
    return (int64_t)spx_string_order_v1(a, b);
}
static uint64_t spx_map_lead_v1(const char *key) {
    const uint64_t len = spx_string_length_v10(key);
    uint64_t lead = UINT64_C(0);
    for (uint64_t at = UINT64_C(0); at < UINT64_C(8); ++at)
        lead = lead << 8 | (at < len ? (unsigned char)key[at] : 0u);
    return lead;
}
static inline int spx_map_entry_order_v1(const void *entry, const void *key) {
    const spx_map_entry_v1 *held = entry;
    const spx_map_key_v1 *wanted = key;
    if (held->lead != wanted->lead) return held->lead < wanted->lead ? -1 : 1;
    return spx_string_order_v1(held->key, wanted->text);
}
static __attribute__((unused)) bool spx_map_search_v1(
    const spx_map_v1 *map, const char *key, spx_map_place *place_out, bool updating
) {
    const spx_map_key_v1 wanted = {key, spx_map_lead_v1(key)};
    return spx_rows_search(&map->rows, sizeof(spx_map_entry_v1), map->len, updating ? map->edge : 0,
        false, spx_map_entry_order_v1, &wanted, place_out);
}
static __attribute__((unused)) bool spx_map_find_v1(const spx_map_v1 *map, const char *key) {
    spx_map_place place;
    return spx_map_search_v1(map, key, &place, false);
}
static __attribute__((unused)) spx_map_entry_v1 *spx_map_place_v1(
    const spx_map_v1 *map, spx_map_place place
) {
    return spx_rows_entry(&map->rows, sizeof(spx_map_entry_v1), place);
}
static __attribute__((unused)) spx_status_token spx_map_new_v1(
    struct spx_context *spx_ctx, uint64_t capacity, spx_map_v1 **result_out
) {
    if (capacity > SPX_MAP_MAX_CAPACITY_V1) return spx_map_failure_v1(spx_ctx, UINT32_C(3));
    spx_map_v1 *map = (spx_map_v1 *)malloc(sizeof(spx_map_v1));
    if (map == NULL) return spx_string_memory_failure_v1(spx_ctx);
    map->len = UINT64_C(0);
    map->capacity = capacity;
    map->rows = (spx_map_rows){0};
    map->edge = 0;
    *result_out = map;
    return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) spx_status_token spx_map_add_v1(
    struct spx_context *spx_ctx, spx_map_v1 *map, const char *key, int64_t value,
    bool replace, spx_map_v1 **result_out
) {
    spx_map_place place;
    if (spx_map_search_v1(map, key, &place, true)) {
        spx_map_entry_v1 *entry = spx_map_place_v1(map, place);
        int64_t current = entry->value;
        if (!replace && ((value > INT64_C(0) && current > INT64_MAX - value) ||
                (value < INT64_C(0) && current < INT64_MIN - value)))
            return spx_map_failure_v1(spx_ctx, UINT32_C(4));
        entry->value = replace ? value : current + value;
        *result_out = map;
        return SPX_STATUS_SUCCESS;
    }
    if (map->len == map->capacity) return spx_map_failure_v1(spx_ctx, UINT32_C(1));
    char *copy = spx_string_from_literal(key, spx_string_length_v10(key));
    const int edge = spx_rows_edge(&map->rows, map->len, place);
    spx_map_entry_v1 *entry = copy == NULL ? NULL :
        spx_rows_insert(&map->rows, sizeof(spx_map_entry_v1), map->capacity, map->len, place);
    if (entry == NULL) {
        if (copy != NULL) spx_string_drop(copy);
        return spx_string_memory_failure_v1(spx_ctx);
    }
    map->edge = edge;
    *entry = (spx_map_entry_v1){copy, spx_map_lead_v1(copy), value};
    map->len += UINT64_C(1);
    *result_out = map;
    return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) int64_t spx_map_get_or_v1(
    const spx_map_v1 *map, const char *key, int64_t fallback
) {
    spx_map_place place;
    return spx_map_search_v1(map, key, &place, false) ? spx_map_place_v1(map, place)->value
                                                     : fallback;
}
static __attribute__((unused)) spx_status_token spx_map_key_at_v1(
    struct spx_context *spx_ctx, const spx_map_v1 *map, uint64_t index, char **result_out
) {
    if (index >= map->len) return spx_map_failure_v1(spx_ctx, UINT32_C(2));
    const char *key = spx_map_rank_v1(map, index)->key;
    char *copy = spx_string_from_literal(key, spx_string_length_v10(key));
    if (copy == NULL) return spx_string_memory_failure_v1(spx_ctx);
    *result_out = copy;
    return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) spx_status_token spx_map_value_at_v1(
    struct spx_context *spx_ctx, const spx_map_v1 *map, uint64_t index, int64_t *result_out
) {
    if (index >= map->len) return spx_map_failure_v1(spx_ctx, UINT32_C(2));
    *result_out = spx_map_rank_v1(map, index)->value;
    return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) void spx_map_drop_v1(spx_map_v1 *map) {
    if (map == NULL) return;
    for (uint64_t index = UINT64_C(0); index < map->len; ++index)
        spx_string_drop(spx_map_rank_v1(map, index)->key);
    spx_rows_free(&map->rows);
    free(map);
}
"#;

/// Emit the removal helper only for profiles with removal support.
const REMOVE_RUNTIME_C: &str = r#"
static __attribute__((unused)) spx_map_v1 *spx_map_remove_v2(spx_map_v1 *map, const char *key) {
    spx_map_place place;
    if (!spx_map_search_v1(map, key, &place, false)) return map;
    spx_string_drop(spx_map_place_v1(map, place)->key);
    spx_rows_erase(&map->rows, sizeof(spx_map_entry_v1), map->len, place);
    map->len -= UINT64_C(1);
    return map;
}
"#;
