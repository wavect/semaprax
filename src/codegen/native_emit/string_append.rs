//! Same-owner append, `text = string_concat(text, more)`, that grows in place.
//!
//! The assignment moves the only owner of `text` into the call, so nobody can
//! observe its allocation being reused. A chain on `text`,
//! `text = string_concat(string_concat(text, first), second)`, which is also
//! `text = text + first + second`, moves it into its innermost call and grows it
//! once for each piece. So does a chain that starts with the last read of a
//! parameter or of a variable that changes, or with the result of a function.
//! Every other concatenation keeps the one exact allocation of
//! `spx_string_concat`.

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
        /* Before the release, so that right may be a view of left. */
        if (right_len != UINT64_C(0)) memcpy(next->data + left_len, right, (size_t)right_len);
        spx_string_drop(left);
        owner = next;
    } else if (right_len != UINT64_C(0)) {
        memcpy(owner->data + left_len, right, (size_t)right_len);
    }
    owner->data[joined_len] = '\0';
    owner->len = (owner->len & SPX_STRING_GROWN_V1) | joined_len;
    return owner->data;
}
static __attribute__((unused)) char *spx_string_append(char *left, const char *right) {
    return spx_string_append_bytes(left, right, spx_string_length_v10(right));
}
"#;

/// Only for programs that append several pieces at once.
const PIECES_RUNTIME_C: &str = r#"struct spx_piece_v1 { const char *data; uint64_t size; };
/* spx_string_append of all pieces, with one request at most. */
static __attribute__((unused)) char *spx_string_append_pieces_v1(
    char *left, const struct spx_piece_v1 *pieces, uint64_t count
) {
    uint64_t size = UINT64_C(0), at = spx_string_length_v10(left);
    for (uint64_t k = UINT64_C(0); k < count; ++k) size += pieces[k].size;
    if (size > UINT64_MAX - at || at + size > (uint64_t)SIZE_MAX - UINT64_C(64))
        spx_runtime_invariant_failure("string length overflow");
    const uint64_t fixed = (uint64_t)offsetof(struct spx_string_v10, data) + UINT64_C(1);
    const uint64_t joined = at + size;
    struct spx_string_v10 *owner = spx_string_header_v10(left);
    if ((owner->len & SPX_STRING_GROWN_V1) == UINT64_C(0) ||
        fixed + joined > spx_string_room_v1(fixed + at)) {
        owner = (struct spx_string_v10 *)malloc((size_t)spx_string_room_v1(fixed + joined));
        if (owner == NULL) spx_runtime_invariant_failure("string allocation failed");
        if (at != UINT64_C(0)) memcpy(owner->data, left, (size_t)at);
    }
    for (uint64_t k = UINT64_C(0); k < count; ++k) {
        if (pieces[k].size != UINT64_C(0))
            memcpy(owner->data + at, pieces[k].data, (size_t)pieces[k].size);
        at += pieces[k].size;
    }
    owner->data[joined] = '\0';
    owner->len = SPX_STRING_GROWN_V1 | joined;
    if (owner->data != left) spx_string_drop(left);
    return owner->data;
}
"#;

/// A joined format or an append can encode a character without owning text.
const SCALAR_RUNTIME_C: &str = r#"static __attribute__((unused)) uint64_t spx_scalar_size_v1(uint32_t scalar) {
    return UINT64_C(1) + (uint64_t)(scalar >= UINT32_C(0x80)) +
        (uint64_t)(scalar >= UINT32_C(0x800)) + (uint64_t)(scalar >= UINT32_C(0x10000));
}
/* The UTF-8 bytes of one scalar value. The result is their number. */
static __attribute__((unused)) uint64_t spx_append_scalar_v1(char encoded[4], uint32_t scalar) {
    static const uint8_t lead[5] = { 0, 0, UINT8_C(0xc0), UINT8_C(0xe0), UINT8_C(0xf0) };
    const uint64_t size = spx_scalar_size_v1(scalar);
    for (uint64_t at = size - UINT64_C(1); at != UINT64_C(0); --at) {
        encoded[at] = (char)(uint8_t)(UINT32_C(0x80) | (scalar & UINT32_C(0x3f)));
        scalar >>= 6;
    }
    encoded[0] = (char)(uint8_t)((uint32_t)lead[size] | scalar);
    return size;
}
"#;
const CHAR_RUNTIME_C: &str = r#"static __attribute__((unused)) char *spx_string_append_char(char *left, uint32_t scalar) {
    char encoded[4];
    const uint64_t size = spx_append_scalar_v1(encoded, scalar);
    return spx_string_append_bytes(left, encoded, size);
}
"#;

