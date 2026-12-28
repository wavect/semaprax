//! Closed, compile-time scanner for `string_format` literals.
//!
//! The retained HIR contains the decoded source literal, never these derived
//! pieces. Every consumer reparses it, so a cached recipe cannot become an
//! authority separate from the canonical source expression.

use std::borrow::Cow;

pub(crate) const NAME: &str = "string_format";
pub(crate) const ID: &str = "core.string.format.literal.v1";
pub(crate) const MAX_TEMPLATE_BYTES: usize = 65_536;
pub(crate) const MAX_FIELDS: usize = 32;

pub(crate) fn operation_id() -> &'static crate::hir::DeclarationId {
    static IDENTITY: std::sync::LazyLock<crate::hir::DeclarationId> =
        std::sync::LazyLock::new(|| {
            crate::hir::DeclarationId::compiler(crate::hir::CompilerDeclaration::LiteralFormat)
        });
    &IDENTITY
}

pub(crate) fn resolved_params(args: &[crate::hir::ResolvedExpr]) -> Vec<crate::hir::ResolvedParam> {
    args.iter()
        .enumerate()
        .map(|(index, arg)| crate::hir::ResolvedParam {
            id: crate::hir::ValueId::intrinsic_parameter(ID, index),
            name: format!("value{index}"),
            ownership: if arg.ty == crate::hir::ResolvedType::String {
                crate::hir::OwnershipMode::Own
            } else {
                crate::hir::OwnershipMode::Value
            },
            ty: arg.ty.clone(),
            span: arg.span,
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ScanError {
    TooLong,
    TooManyFields,
    InvalidBrace,
    Capacity,
}

impl ScanError {
    pub(crate) const fn message(self) -> &'static str {
        match self {
            Self::TooLong => "string_format literal exceeds 65536 decoded UTF-8 bytes",
            Self::TooManyFields => "string_format literal exceeds 32 fields",
            Self::InvalidBrace => "string_format literal permits only {}, {{, and }} braces",
            Self::Capacity => "string_format scanner exceeds its builder budget",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Piece<'a> {
    Literal(Cow<'a, str>),
    Field,
}

/// Both counting and rendering make this one reservation before scanning.
pub(crate) fn scan_counts(template: &str) -> Result<ScanCounts, ScanError> {
    if template.len() > MAX_TEMPLATE_BYTES {
        return Err(ScanError::TooLong);
    }
    let scratch_bound = template
        .len()
        .saturating_mul(2)
        .saturating_add((2 * MAX_FIELDS + 1) * std::mem::size_of::<Piece>());
    if !crate::bounded_output::reserve_active_required(scratch_bound) {
        return Err(ScanError::Capacity);
    }
    scan_with(template, |_| {})
}

/// Visit source ranges between fields. Count escaped brace pairs so emitted
/// literals can use their exact decoded size. Braces are ASCII byte boundaries.
fn scan_with<'a>(
    template: &'a str,
    mut emit: impl FnMut(Fragment<'a>),
) -> Result<ScanCounts, ScanError> {
    try_scan_with(
        template,
        |error| error,
        |fragment| {
            emit(fragment);
            Ok(())
        },
    )
}

fn try_scan_with<'a, E>(
    template: &'a str,
    invalid: impl Fn(ScanError) -> E,
    mut emit: impl FnMut(Fragment<'a>) -> Result<(), E>,
) -> Result<ScanCounts, E> {
    let mut cursor = 0;
    let mut literal_start = 0;
    let mut escapes = 0;
    let mut first_escape = 0;
    let bytes = template.as_bytes();
    let mut fields = 0;
    let mut pieces = 0;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'{' | b'}' => {
                match (bytes[cursor], bytes.get(cursor + 1).copied()) {
                    (b'{', Some(b'{')) | (b'}', Some(b'}')) => {
                        if escapes == 0 {
                            first_escape = cursor - literal_start;
                        }
                        escapes += 1;
                    }
                    (b'{', Some(b'}')) => {
                        if fields == MAX_FIELDS {
                            return Err(invalid(ScanError::TooManyFields));
                        }
                        if literal_start < cursor {
                            emit(Fragment::Literal {
                                raw: &template[literal_start..cursor],
                                escapes,
                                first_escape,
                            })?;
                            pieces += 1;
                        }
                        emit(Fragment::Field)?;
                        fields += 1;
                        pieces += 1;
                        literal_start = cursor + 2;
                        escapes = 0;
                    }
                    _ => return Err(invalid(ScanError::InvalidBrace)),
                }
                cursor += 2;
            }
            _ => cursor += 1,
        }
    }
    if literal_start < cursor || pieces == 0 {
        emit(Fragment::Literal {
            raw: &template[literal_start..],
            escapes,
            first_escape,
        })?;
        pieces += 1;
    }
    Ok(ScanCounts { fields, pieces })
}

enum Fragment<'a> {
    Literal {
        raw: &'a str,
        escapes: usize,
        first_escape: usize,
    },
    Field,
}

pub(crate) struct ScanCounts {
    pub(crate) fields: usize,
    pub(crate) pieces: usize,
}

/// The original scanner reservation covers both passes. Bind the emission
/// pass to exactly the bytes whose grammar and arity were checked up front.
pub(crate) struct Rendering<'a> {
    template: &'a str,
    counts: ScanCounts,
}

impl<'a> Rendering<'a> {
    pub(crate) fn new(template: &'a str) -> Result<Self, ScanError> {
        Ok(Self {
            template,
            counts: scan_counts(template)?,
        })
    }

    pub(crate) fn fields(&self) -> usize {
        self.counts.fields
    }

    pub(crate) fn emit<E>(
        self,
        invalid: impl Fn(ScanError) -> E,
        mut emit: impl FnMut(Piece<'a>) -> Result<(), E>,
    ) -> Result<(), E> {
        try_scan_with(self.template, invalid, |fragment| emit(fragment.decode()))?;
        Ok(())
    }
}

impl<'a> Fragment<'a> {
    /// Borrow plain literals and decode doubled braces into one owned string.
    fn decode(self) -> Piece<'a> {
        match self {
            Fragment::Literal {
                raw, escapes: 0, ..
            } => Piece::Literal(Cow::Borrowed(raw)),
            Fragment::Literal {
                raw,
                escapes,
                first_escape,
            } => {
                let mut decoded = String::with_capacity(raw.len() - escapes);
                decoded.push_str(&raw[..first_escape]);
                let mut chars = raw[first_escape..].chars();
                while let Some(ch) = chars.next() {
                    decoded.push(ch);
                    if matches!(ch, '{' | '}') {
                        chars.next();
                    }
                }
                Piece::Literal(Cow::Owned(decoded))
            }
            Fragment::Field => Piece::Field,
        }
    }
}

/// A second walk over the same immutable bytes avoids geometric growth and
/// its replacement overlap without reserving 65 slots for a single literal.
pub(crate) fn scan_for_rendering(template: &str) -> Result<(Vec<Piece<'_>>, usize), ScanError> {
    let counts = scan_counts(template)?;
    let mut pieces = Vec::with_capacity(counts.pieces);
    scan_with(template, |fragment| pieces.push(fragment.decode()))?;
    Ok((pieces, counts.fields))
}

#[cfg(test)]
pub(crate) fn scan(template: &str) -> Result<Vec<Piece<'_>>, ScanError> {
    scan_for_rendering(template).map(|(pieces, _)| pieces)
}

