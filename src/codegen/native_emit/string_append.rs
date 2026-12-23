//! Same-owner append, `text = string_concat(text, more)`, that grows in place.
//!
//! The assignment moves the only owner of `text` into the call, so nobody can
//! observe its allocation being reused. Every other concatenation keeps the one
//! exact allocation of `spx_string_concat`.

use super::output_profile::StringRuntimeSelection;
use super::*;

/// The length read of the ordinary runtime, which programs without an append
/// keep byte for byte.
const LENGTH_READ: &str = "    return spx_string_header_v10(value)->len;";
const MASKED_LENGTH_READ: &str =
    "    return spx_string_header_v10(value)->len & ~SPX_STRING_GROWN_V1;";

/// Bit 63 of `len` marks an owner whose allocation is the smallest power of two
/// that holds header, text and terminator. The capacity follows from the length,
/// so the header stays at eight bytes and exact owners stay exact.
const APPEND_RUNTIME_C: &str = r#"static __attribute__((unused)) uint64_t spx_string_room_v1(uint64_t size) {
    --size;
    size |= size >> 1; size |= size >> 2; size |= size >> 4;
    size |= size >> 8; size |= size >> 16; size |= size >> 32;
    return size + UINT64_C(1);
}
/* Consumes left and returns its successor; the caller still releases right.
   A NULL result leaves left to the caller. */
static __attribute__((unused)) char *spx_string_append(char *left, const char *right) {
    const uint64_t left_len = spx_string_length_v10(left), right_len = spx_string_length_v10(right);
    if (right_len > UINT64_MAX - left_len) spx_runtime_invariant_failure("string length overflow");
    const uint64_t joined_len = left_len + right_len;
    if (joined_len > (uint64_t)SIZE_MAX) spx_runtime_invariant_failure("string length overflow");
    const uint64_t fixed = (uint64_t)offsetof(struct spx_string_v10, data) + UINT64_C(1);
    if (joined_len > (uint64_t)SIZE_MAX - fixed)
        spx_runtime_invariant_failure("string allocation length overflow");
    struct spx_string_v10 *owner = spx_string_header_v10(left);
    if ((owner->len & SPX_STRING_GROWN_V1) == UINT64_C(0) ||
        fixed + joined_len > spx_string_room_v1(fixed + left_len)) {
        const uint64_t room = spx_string_room_v1(fixed + joined_len);
        const bool grown = room != UINT64_C(0) && room <= (uint64_t)SIZE_MAX;
        struct spx_string_v10 *next = (struct spx_string_v10 *)malloc(
            (size_t)(grown ? room : fixed + joined_len)
        );
        if (next == NULL) spx_runtime_invariant_failure("string allocation failed");
        next->len = grown ? SPX_STRING_GROWN_V1 : UINT64_C(0);
        if (left_len != UINT64_C(0)) memcpy(next->data, left, (size_t)left_len);
        spx_string_drop(left);
        owner = next;
    }
    if (right_len != UINT64_C(0)) memcpy(owner->data + left_len, right, (size_t)right_len);
    owner->data[joined_len] = '\0';
    owner->len = (owner->len & SPX_STRING_GROWN_V1) | joined_len;
    return owner->data;
}
"#;

impl StringRuntimeSelection {
    /// Profiles with their own allocation accounting keep the exact runtime.
    const fn appends_in_place(self) -> bool {
        self.length_delimited
            && !self.resource_strings
            && !self.selected_final_utf8
            && !self.reserved_bytes
    }
}

fn is_append(value: &ResolvedExpr) -> bool {
    matches!(&value.kind, ResolvedExprKind::Call { callee, .. }
        if crate::string_ops::by_id(callee.as_str()) == Some(crate::string_ops::StringOp::Concat))
}

/// The `string_concat` calls of `function` whose result replaces their first
/// operand.
pub(super) fn sites(
    function: &ResolvedFunction,
    profile: NativeOutputProfile,
) -> BTreeSet<ExpressionId> {
    if profile == NativeOutputProfile::CheckedAllocation
        || !profile.string_runtime().appends_in_place()
    {
        return BTreeSet::new();
    }
    let mut concats = BTreeSet::new();
    hir::function_value::walk(function, |expr| {
        if is_append(expr) {
            concats.insert(expr.id.clone());
        }
    });
    if concats.is_empty() {
        return concats;
    }
    crate::string_ops::same_owner_concat_appends(function)
        .into_values()
        .filter(|site| concats.contains(site))
        .collect()
}

fn used(program: &ResolvedProgram, strings: StringRuntimeSelection) -> bool {
    strings.appends_in_place()
        && string_runtime_functions(program, strings.include_instances)
            .any(|function| !sites(function, NativeOutputProfile::Legacy).is_empty())
}

/// The ordinary owned-text runtime, extended only for programs that append.
pub(super) fn emit_owner_runtime<O: COutput>(
    output: &mut O,
    program: &ResolvedProgram,
    strings: StringRuntimeSelection,
) {
    let runtime = text_allocation::constructors(strings, NATIVE_LENGTH_DELIMITED_STRING_RUNTIME_C);
    if used(program, strings) {
        output.push_str("#define SPX_STRING_GROWN_V1 (UINT64_C(1) << 63)\n");
        output.push_str(&runtime.replacen(LENGTH_READ, MASKED_LENGTH_READ, 1));
        output.push_str(&text_allocation::constructors(strings, APPEND_RUNTIME_C));
    } else {
        output.push_str(&runtime);
    }
}

impl<O: COutput> CEmitter<'_, O> {
    /// Refuse a join over the longest text before it takes its two owners. The
    /// profiles left out have their own smaller bound.
    pub(super) fn emit_text_join_check(
        &mut self,
        left: &str,
        right: &str,
    ) -> Result<(), Diagnostic> {
        let strings = self.output_profile.string_runtime();
        if !strings.length_delimited || strings.resource_strings || strings.selected_final_utf8 {
            return Ok(());
        }
        self.line(&format!(
            "if (spx_string_length_v10({left}) + spx_string_length_v10({right}) > UINT64_C({})) {{",
            crate::string_ops::MAX_TEXT_BYTES
        ));
        self.indent += 1;
        self.string_drop(left);
        self.string_drop(right);
        self.line(&format!(
            "if (!spx_status_record_adapter(spx_ctx, \"{}\", UINT32_C({}), SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &spx_status)) spx_runtime_invariant_failure(\"text limit status could not be recorded\");",
            crate::string_ops::TEXT_LIMIT_STATUS_DOMAIN,
            crate::string_ops::TEXT_LIMIT_CODE,
        ));
        self.indent -= 1;
        self.line("}");
        self.emit_refusal_check()
    }

    /// Emit the append and end the ownership of `left`, which the call took.
    pub(super) fn emit_string_append(
        &mut self,
        temporary: &str,
        left: &str,
        right: &str,
    ) -> Result<(), Diagnostic> {
        self.line(&format!(
            "{temporary} = spx_string_append({left}, {right});"
        ));
        if let Some(leave) = self.text_memory_leave()? {
            self.line(&format!("if ({temporary} == NULL) {{"));
            self.indent += 1;
            self.string_drop(left);
            self.string_drop(right);
            self.line(&leave);
            self.indent -= 1;
            self.line("}");
        }
        if let Some(line) = self.bytes_plan.and_then(|plan| plan.string_consumed(left)) {
            self.line(&line);
        } else if self.owned_strings.is_some() {
            self.line(&format!("{left}_live = false;"));
            self.line(&format!("{left} = NULL;"));
        }
        self.string_drop(right);
        Ok(())
    }
}