/// Only for programs that append the digits of a number.
pub(super) const DIGITS_RUNTIME_C: &str = r#"/* Digits at the end of text. The result is where they start. */
static __attribute__((unused)) uint64_t spx_append_usize_v1(char text[20], uint64_t value) {
    uint64_t start = UINT64_C(20);
    do {
        text[--start] = (char)('0' + (int)(value % UINT64_C(10)));
        value /= UINT64_C(10);
    } while (value != UINT64_C(0));
    return start;
}
static __attribute__((unused)) uint64_t spx_append_i64_v1(char text[20], int64_t value) {
    if (value >= INT64_C(0)) return spx_append_usize_v1(text, (uint64_t)value);
    const uint64_t start = spx_append_usize_v1(text, UINT64_C(0) - (uint64_t)value) - UINT64_C(1);
    text[start] = '-';
    return start;
}
"#;

/// An appended piece without a text of its own.
pub(super) enum Piece {
    /// The UTF-8 bytes of the scalar value in this C expression.
    Scalar(String),
    /// Two C expressions: the address and the number of the bytes.
    Bytes { data: String, size: String },
    /// Pieces that are appended at once.
    Joined(Vec<Held>),
}

/// A piece that waits for those after it.
pub(super) struct Held {
    data: String,
    size: String,
    /// The slot of a text that only this append reads.
    owner: Option<String>,
    /// Whether `size` can be more than a few bytes.
    long: bool,
}

impl StringRuntimeSelection {
    /// Profiles with their own allocation accounting keep the exact runtime.
    pub(super) const fn appends_in_place(self) -> bool {
        self.length_delimited
            && !self.resource_strings
            && !self.selected_final_utf8
            && !self.reserved_bytes
    }

    /// Whether formats and map keys read their texts without a copy. The other
    /// profiles account for each allocation.
    pub(super) const fn reads_in_place(self) -> bool {
        self.allocation_status && self.appends_in_place()
    }
}

fn is_append(value: &ResolvedExpr) -> bool {
    matches!(&value.kind, ResolvedExprKind::Call { callee, .. }
        if crate::string_ops::by_id(callee.as_str()) == Some(crate::string_ops::StringOp::Concat))
}

/// The compiler-owned text operation that `piece` calls, with its arguments.
fn text_call(piece: &ResolvedExpr) -> Option<(crate::string_ops::StringOp, &[ResolvedExpr])> {
    match &piece.kind {
        ResolvedExprKind::Call { callee, args, .. } => {
            crate::string_ops::by_id(callee.as_str()).map(|op| (op, args.as_slice()))
        }
        _ => None,
    }
}

/// The pieces of `a + b + …` in order, each with the call and the index that it
/// is an argument of.
fn joined_pieces<'e>(
    piece: &'e ResolvedExpr,
    call: &'e ExpressionId,
    index: usize,
    pieces: &mut Vec<(&'e ResolvedExpr, &'e ExpressionId, usize)>,
) {
    match text_call(piece) {
        Some((crate::string_ops::StringOp::Concat, [left, right])) => {
            joined_pieces(left, &piece.id, 0, pieces);
            joined_pieces(right, &piece.id, 1, pieces);
        }
        _ => pieces.push((piece, call, index)),
    }
}

/// The C sum of the sizes of `held`.
fn joined_size(held: &[Held]) -> String {
    let sizes: Vec<&str> = held.iter().map(|piece| piece.size.as_str()).collect();
    sizes.join(" + ")
}