#[cfg(test)]
pub(crate) fn field_count(pieces: &[Piece<'_>]) -> usize {
    pieces
        .iter()
        .filter(|piece| matches!(piece, Piece::Field))
        .count()
}

pub(crate) fn functions_use<'a>(
    functions: impl IntoIterator<Item = &'a crate::hir::ResolvedFunction>,
) -> bool {
    let mut pending = Vec::new();
    for function in functions {
        for root in std::iter::once(&function.body)
            .chain(&function.requires)
            .chain(&function.ensures)
        {
            pending.push(root);
            while let Some(next) = pending.pop() {
                if matches!(
                    next.kind,
                    crate::hir::ResolvedExprKind::LiteralFormat { .. }
                ) {
                    return true;
                }
                crate::hir::push_resolved_expression_children_in_authored_order(next, &mut pending);
            }
        }
    }
    false
}

/// Ordinary concat renewals and direct formatter-owned Place operands move
/// their authenticated source generation. This is derived from typed HIR, not
/// from attached cleanup flags or a callee name on an ordinary Call node.
#[cfg(test)]
pub(crate) fn moving_string_operands(
    function: &crate::hir::ResolvedFunction,
) -> std::collections::BTreeSet<crate::hir::ExpressionId> {
    checked_moving_string_operands(function).expect("unlimited test inventory")
}

