//! Checked arithmetic scratch discovery for ordinary Core-Wasm lowering.
//!
//! This is separate from byte emission so every profile reserves the same
//! locals from one structural HIR traversal.

use crate::ast::{BinaryOp, UnaryOp};
use crate::hir::{ResolvedExpr, ResolvedExprKind, ResolvedType};

/// Prevent a mismatched unsigned operand or an unsupported operator from
/// falling through to an i64 helper or a signed comparison.
pub(super) fn check_u32_binary(
    op: BinaryOp,
    left: &ResolvedType,
    right: &ResolvedType,
    result: &ResolvedType,
) -> Result<(), crate::diagnostic::Diagnostic> {
    if *left != ResolvedType::U32 && *right != ResolvedType::U32 {
        return Ok(());
    }
    if *left == ResolvedType::U32
        && *right == ResolvedType::U32
        && match op {
            BinaryOp::Add => *result == ResolvedType::U32,
            BinaryOp::Eq
            | BinaryOp::Ne
            | BinaryOp::Lt
            | BinaryOp::Le
            | BinaryOp::Gt
            | BinaryOp::Ge => *result == ResolvedType::Bool,
            _ => false,
        }
    {
        return Ok(());
    }
    Err(crate::diagnostic::Diagnostic::io(
        "SPX-W102",
        "invalid unsigned 32-bit binary operation",
    ))
}

/// Whether a function body or contract contains i32 arithmetic that needs the
/// reserved i64 scratch pair.
pub(super) fn needs_i32_wide_scratch(expression: &ResolvedExpr) -> bool {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            ResolvedExprKind::LexicalExit { value, .. } => pending.extend(value.as_deref()),
            ResolvedExprKind::Unary { op, value } => {
                if *op == UnaryOp::Neg && value.ty == ResolvedType::I32 {
                    return true;
                }
                pending.push(value);
            }
            ResolvedExprKind::Binary { op, left, right } => {
                if matches!(
                    op,
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem
                ) && left.ty == ResolvedType::I32
                {
                    return true;
                }
                pending.push(left);
                pending.push(right);
            }
            ResolvedExprKind::Closure { captures, .. } => {
                pending.extend(captures.iter().map(|capture| &capture.value))
            }
            ResolvedExprKind::LiteralFormat { args, .. }
            | ResolvedExprKind::VecFieldRead { args, .. }
            | ResolvedExprKind::RowLoan { args, .. } => pending.extend(args.iter()),
            ResolvedExprKind::Call { callee, args, .. } => {
                if crate::string_ops::by_id(callee.as_str())
                    .is_some_and(|op| op.needs_wasm_scratch())
                {
                    return true;
                }
                pending.extend(args.iter());
            }
            ResolvedExprKind::Invoke { callable, args } => {
                pending.push(callable);
                pending.extend(args.iter());
            }
            ResolvedExprKind::NativeRustImportCall(call) => pending.extend(call.args.iter()),
            ResolvedExprKind::HostCommandCall(call) => pending.extend(call.args.iter()),
            ResolvedExprKind::ByteRange {
                source, start, end, ..
            } => pending.extend([source.as_ref(), start.as_ref(), end.as_ref()]),
            ResolvedExprKind::Block { statements, tail }
            | ResolvedExprKind::VecConstructor {
                statements, tail, ..
            } => {
                for statement in statements {
                    for index in 0..statement.child_count() {
                        if let Some(child) = statement.child(index) {
                            pending.push(child);
                        }
                    }
                }
                pending.push(tail);
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                pending.push(condition);
                pending.push(then_branch);
                pending.push(else_branch);
            }
            ResolvedExprKind::ConstructRecord { fields, .. }
            | ResolvedExprKind::ConstructVariant { fields, .. }
            | ResolvedExprKind::UpdateRecord { fields, .. } => {
                for field in fields {
                    pending.push(&field.value);
                }
            }
            ResolvedExprKind::Match {
                scrutinee, arms, ..
            } => {
                pending.push(scrutinee);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        pending.push(guard.as_ref());
                    }
                    pending.push(&arm.value);
                }
            }
            ResolvedExprKind::Try { operand, .. } | ResolvedExprKind::TryOption { operand, .. } => {
                pending.push(operand);
            }
            ResolvedExprKind::Project { base, .. } => pending.push(base),
            ResolvedExprKind::Upcast { source } | ResolvedExprKind::Yield { request: source } => {
                pending.push(source)
            }
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Int32(_)
            | ResolvedExprKind::Char(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Uint32(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Float32(_)
            | ResolvedExprKind::Float64(_)
            | ResolvedExprKind::Bool(_)
            | ResolvedExprKind::ArrayU8(_)
            | ResolvedExprKind::RepeatArrayU8 { .. }
            | ResolvedExprKind::String(_)
            | ResolvedExprKind::BorrowedUtf8Literal(_)
            | ResolvedExprKind::Place(_)
            | ResolvedExprKind::BorrowPlace { .. }
            | ResolvedExprKind::FunctionReference { .. } => {}
        }
    }
    false
}