/// Whether `expression` is evaluated without a way to leave, to move an owner or
/// to change a name.
fn is_quiet(expression: &ResolvedExpr) -> bool {
    use crate::string_ops::StringOp;
    match &expression.kind {
        ResolvedExprKind::Int(_)
        | ResolvedExprKind::Uint32(_)
        | ResolvedExprKind::Int32(_)
        | ResolvedExprKind::Char(_)
        | ResolvedExprKind::Uint8(_)
        | ResolvedExprKind::Usize(_)
        | ResolvedExprKind::Bool(_)
        | ResolvedExprKind::String(_)
        | ResolvedExprKind::BorrowedUtf8Literal(_)
        | ResolvedExprKind::Place(_) => true,
        ResolvedExprKind::BorrowPlace { operation, .. } => {
            crate::byte_ops::by_id(operation.as_str()) == Some(crate::byte_ops::ByteOp::StringAsStr)
        }
        _ => matches!(text_call(expression),
            Some((StringOp::FromChar | StringOp::FromStr | StringOp::FromI64 | StringOp::FromUsize, [value]))
                if is_quiet(value)),
    }
}

/// Whether evaluating `expression` leaves every named owner and view in place.
/// Statements, branches, closures and calls that take an owner do not count.
fn keeps_owners(expression: &ResolvedExpr) -> bool {
    match &expression.kind {
        ResolvedExprKind::Unary { value, .. } => keeps_owners(value),
        ResolvedExprKind::Binary { left, right, .. } => keeps_owners(left) && keeps_owners(right),
        ResolvedExprKind::VecFieldRead { args, .. } => args.iter().all(keeps_owners),
        ResolvedExprKind::Call { args, .. } => {
            let text = matches!(
                text_call(expression),
                Some((op, _)) if op != crate::string_ops::StringOp::Take && !op.reopens_map()
            );
            args.iter().all(|argument| {
                keeps_owners(argument)
                    && (text
                        || argument.ownership == hir::OwnershipMode::Borrow
                        || matches!(
                            argument.ty,
                            ResolvedType::I64
                                | ResolvedType::I32
                                | ResolvedType::U8
                                | ResolvedType::Usize
                                | ResolvedType::Bool
                                | ResolvedType::Char
                                | ResolvedType::F64
                                | ResolvedType::F32
                        ))
            })
        }
        _ => is_quiet(expression),
    }
}

/// The `string_concat` calls of `function` whose result replaces their first
/// operand, and the reads that hand over their text instead of a copy.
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
    let last_reads: BTreeSet<_> = (hir::last_text_read::sites(function).into_iter())
        .map(|read| read.id.clone())
        .collect();
    if concats.is_empty() {
        return last_reads;
    }
    let mut sites: BTreeSet<_> = crate::string_ops::same_owner_concat_appends(function)
        .into_values()
        .filter(|site| concats.contains(site))
        .collect();
    hir::function_value::walk(function, |expr| {
        if let ResolvedExprKind::Block { statements, .. }
        | ResolvedExprKind::VecConstructor { statements, .. } = &expr.kind
        {
            for statement in statements {
                if let hir::ResolvedStatement::Assign {
                    binding,
                    field: None,
                    value,
                    ..
                } = statement
                {
                    append_chain(value, &binding.id, &mut sites);
                }
            }
        }
    });
    let growing = growing_names(function);
    // A contract keeps its exact joins.
    let mut pending = vec![&function.body];
    while let Some(expr) = pending.pop() {
        if is_append(expr) && continues_text(expr, &growing, &last_reads) {
            sites.insert(expr.id.clone());
        }
        hir::push_resolved_expression_children_in_authored_order(expr, &mut pending);
    }
    sites.extend(last_reads);
    sites
}

/// The names of `function` that a helper or a loop extends step by step: its
/// parameters and the variables that change.
fn growing_names(function: &ResolvedFunction) -> BTreeSet<ValueId> {
    let mut names: BTreeSet<_> = (function.params.iter())
        .map(|param| param.id.clone())
        .collect();
    hir::function_value::walk(function, |expr| {
        if let ResolvedExprKind::Block { statements, .. }
        | ResolvedExprKind::VecConstructor { statements, .. } = &expr.kind
        {
            for statement in statements {
                if let hir::ResolvedStatement::Let {
                    binding,
                    mutable: true,
                    ..
                } = statement
                {
                    names.insert(binding.id.clone());
                }
            }
        }
    });
    names
}