/// Each fresh take or direct formatter transfer reserves a tree node before
/// cloning the shared ID. This does not fund legacy concat or walk scratch.
pub(crate) fn checked_moving_string_operands(
    function: &crate::hir::ResolvedFunction,
) -> Result<std::collections::BTreeSet<crate::hir::ExpressionId>, crate::diagnostic::Diagnostic> {
    use crate::cleanup_plan::compiler_btree_node_upper;
    use crate::hir::{ExpressionId, OwnershipMode, ResolvedExprKind, ResolvedType};
    let mut operands = crate::string_ops::same_owner_concat_operands(function);
    let mut insert = |id: &ExpressionId| {
        if operands.contains(id) {
            return true;
        }
        let Some(bytes) = compiler_btree_node_upper::<ExpressionId, ()>() else {
            crate::bounded_output::refuse_active_required(usize::MAX);
            return false;
        };
        if !crate::bounded_output::reserve_active_required(bytes) {
            return false;
        }
        operands.insert(id.clone());
        true
    };
    let mut refused = false;
    crate::hir::function_value::walk(function, |expression| {
        if refused {
            return;
        }
        if let Some(argument) = crate::string_ops::take::operand(expression) {
            refused = !insert(&argument.id);
        } else if let ResolvedExprKind::LiteralFormat { args, .. } = &expression.kind {
            for argument in args {
                if argument.ty == ResolvedType::String
                    && argument.ownership == OwnershipMode::Own
                    && matches!(argument.kind, ResolvedExprKind::Place(_))
                    && !insert(&argument.id)
                {
                    refused = true;
                    break;
                }
            }
        }
    });
    if refused {
        // The active ledger owns the first capacity receipt. Do not allocate
        // another message while propagating its selected refusal.
        Err(crate::diagnostic::Diagnostic::io("SPX-H006", String::new()))
    } else {
        Ok(operands)
    }
}

pub(crate) fn accepts_ast_type(ty: &crate::ast::Type) -> bool {
    matches!(
        ty,
        crate::ast::Type::I64
            | crate::ast::Type::U8
            | crate::ast::Type::Usize
            | crate::ast::Type::Bool
            | crate::ast::Type::String
    )
}

pub(crate) fn accepts_hir_type(ty: &crate::hir::ResolvedType) -> bool {
    matches!(
        ty,
        crate::hir::ResolvedType::I64
            | crate::hir::ResolvedType::U8
            | crate::hir::ResolvedType::Usize
            | crate::hir::ResolvedType::Bool
            | crate::hir::ResolvedType::String
    )
}

mod funded;
pub(crate) use funded::checked_moving_string_operands_funded;
pub(crate) use funded::moving_into;

#[cfg(test)]
mod move_tests;