/// The u8 and u32 paths share the same two raw i32 locals. Each saves
/// both operands only after their recursive evaluation is complete.
pub(super) fn contains_u8_arithmetic(expression: &ResolvedExpr) -> bool {
    contains_checked_arithmetic(expression, &ResolvedType::U8)
}

pub(super) fn contains_usize_arithmetic(expression: &ResolvedExpr) -> bool {
    contains_checked_arithmetic(expression, &ResolvedType::Usize)
}

fn contains_checked_arithmetic(expression: &ResolvedExpr, target: &ResolvedType) -> bool {
    match &expression.kind {
        ResolvedExprKind::LexicalExit { value, .. } => value
            .as_deref()
            .is_some_and(|value| contains_checked_arithmetic(value, target)),
        ResolvedExprKind::Binary { op, left, right: _ }
            if (left.ty == *target
                || (*target == ResolvedType::U8 && left.ty == ResolvedType::U32))
                && matches!(
                    *op,
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem
                ) =>
        {
            true
        }
        ResolvedExprKind::Binary { left, right, .. } => {
            contains_checked_arithmetic(left, target) || contains_checked_arithmetic(right, target)
        }
        ResolvedExprKind::Unary { value, .. }
        | ResolvedExprKind::Try { operand: value, .. }
        | ResolvedExprKind::TryOption { operand: value, .. }
        | ResolvedExprKind::Project { base: value, .. }
        | ResolvedExprKind::Upcast { source: value }
        | ResolvedExprKind::Yield { request: value } => contains_checked_arithmetic(value, target),
        ResolvedExprKind::Call { args, .. }
        | ResolvedExprKind::LiteralFormat { args, .. }
        | ResolvedExprKind::VecFieldRead { args, .. }
        | ResolvedExprKind::RowLoan { args, .. } => args
            .iter()
            .any(|argument| contains_checked_arithmetic(argument, target)),
        ResolvedExprKind::Invoke { callable, args } => {
            contains_checked_arithmetic(callable, target)
                || args
                    .iter()
                    .any(|argument| contains_checked_arithmetic(argument, target))
        }
        ResolvedExprKind::NativeRustImportCall(call) => call
            .args
            .iter()
            .any(|argument| contains_checked_arithmetic(argument, target)),
        ResolvedExprKind::HostCommandCall(call) => call
            .args
            .iter()
            .any(|argument| contains_checked_arithmetic(argument, target)),
        ResolvedExprKind::ByteRange {
            source, start, end, ..
        } => {
            contains_checked_arithmetic(source, target)
                || contains_checked_arithmetic(start, target)
                || contains_checked_arithmetic(end, target)
        }
        ResolvedExprKind::Block { statements, tail }
        | ResolvedExprKind::VecConstructor {
            statements, tail, ..
        } => {
            contains_checked_arithmetic(tail, target)
                || statements.iter().any(|statement| {
                    (0..statement.child_count()).any(|index| {
                        statement
                            .child(index)
                            .is_some_and(|child| contains_checked_arithmetic(child, target))
                    })
                })
        }
        ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            contains_checked_arithmetic(condition, target)
                || contains_checked_arithmetic(then_branch, target)
                || contains_checked_arithmetic(else_branch, target)
        }
        ResolvedExprKind::ConstructRecord { fields, .. }
        | ResolvedExprKind::ConstructVariant { fields, .. } => fields
            .iter()
            .any(|field| contains_checked_arithmetic(&field.value, target)),
        ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => {
            contains_checked_arithmetic(scrutinee, target)
                || arms.iter().any(|arm| {
                    arm.guard
                        .as_ref()
                        .is_some_and(|guard| contains_checked_arithmetic(guard, target))
                        || contains_checked_arithmetic(&arm.value, target)
                })
        }
        ResolvedExprKind::UpdateRecord { base, fields, .. } => {
            contains_checked_arithmetic(base, target)
                || fields
                    .iter()
                    .any(|field| contains_checked_arithmetic(&field.value, target))
        }
        ResolvedExprKind::Int(_)
        | ResolvedExprKind::Int32(_)
        | ResolvedExprKind::Char(_)
        | ResolvedExprKind::Uint8(_)
        | ResolvedExprKind::Uint32(_)
        | ResolvedExprKind::Usize(_)
        | ResolvedExprKind::Float32(_)
        | ResolvedExprKind::Float64(_)
        | ResolvedExprKind::Bool(_)
        | ResolvedExprKind::ArrayU8(_)
        | ResolvedExprKind::RepeatArrayU8 { .. }
        | ResolvedExprKind::String(_)
        | ResolvedExprKind::BorrowedUtf8Literal(_)
        | ResolvedExprKind::Place(_)
        | ResolvedExprKind::BorrowPlace { .. }
        | ResolvedExprKind::FunctionReference { .. } => false,
        ResolvedExprKind::Closure { captures, .. } => captures
            .iter()
            .any(|capture| contains_checked_arithmetic(&capture.value, target)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn internal_u32_words_validate_in_both_emitters_and_stay_off_the_public_abi() {
        for record in [
            "",
            r#"@id("word.marker") record Marker { @id("word.field") field: i64, }"#,
        ] {
            let source = format!(
                r#"module internal.words;
{record}
@id("word.max") fn largest() -> u32 {{ 4294967295u32 }}
@id("word.high") fn high(n: u32) -> bool {{ n >= 2147483648u32 }}
@id("word.sum") fn sum(x: u32, y: u32) -> u32 {{ x + y }}
@id("word.main") fn main() -> i64 {{
    let n = sum(2147483647u32, 1u32);
    if high(n) && n < largest() {{ 7 }} else {{ 0 }}
}}
"#
            );
            let ast = crate::check(&source, "words.spx").unwrap();
            let module = crate::wasm::emit_module(&ast).unwrap();
            wasmparser::Validator::new().validate_all(&module).unwrap();
            if record.is_empty() {
                for id in ["word.high", "word.max"] {
                    let refused = crate::wasm::emit_module_with_scalar_exports(&ast, &[id.into()])
                        .unwrap_err();
                    assert_eq!(refused.code, "SPX-W115");
                }
            }
        }
    }

    #[test]
    fn literal_format_arguments_retain_nested_arithmetic_scratch() {
        let ast=crate::check(r#"module format.arithmetic;
@id("main") fn main()->i64 {string_len(string_format("{}{}{}",2u8+3u8,4usize+5usize,{let n=1i32+2i32;true}))}
"#, "format-arithmetic.spx").unwrap();
        let program = crate::hir::resolve(&ast).unwrap();
        let body = &program
            .functions
            .iter()
            .find(|f| f.id.as_str() == "main")
            .unwrap()
            .body;
        assert!(super::needs_i32_wide_scratch(body));
        assert!(super::contains_u8_arithmetic(body));
        assert!(super::contains_usize_arithmetic(body));
    }
}