/// Whether the chain `append` starts with a text that another call or pass began:
/// the last read of a growing name, or the result of a function of the program.
/// Its text then keeps room for the next one.
fn continues_text(
    append: &ResolvedExpr,
    growing: &BTreeSet<ValueId>,
    last_reads: &BTreeSet<ExpressionId>,
) -> bool {
    let mut first = append;
    while is_append(first) {
        let ResolvedExprKind::Call { args, .. } = &first.kind else {
            return false;
        };
        let [left, _] = args.as_slice() else {
            return false;
        };
        first = left;
    }
    match &first.kind {
        ResolvedExprKind::Place(place) => {
            growing.contains(&place.root) && last_reads.contains(&first.id)
        }
        ResolvedExprKind::Call { callee, .. } => {
            first.ownership == hir::OwnershipMode::Own
                && crate::string_ops::by_id(callee.as_str()).is_none()
                && crate::map_ops::by_id(callee.as_str()).is_none()
        }
        _ => false,
    }
}

/// Add the calls of `text = string_concat(string_concat(text, a), b)` and the
/// read of `text` that starts them. The statement replaces `text`, so its old
/// contents have one reader left. That holds if no piece reads `text`, and none
/// leaves the statement for code that still can.
fn append_chain(value: &ResolvedExpr, owner: &ValueId, sites: &mut BTreeSet<ExpressionId>) {
    let (mut calls, mut pieces, mut first) = (Vec::new(), Vec::new(), value);
    while let ResolvedExprKind::Call { args, .. } = &first.kind {
        let [left, piece] = args.as_slice() else {
            return;
        };
        if !is_append(first) {
            return;
        }
        calls.push(first.id.clone());
        pieces.push(piece);
        first = left;
    }
    if calls.len() < 2
        || first.ownership != hir::OwnershipMode::Own
        || !matches!(&first.kind, ResolvedExprKind::Place(place)
            if place.root == *owner && place.projections.is_empty())
    {
        return;
    }
    let needle = format!("{owner:?}");
    if (pieces.iter()).any(|piece| format!("{piece:?}").contains(&needle)) {
        return;
    }
    while let Some(piece) = pieces.pop() {
        if matches!(
            piece.kind,
            ResolvedExprKind::LexicalExit { .. } | ResolvedExprKind::Yield { .. }
        ) {
            return;
        }
        hir::push_resolved_expression_children_in_authored_order(piece, &mut pieces);
    }
    sites.extend(calls);
    sites.insert(first.id.clone());
}

/// Which parts of the append runtime a program needs.
#[derive(Default)]
struct Used {
    appends: bool,
    characters: bool,
    digits: bool,
    pieces: bool,
}

fn used(program: &ResolvedProgram, strings: StringRuntimeSelection) -> Used {
    use crate::string_ops::StringOp;
    let mut used = Used::default();
    if !strings.appends_in_place() {
        return used;
    }
    for function in string_runtime_functions(program, strings.include_instances) {
        let sites = sites(function, NativeOutputProfile::Legacy);
        if sites.is_empty() {
            continue;
        }
        hir::function_value::walk(function, |expr| {
            let ResolvedExprKind::Call { args, .. } = &expr.kind else {
                return;
            };
            if !is_append(expr) || !sites.contains(&expr.id) {
                return;
            }
            used.appends = true;
            let Some(piece) = args.get(1) else {
                return;
            };
            let mut pieces = Vec::new();
            joined_pieces(piece, &expr.id, 1, &mut pieces);
            used.pieces |= pieces.len() > 1;
            for (piece, ..) in pieces {
                match text_call(piece) {
                    Some((StringOp::FromChar, _)) => used.characters = true,
                    Some((StringOp::FromI64 | StringOp::FromUsize, _)) => used.digits = true,
                    _ => {}
                }
            }
        });
    }
    used
}

/// Only add conversions missing from the owner runtime. The UTF-8 encoder
/// can stand alone without the in-place append allocation helpers.
pub(super) fn emit_format_conversions(
    output: &mut impl COutput,
    program: &ResolvedProgram,
    strings: StringRuntimeSelection,
) {
    let append = used(program, strings);
    if append.digits && append.characters {
        return;
    }
    let (number_key, format_char) = inline_conversions(program, strings);
    if !append.digits && !number_key {
        output.push_str(DIGITS_RUNTIME_C);
    }
    if !append.characters && format_char {
        output.push_str(SCALAR_RUNTIME_C);
    }
}