#[cfg(test)]
pub(crate) use funded::work::checked_moving_string_operands_funded_with_work;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bounded_output::with_limit_usage_refusal;

    mod helper_layout;

    fn reference_scan(template: &str) -> Result<Vec<Piece<'_>>, ScanError> {
        if template.len() > MAX_TEMPLATE_BYTES {
            return Err(ScanError::TooLong);
        }
        let mut chars = template.chars();
        let mut fields = 0;
        let mut literal = String::new();
        let mut pieces = Vec::new();
        while let Some(ch) = chars.next() {
            match ch {
                '{' | '}' => match chars.next() {
                    Some(next) if next == ch => literal.push(ch),
                    Some('}') if ch == '{' => {
                        fields += 1;
                        if fields > MAX_FIELDS {
                            return Err(ScanError::TooManyFields);
                        }
                        if !literal.is_empty() {
                            pieces.push(Piece::Literal(std::mem::take(&mut literal).into()));
                        }
                        pieces.push(Piece::Field);
                    }
                    _ => return Err(ScanError::InvalidBrace),
                },
                _ => literal.push(ch),
            }
        }
        if !literal.is_empty() || pieces.is_empty() {
            pieces.push(Piece::Literal(literal.into()));
        }
        Ok(pieces)
    }

    fn assert_matches_reference(template: &str) {
        let expected = reference_scan(template).map(|pieces| {
            let fields = field_count(&pieces);
            (pieces, fields)
        });
        assert_eq!(scan_for_rendering(template), expected);
        assert_eq!(
            scan_counts(template).map(|counts| (counts.fields, counts.pieces)),
            expected.map(|(pieces, fields)| (fields, pieces.len())),
        );
    }

    #[test]
    fn closed_scanner_preserves_utf8_nul_and_escape_order() {
        assert_eq!(
            scan("é\0{{{}}}").unwrap(),
            vec![
                Piece::Literal("é\0{".into()),
                Piece::Field,
                Piece::Literal("}".into())
            ]
        );
        assert_eq!(field_count(&scan(&"{}".repeat(32)).unwrap()), 32);
        assert_eq!(scan(&"{}".repeat(33)), Err(ScanError::TooManyFields));
        assert_eq!(scan(&"a".repeat(65_537)), Err(ScanError::TooLong));
        for invalid in ["{", "}", "{0}", "{name}", "{ }", "{{}", "{}}"] {
            assert_eq!(scan(invalid), Err(ScanError::InvalidBrace), "{invalid}");
        }
    }

    #[test]
    fn scanner_matches_independent_grouping_on_braces_and_byte_boundaries() {
        fn exhaust(template: &mut String, remaining: usize) {
            assert_matches_reference(template);
            if remaining == 0 {
                return;
            }
            for ch in ['{', '}', 'x', 'é', '\0'] {
                template.push(ch);
                exhaust(template, remaining - 1);
                template.pop();
            }
        }
        exhaust(&mut String::new(), 6);

        let all_fields = "{}".repeat(MAX_FIELDS);
        let max_bytes = format!("{}{{}}", "é".repeat((MAX_TEMPLATE_BYTES - 2) / 2));
        assert_eq!(max_bytes.len(), MAX_TEMPLATE_BYTES);
        for sample in [
            all_fields.clone(),
            format!("{all_fields}{{}}"),
            format!("{all_fields}}}{{}}"),
            format!("{all_fields}{{}}}}"),
            max_bytes.clone(),
            format!("{max_bytes}\0"),
        ] {
            assert_matches_reference(&sample);
        }
    }

    #[test]
    fn literal_format_rendering_allocates_only_exact_prepaid_pieces_and_decoded_bytes() {
        use crate::test_allocation_observer::{measure, Metrics};

        let full = "x{}".repeat(MAX_FIELDS) + "x";
        let extra = "{}".repeat(MAX_FIELDS + 1);
        let long = "x".repeat(MAX_TEMPLATE_BYTES + 1);
        let slot = std::mem::size_of::<Piece>();
        // (fields, pieces), requested bytes in owned decoded fragments.
        for (template, shape, decoded) in [
            ("", Ok((0, 1)), 0),
            ("é\0", Ok((0, 1)), 0),
            ("é\0{{{}}}", Ok((1, 3)), 5),
            (full.as_str(), Ok((32, 65)), 0),
            ("x{}y{", Err(ScanError::InvalidBrace), 0),
            (extra.as_str(), Err(ScanError::TooManyFields), 0),
            (long.as_str(), Err(ScanError::TooLong), 0),
        ] {
            let invoice = 2 * template.len() + (2 * MAX_FIELDS + 1) * slot;
            for limit in [invoice - 1, invoice] {
                let expected = if template.len() <= MAX_TEMPLATE_BYTES && limit < invoice {
                    Err(ScanError::Capacity)
                } else {
                    shape
                };
                let ((count, counted), refused, used, receipt) =
                    with_limit_usage_refusal(limit, || {
                        measure(|| scan_counts(template).map(|c| (c.fields, c.pieces)))
                    });
                assert_eq!(count, expected);
                assert_eq!(counted, Metrics::default());
                let ((render, observed), failed, charged, refusal) =
                    with_limit_usage_refusal(limit, || measure(|| scan_for_rendering(template)));
                assert_eq!((failed, charged, refusal), (refused, used, receipt));
                let paid = template.len() <= MAX_TEMPLATE_BYTES && limit == invoice;
                assert_eq!(used, if paid { invoice } else { 0 });
                assert_eq!(failed, expected == Err(ScanError::Capacity));
                match render {
                    Ok((pieces, fields)) => {
                        assert_eq!(Ok((fields, pieces.len())), expected);
                        assert_eq!(pieces.capacity(), pieces.len());
                        let bytes = pieces.len() * slot + decoded;
                        assert!(!observed.invalid);
                        assert_eq!(observed.reallocations, 0);
                        assert_eq!(observed.allocated, bytes);
                        assert_eq!(observed.live, bytes);
                        assert_eq!(observed.highwater, bytes);
                        assert!(bytes <= used);
                    }
                    Err(reason) => {
                        assert_eq!(Err(reason), expected);
                        assert_eq!(observed, Metrics::default());
                    }
                }
            }
        }
    }

    #[test]
    fn literal_format_streaming_retains_only_the_current_fragment_and_stops_on_error() {
        use crate::test_allocation_observer::{measure, Metrics};
        let dense = "{{}}".repeat(MAX_TEMPLATE_BYTES / 4);
        let full = "é{{}}\0{}".repeat(MAX_FIELDS) + "}}";
        for template in [
            "",
            "é\0",
            "{}{}{}{}{}",
            "é{{}}\0{}x{}{{{}y{}z{}",
            &full,
            &dense,
        ] {
            let expected = reference_scan(template).unwrap();
            let slot = std::mem::size_of::<Piece>();
            let invoice = 2 * template.len() + (2 * MAX_FIELDS + 1) * slot;
            for limit in [invoice - 1, invoice] {
                let ((vector, old), refused, used, receipt) =
                    with_limit_usage_refusal(limit, || {
                        measure(|| {
                            scan_for_rendering(template).map(|(pieces, fields)| {
                                assert_eq!(pieces, expected);
                                fields
                            })
                        })
                    });
                let mut seen = 0;
                let ((stream, new), failed, charged, refusal) =
                    with_limit_usage_refusal(limit, || {
                        measure(|| {
                            let rendering = Rendering::new(template)?;
                            let fields = rendering.fields();
                            rendering.emit(
                                |e| e,
                                |piece| {
                                    assert_eq!(piece, expected[seen]);
                                    seen += 1;
                                    Ok(())
                                },
                            )?;
                            Ok::<_, ScanError>(fields)
                        })
                    });
                assert_eq!(
                    (stream, failed, charged, refusal),
                    (vector, refused, used, receipt)
                );
                if limit < invoice {
                    assert_eq!(stream, Err(ScanError::Capacity));
                    assert_eq!(seen, 0);
                    assert_eq!(new, Metrics::default());
                    continue;
                }
                assert_eq!(charged, invoice);
                assert_eq!(stream, Ok(field_count(&expected)));
                assert_eq!(seen, expected.len());
                for metrics in [old, new] {
                    assert!(!metrics.invalid);
                    assert_eq!(metrics.reallocations, 0);
                    assert_eq!(metrics.live, 0);
                    assert_eq!(metrics.allocated, metrics.freed);
                }
                assert_eq!(old.allocated, new.allocated + slot * seen);
                assert_eq!(old.allocations, new.allocations + 1);
                let peak = scan(template)
                    .unwrap()
                    .iter()
                    .map(|piece| match piece {
                        Piece::Literal(Cow::Owned(text)) => text.len(),
                        _ => 0,
                    })
                    .max()
                    .unwrap();
                assert_eq!(new.highwater, peak);
                eprintln!(
                    "OPT3321 fields={stream:?} pieces={seen} vector={old:?} streamed={new:?}"
                );
            }
        }

        // Two decoded fragments around a field. Refuse each piece in turn,
        // including the final trailing literal, with a distinct worker error.
        for fail in 0..3 {
            let mut seen = 0;
            let (result, stats) = measure(|| {
                Rendering::new("{{{}}}").unwrap().emit(
                    |_| usize::MAX,
                    |piece| {
                        std::hint::black_box(piece);
                        let i = seen;
                        seen += 1;
                        if i == fail {
                            Err(i)
                        } else {
                            Ok(())
                        }
                    },
                )
            });
            assert_eq!(result, Err(fail));
            assert_eq!(seen, fail + 1);
            assert!(!stats.invalid);
            assert_eq!(stats.allocations, if fail == 2 { 2 } else { 1 });
            assert_eq!(stats.live, 0);
            assert_eq!(stats.allocated, stats.freed);
        }
    }

    #[test]
    fn counting_and_materializing_preserve_the_exact_scanner_reservation() {
        let extra_field = "{}".repeat(MAX_FIELDS + 1);
        let overlong = format!("{{{}", "x".repeat(MAX_TEMPLATE_BYTES));
        for template in ["", "é\0{{{}}}", "{", &extra_field, &overlong] {
            let invoice = 2 * template.len() + (2 * MAX_FIELDS + 1) * std::mem::size_of::<Piece>();
            for limit in [0, invoice - 1, invoice] {
                let expected = if template.len() > MAX_TEMPLATE_BYTES {
                    Err(ScanError::TooLong)
                } else if limit < invoice {
                    Err(ScanError::Capacity)
                } else {
                    reference_scan(template).map(|pieces| (field_count(&pieces), pieces.len()))
                };
                let count = with_limit_usage_refusal(limit, || {
                    scan_counts(template).map(|counts| (counts.fields, counts.pieces))
                });
                let emit = with_limit_usage_refusal(limit, || {
                    scan(template).map(|pieces| (field_count(&pieces), pieces.len()))
                });
                assert_eq!(count, emit);
                assert_eq!(count.0, expected);
                if matches!(expected, Err(ScanError::Capacity)) {
                    let refusal = count.3.unwrap();
                    assert!(count.1);
                    assert_eq!(count.2, 0);
                    assert_eq!(
                        (
                            refusal.requested,
                            refusal.remaining,
                            refusal.floor,
                            refusal.stage
                        ),
                        (invoice, limit, 0, None)
                    );
                } else {
                    assert!(!count.1);
                    let used = if matches!(expected, Err(ScanError::TooLong)) {
                        0
                    } else {
                        invoice
                    };
                    assert_eq!((count.2, count.3), (used, None));
                }
            }
        }
    }
}
