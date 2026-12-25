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
static __attribute__((unused)) char *spx_string_append_bytes(
    char *left, const char *right, uint64_t right_len
) {
    const uint64_t left_len = spx_string_length_v10(left);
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
static __attribute__((unused)) char *spx_string_append(char *left, const char *right) {
    return spx_string_append_bytes(left, right, spx_string_length_v10(right));
}
"#;

/// Only for programs that append `string_from_char`, for which no text is made.
const CHAR_RUNTIME_C: &str = r#"static __attribute__((unused)) uint64_t spx_scalar_size_v1(uint32_t scalar) {
    return UINT64_C(1) + (uint64_t)(scalar >= UINT32_C(0x80)) +
        (uint64_t)(scalar >= UINT32_C(0x800)) + (uint64_t)(scalar >= UINT32_C(0x10000));
}
/* spx_string_append of the UTF-8 bytes of one scalar value. */
static __attribute__((unused)) char *spx_string_append_char(char *left, uint32_t scalar) {
    static const uint8_t lead[5] = { 0, 0, UINT8_C(0xc0), UINT8_C(0xe0), UINT8_C(0xf0) };
    char encoded[4];
    const uint64_t size = spx_scalar_size_v1(scalar);
    for (uint64_t at = size - UINT64_C(1); at != UINT64_C(0); --at) {
        encoded[at] = (char)(uint8_t)(UINT32_C(0x80) | (scalar & UINT32_C(0x3f)));
        scalar >>= 6;
    }
    encoded[0] = (char)(uint8_t)((uint32_t)lead[size] | scalar);
    return spx_string_append_bytes(left, encoded, size);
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

/// The character of `string_from_char(character)`.
fn one_character(piece: &ResolvedExpr) -> Option<&ResolvedExpr> {
    match &piece.kind {
        ResolvedExprKind::Call { callee, args, .. }
            if crate::string_ops::by_id(callee.as_str())
                == Some(crate::string_ops::StringOp::FromChar) =>
        {
            args.first()
        }
        _ => None,
    }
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

/// Whether the program appends in place, and whether it so appends a character.
fn used(program: &ResolvedProgram, strings: StringRuntimeSelection) -> (bool, bool) {
    let (mut appends, mut characters) = (false, false);
    if !strings.appends_in_place() {
        return (appends, characters);
    }
    for function in string_runtime_functions(program, strings.include_instances) {
        let sites = sites(function, NativeOutputProfile::Legacy);
        if sites.is_empty() {
            continue;
        }
        appends = true;
        hir::function_value::walk(function, |expr| {
            if let ResolvedExprKind::Call { args, .. } = &expr.kind {
                characters |= sites.contains(&expr.id)
                    && args
                        .get(1)
                        .is_some_and(|piece| one_character(piece).is_some());
            }
        });
    }
    (appends, characters)
}

/// The ordinary owned-text runtime, extended only for programs that append.
pub(super) fn emit_owner_runtime<O: COutput>(
    output: &mut O,
    program: &ResolvedProgram,
    strings: StringRuntimeSelection,
) {
    let runtime = text_allocation::constructors(strings, NATIVE_LENGTH_DELIMITED_STRING_RUNTIME_C);
    let (appends, characters) = used(program, strings);
    if appends {
        output.push_str("#define SPX_STRING_GROWN_V1 (UINT64_C(1) << 63)\n");
        output.push_str(&runtime.replacen(LENGTH_READ, MASKED_LENGTH_READ, 1));
        output.push_str(&text_allocation::constructors(strings, APPEND_RUNTIME_C));
        if characters {
            output.push_str(CHAR_RUNTIME_C);
        }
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
        let size = format!("spx_string_length_v10({right})");
        self.emit_text_size_check(left, &size, Some(right))
    }

    /// The same for `size` more bytes, which `piece` holds if there is one.
    fn emit_text_size_check(
        &mut self,
        left: &str,
        size: &str,
        piece: Option<&str>,
    ) -> Result<(), Diagnostic> {
        let strings = self.output_profile.string_runtime();
        if !strings.length_delimited || strings.resource_strings || strings.selected_final_utf8 {
            return Ok(());
        }
        self.line(&format!(
            "if (spx_string_length_v10({left}) + {size} > UINT64_C({})) {{",
            crate::string_ops::MAX_TEXT_BYTES
        ));
        self.indent += 1;
        self.string_drop(left);
        if let Some(piece) = piece {
            self.string_drop(piece);
        }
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
        let call = format!("spx_string_append({left}, {right})");
        self.emit_append_call(temporary, left, &call, Some(right))
    }

    fn emit_append_call(
        &mut self,
        temporary: &str,
        left: &str,
        call: &str,
        piece: Option<&str>,
    ) -> Result<(), Diagnostic> {
        self.line(&format!("{temporary} = {call};"));
        if let Some(leave) = self.text_memory_leave()? {
            self.line(&format!("if ({temporary} == NULL) {{"));
            self.indent += 1;
            self.string_drop(left);
            if let Some(piece) = piece {
                self.string_drop(piece);
            }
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
        if let Some(piece) = piece {
            self.string_drop(piece);
        }
        Ok(())
    }

    /// `text = string_concat(text, string_from_char(character))` writes the bytes
    /// of the character into `text`. The slots that the plan holds for the text of
    /// one character stay empty. Gives `None` for `args` of another form.
    pub(super) fn emit_character_append(
        &mut self,
        args: &[ResolvedExpr],
        expression: &ExpressionId,
    ) -> Result<Option<CValue>, Diagnostic> {
        let [text, piece] = args else {
            return Ok(None);
        };
        let Some(character) = one_character(piece) else {
            return Ok(None);
        };
        if !self.string_appends.contains(expression) {
            return Ok(None);
        }
        let value = self.emit_expr(text)?;
        self.require_type(
            &value.ty,
            &ResolvedType::String,
            "string operation argument",
        )?;
        let own = hir::OwnershipMode::Own;
        let left = self
            .stage_bytes_call_argument(expression, 0, text, own, value)?
            .code;
        let scalar = self.emit_expr(character)?;
        self.require_type(&scalar.ty, &ResolvedType::Char, "string operation argument")?;
        let scalar = scalar.code;
        let temporary = self.string_result(&ResolvedType::String, expression)?;
        let size = format!("spx_scalar_size_v1({scalar})");
        self.emit_text_size_check(&left, &size, None)?;
        let call = format!("spx_string_append_char({left}, {scalar})");
        self.emit_append_call(&temporary, &left, &call, None)?;
        Ok(Some(CValue {
            code: temporary,
            ty: ResolvedType::String,
        }))
    }
}