/// Share the runtime census of numeric map keys with character format fields.
fn inline_conversions(program: &ResolvedProgram, strings: StringRuntimeSelection) -> (bool, bool) {
    use crate::string_ops::StringOp;
    let mut number_key = false;
    let mut format_char = false;
    if strings.reads_in_place() {
        for function in string_runtime_functions(program, strings.include_instances) {
            hir::function_value::walk(function, |expr| match &expr.kind {
                ResolvedExprKind::Call { callee, args, .. } => {
                    let keyed = crate::map_ops::by_id(callee.as_str()).is_some_and(|op| op.keyed())
                        || crate::string_ops::by_id(callee.as_str())
                            .is_some_and(StringOp::keyed_map);
                    number_key |= keyed
                        && matches!(
                            args.get(1).and_then(text_call),
                            Some((StringOp::FromI64 | StringOp::FromUsize, _))
                        );
                }
                ResolvedExprKind::LiteralFormat { args, .. } if !format_char => {
                    format_char = args
                        .iter()
                        .any(|arg| matches!(text_call(arg), Some((StringOp::FromChar, [_]))));
                }
                _ => {}
            });
        }
    }
    (number_key, format_char)
}

/// The ordinary owned-text runtime, extended only for programs that append.
pub(super) fn emit_owner_runtime<O: COutput>(
    output: &mut O,
    program: &ResolvedProgram,
    strings: StringRuntimeSelection,
) {
    let runtime = text_allocation::constructors(strings, NATIVE_LENGTH_DELIMITED_STRING_RUNTIME_C);
    let used = used(program, strings);
    if used.appends {
        output.push_str("#define SPX_STRING_GROWN_V1 (UINT64_C(1) << 63)\n");
        output.push_str(&runtime.replacen(LENGTH_READ, MASKED_LENGTH_READ, 1));
        output.push_str(&text_allocation::constructors(strings, APPEND_RUNTIME_C));
        if used.characters {
            output.push_str(SCALAR_RUNTIME_C);
            output.push_str(CHAR_RUNTIME_C);
        }
        if used.pieces {
            output.push_str(&text_allocation::constructors(strings, PIECES_RUNTIME_C));
        }
    } else {
        output.push_str(&runtime);
    }
    if used.digits || inline_conversions(program, strings).0 {
        output.push_str(DIGITS_RUNTIME_C);
    }
}

impl<O: COutput> CEmitter<'_, O> {
    /// Give `temporary` its own text from `source`, which the owned read
    /// `expression` names: a copy, or the text itself where nothing reads it later.
    pub(super) fn emit_owned_text_read(
        &mut self,
        expression: &ExpressionId,
        temporary: &str,
        source: &str,
    ) -> Result<(), Diagnostic> {
        let moved = (self.bytes_plan)
            .filter(|_| self.string_appends.contains(expression))
            .and_then(|plan| plan.string_consumed(source));
        if let Some(consumed) = moved {
            self.line(&format!("{temporary} = {source};"));
            self.line(&consumed);
            return Ok(());
        }
        self.line(&format!("{temporary} = spx_string_clone({source});"));
        self.emit_text_allocation_check(temporary)
    }

    /// Refuse a join over the longest text before it takes its two owners. The
    /// profiles left out have their own smaller bound.
    pub(super) fn emit_text_join_check(
        &mut self,
        left: &str,
        right: &str,
    ) -> Result<(), Diagnostic> {
        let size = format!("spx_string_length_v10({right})");
        self.emit_text_size_check(left, &size, &[right])
    }

    /// The same for `size` more bytes, for which `owners` are released as well.
    fn emit_text_size_check(
        &mut self,
        left: &str,
        size: &str,
        owners: &[&str],
    ) -> Result<(), Diagnostic> {
        let size = format!("spx_string_length_v10({left}) + {size}");
        let mut released = vec![left];
        released.extend(owners);
        self.emit_text_limit(&size, &released)
    }

    /// Release `owners` and leave if `size` is over the longest text.
    fn emit_text_limit(&mut self, size: &str, owners: &[&str]) -> Result<(), Diagnostic> {
        let strings = self.output_profile.string_runtime();
        if !strings.length_delimited || strings.resource_strings || strings.selected_final_utf8 {
            return Ok(());
        }
        self.line(&format!(
            "if ({size} > UINT64_C({})) {{",
            crate::string_ops::MAX_TEXT_BYTES
        ));
        self.indent += 1;
        for owner in owners {
            self.string_drop(owner);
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
        self.emit_append_call(temporary, left, &call, &[right])
    }

    fn emit_append_call(
        &mut self,
        temporary: &str,
        left: &str,
        call: &str,
        owners: &[&str],
    ) -> Result<(), Diagnostic> {
        self.line(&format!("{temporary} = {call};"));
        if let Some(leave) = self.text_memory_leave()? {
            self.line(&format!("if ({temporary} == NULL) {{"));
            self.indent += 1;
            self.string_drop(left);
            for owner in owners {
                self.string_drop(owner);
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
        for owner in owners {
            self.string_drop(owner);
        }
        Ok(())
    }

    /// Evaluate `piece`, which the append `expression` adds to the text `left`, if
    /// it needs no text of its own. The slots that the plan holds for one then stay
    /// empty.
    pub(super) fn emit_appended_piece(
        &mut self,
        piece: &ResolvedExpr,
        left: &str,
        expression: &ExpressionId,
    ) -> Result<Option<Piece>, Diagnostic> {
        if !self.string_appends.contains(expression) {
            return Ok(None);
        }
        let mut pieces = Vec::new();
        joined_pieces(piece, expression, 1, &mut pieces);
        if pieces.len() == 1 {
            return self.emit_piece_in_place(piece);
        }
        // A piece that is read where it is must stay there until the last one is
        // ready. A text of its own must meet no way to leave, because the plan
        // expects it in the slot of the inner join by then.
        let mut own = BTreeSet::new();
        for (at, (piece, ..)) in pieces.iter().enumerate() {
            let later = &pieces[at + 1..];
            let kept = match self.reads_in_place(piece) {
                Some(named) => !named || later.iter().all(|(piece, ..)| keeps_owners(piece)),
                None => false,
            };
            if !kept {
                if !own.is_empty() || !later.iter().all(|(piece, ..)| is_quiet(piece)) {
                    return Ok(None);
                }
                own.insert(piece.id.clone());
            }
        }
        let mut held = Vec::with_capacity(pieces.len());
        self.emit_joined(piece, (expression, 1), left, &own, true, &mut held)?;
        Ok(Some(Piece::Joined(held)))
    }

    /// Evaluate the pieces of `piece` in order into `held`. `last` says that no
    /// piece follows which can leave.
    fn emit_joined(
        &mut self,
        piece: &ResolvedExpr,
        (call, index): (&ExpressionId, usize),
        left: &str,
        own: &BTreeSet<ExpressionId>,
        last: bool,
        held: &mut Vec<Held>,
    ) -> Result<(), Diagnostic> {
        if let Some((crate::string_ops::StringOp::Concat, [first, second])) = text_call(piece) {
            let from = held.len();
            let mut rest = Vec::new();
            joined_pieces(second, &piece.id, 1, &mut rest);
            let quiet = last && rest.iter().all(|(piece, ..)| is_quiet(piece));
            self.emit_joined(first, (&piece.id, 0), left, own, quiet, held)?;
            self.emit_joined(second, (&piece.id, 1), left, own, last, held)?;
            // This join is refused before a later piece is evaluated.
            if !last && held[from..].iter().any(|piece| piece.long) {
                let size = joined_size(&held[from..]);
                let previous = self.active_expression.replace(piece.id.clone());
                let checked = self.emit_text_limit(&size, &[left]);
                self.active_expression = previous;
                checked?;
            }
            return Ok(());
        }
        if own.contains(&piece.id) {
            let value = self.emit_expr(piece)?;
            self.require_type(&value.ty, &ResolvedType::String, "appended text")?;
            let value =
                self.stage_bytes_call_argument(call, index, piece, hir::OwnershipMode::Own, value)?;
            held.push(Held {
                size: format!("spx_string_length_v10({})", value.code),
                data: value.code.clone(),
                owner: Some(value.code),
                long: true,
            });
            return Ok(());
        }
        let long = self.reads_in_place(piece) == Some(true);
        let (data, size) = match self.emit_piece_in_place(piece)? {
            Some(Piece::Bytes { data, size }) => (data, size),
            Some(Piece::Scalar(scalar)) => self.snapshot_scalar_bytes(&scalar),
            _ => return Err(backend_error("appended piece needs a text of its own")),
        };
        held.push(Held {
            data,
            size,
            owner: None,
            long,
        });
        Ok(())
    }

    fn snapshot_scalar_bytes(&mut self, scalar: &str) -> (String, String) {
        let text = format!("spx_internal_{}", self.next_local);
        let size = format!("spx_internal_{}", self.next_local + 1);
        self.next_local += 2;
        self.line(&format!("char {text}[4];"));
        self.line(&format!(
            "const uint64_t {size} = spx_append_scalar_v1({text}, {scalar});"
        ));
        (text, size)
    }

    /// Whether `emit_piece_in_place` serves `piece`, and if so whether its bytes
    /// belong to an owner that a later piece could end.
    fn reads_in_place(&self, piece: &ResolvedExpr) -> Option<bool> {
        use crate::string_ops::StringOp;
        match &piece.kind {
            ResolvedExprKind::String(_) => Some(false),
            ResolvedExprKind::Place(_)
                if piece.ty == ResolvedType::String
                    && piece.ownership == hir::OwnershipMode::Own
                    && !self.string_owner_moves.contains(&piece.id)
                    && !self.string_condition_reads.contains(&piece.id) =>
            {
                Some(true)
            }
            _ => match text_call(piece)? {
                (StringOp::FromChar | StringOp::FromI64 | StringOp::FromUsize, [_]) => Some(false),
                (StringOp::FromStr, [_]) | (StringOp::Slice, [_, _, _]) => Some(true),
                _ => None,
            },
        }
    }

    /// The key `args[1]` of a map operation without a text of its own: a view whose
    /// C code is the address and the number of its bytes. `None` if it needs one.
    pub(super) fn emit_key_in_place(
        &mut self,
        args: &[ResolvedExpr],
    ) -> Result<Option<CValue>, Diagnostic> {
        if !self.output_profile.string_runtime().reads_in_place() {
            return Ok(None);
        }
        let Some((key, later)) = args.get(1..).and_then(<[ResolvedExpr]>::split_first) else {
            return Ok(None);
        };
        let bytes = self.emit_borrowed_text(key, later, false)?;
        Ok(bytes.map(|(data, size)| CValue {
            code: format!("{data}, {size}"),
            ty: ResolvedType::Str,
        }))
    }

    /// Evaluate the text `piece` without a copy, as the address and the number of
    /// its bytes, if they stay where they are while `later` is evaluated.
    pub(super) fn emit_borrowed_text(
        &mut self,
        piece: &ResolvedExpr,
        later: &[ResolvedExpr],
        format_field: bool,
    ) -> Result<Option<(String, String)>, Diagnostic> {
        let stays = match self.reads_in_place(piece) {
            Some(named) => !named || later.iter().all(keeps_owners),
            None => false,
        };
        let scalar = matches!(
            text_call(piece),
            Some((crate::string_ops::StringOp::FromChar, _))
        );
        if !stays || (scalar && !format_field) {
            return Ok(None);
        }
        match self.emit_piece_in_place(piece)? {
            Some(Piece::Bytes { data, size }) => Ok(Some((data, size))),
            Some(Piece::Scalar(value)) if format_field => {
                Ok(Some(self.snapshot_scalar_bytes(&value)))
            }
            _ => Err(backend_error("borrowed text needs a text of its own")),
        }
    }

    /// Evaluate `piece` if its bytes can be read where they are: a literal, a named
    /// text, a view, a slice, a character or a number.
    fn emit_piece_in_place(&mut self, piece: &ResolvedExpr) -> Result<Option<Piece>, Diagnostic> {
        use crate::string_ops::StringOp;
        if self.reads_in_place(piece).is_none() {
            return Ok(None);
        }
        match &piece.kind {
            ResolvedExprKind::String(value) => {
                return Ok(Some(Piece::Bytes {
                    data: format!("\"{}\"", c_string(value)),
                    size: format!("UINT64_C({})", value.len()),
                }));
            }
            ResolvedExprKind::Place(place) => {
                let value = self.emit_place(place)?;
                self.require_type(&value.ty, &ResolvedType::String, "appended text")?;
                return Ok(Some(Piece::Bytes {
                    size: format!("spx_string_length_v10({})", value.code),
                    data: value.code,
                }));
            }
            _ => {}
        }
        let Some((op, args)) = text_call(piece) else {
            return Ok(None);
        };
        Ok(match (op, args) {
            (StringOp::FromChar, [scalar]) => {
                let value = self.emit_expr(scalar)?;
                self.require_type(&value.ty, &ResolvedType::Char, "appended character")?;
                Some(Piece::Scalar(value.code))
            }
            (StringOp::FromStr, [view]) => {
                let value = self.emit_expr(view)?;
                self.require_type(&value.ty, &ResolvedType::Str, "appended view")?;
                Some(Piece::Bytes {
                    data: format!("(const char *)({}).data", value.code),
                    size: format!("({}).len", value.code),
                })
            }
            (StringOp::FromI64 | StringOp::FromUsize, [number]) => {
                let value = self.emit_expr(number)?;
                self.require_type(&value.ty, &op.param_types()[0], "appended number")?;
                let kind = if op == StringOp::FromI64 {
                    "i64"
                } else {
                    "usize"
                };
                let text = format!("spx_internal_{}", self.next_local);
                let start = format!("spx_internal_{}", self.next_local + 1);
                self.next_local += 2;
                self.line(&format!("char {text}[20];"));
                self.line(&format!(
                    "const uint64_t {start} = spx_append_{kind}_v1({text}, {});",
                    value.code
                ));
                Some(Piece::Bytes {
                    data: format!("{text} + {start}"),
                    size: format!("UINT64_C(20) - {start}"),
                })
            }
            (StringOp::Slice, [text, start, end]) => {
                let text = match self.emit_view_operand(text)? {
                    Some(view) => view,
                    None => self.emit_expr(text)?,
                };
                let start = self.emit_expr(start)?;
                let end = self.emit_expr(end)?;
                self.require_type(&start.ty, &ResolvedType::I64, "appended slice start")?;
                self.require_type(&end.ty, &ResolvedType::I64, "appended slice end")?;
                let span = self.text_span(&text);
                self.line(&format!(
                    "spx_status = spx_string_slice_check_v1(spx_ctx, {span}, {}, {});",
                    start.code, end.code
                ));
                self.emit_operation_failure_check_at(&piece.id)?;
                let data = if text.ty == ResolvedType::Str {
                    format!("(const char *)({}).data", text.code)
                } else {
                    text.code
                };
                Some(Piece::Bytes {
                    data: format!("{data} + ({})", start.code),
                    size: format!("(uint64_t)(({}) - ({}))", end.code, start.code),
                })
            }
            _ => None,
        })
    }

    /// Append `piece` to `left`. The caller applies the plan to `temporary`.
    pub(super) fn emit_piece_append(
        &mut self,
        temporary: &str,
        left: &str,
        piece: &Piece,
    ) -> Result<(), Diagnostic> {
        let (size, call) = match piece {
            Piece::Scalar(scalar) => (
                format!("spx_scalar_size_v1({scalar})"),
                format!("spx_string_append_char({left}, {scalar})"),
            ),
            Piece::Bytes { data, size } => (
                size.clone(),
                format!("spx_string_append_bytes({left}, {data}, {size})"),
            ),
            Piece::Joined(held) => {
                let owners: Vec<&str> = (held.iter())
                    .filter_map(|piece| piece.owner.as_deref())
                    .collect();
                self.emit_text_size_check(left, &joined_size(held), &owners)?;
                let pieces = format!("spx_internal_{}", self.next_local);
                self.next_local += 1;
                self.line(&format!("const struct spx_piece_v1 {pieces}[] = {{"));
                for piece in held {
                    self.line(&format!("    {{ {}, {} }},", piece.data, piece.size));
                }
                self.line("};");
                let call = format!(
                    "spx_string_append_pieces_v1({left}, {pieces}, UINT64_C({}))",
                    held.len()
                );
                return self.emit_append_call(temporary, left, &call, &owners);
            }
        };
        self.emit_text_size_check(left, &size, &[])?;
        self.emit_append_call(temporary, left, &call, &[])
    }
}
