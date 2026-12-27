//! Fallible exact derived order for the Oracle lease, over every
//! `SkeletonObservation`, `CleanupPlace`, `StagedCopyResultSource` and
//! `ResolvedType` variant. Every evaluated field, identity byte or stack step
//! is charged before it runs; scratch growth is reserved before it happens.
//! The ordinary derived `Ord` and the borrowed `Key` stay untouched.
use super::*;
use std::cmp::Ordering;

macro_rules! decide {
    ($order:expr) => {{
        let order = $order;
        if order != Ordering::Equal {
            return Ok(order);
        }
    }};
}

fn scalar<T: Ord>(
    a: &T,
    b: &T,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
    phase: &str,
) -> Result<Ordering, Diagnostic> {
    budget.charge(function, 1, phase)?;
    Ok(a.cmp(b))
}

/// Byte-exact UTF-8 order (NUL included): each compared byte, then length.
fn text(
    a: &str,
    b: &str,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    compare_text::<false>(a, b, function, budget)
}

fn compare_text<const SHARED: bool>(
    a: &str,
    b: &str,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    budget.charge(function, 1, "oracle identity byte or end")?;
    // A shared immutable slice has the same bytes and the same length.
    if SHARED && std::ptr::eq(a, b) {
        return Ok(Ordering::Equal);
    }
    let mut a = a.bytes();
    let mut b = b.bytes();
    loop {
        match (a.next(), b.next()) {
            (None, None) => return Ok(Ordering::Equal),
            (None, Some(_)) => return Ok(Ordering::Less),
            (Some(_), None) => return Ok(Ordering::Greater),
            (Some(x), Some(y)) => decide!(x.cmp(&y)),
        }
        budget.charge(function, 1, "oracle identity byte or end")?;
    }
}

fn place(
    a: &CleanupPlace,
    b: &CleanupPlace,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    decide!(scalar(
        &a.storage,
        &b.storage,
        function,
        budget,
        "oracle place storage"
    )?);
    for (x, y) in a.projections.iter().zip(&b.projections) {
        budget.charge(function, 1, "oracle place projection member")?;
        decide!(text(x.as_str(), y.as_str(), function, budget)?);
    }
    budget.charge(function, 1, "oracle place projection length")?;
    Ok(a.projections.len().cmp(&b.projections.len()))
}

fn arguments(
    a: &[(u32, CleanupPlace)],
    b: &[(u32, CleanupPlace)],
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    for (x, y) in a.iter().zip(b) {
        budget.charge(function, 1, "oracle call argument member")?;
        decide!(scalar(
            &x.0,
            &y.0,
            function,
            budget,
            "oracle call argument index"
        )?);
        decide!(place(&x.1, &y.1, function, budget)?);
    }
    budget.charge(function, 1, "oracle call argument length")?;
    Ok(a.len().cmp(&b.len()))
}

fn execution(
    a: &crate::hir::FunctionExecutionId,
    b: &crate::hir::FunctionExecutionId,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    use crate::hir::FunctionExecutionId::{Generic, Monomorphic};
    budget.charge(function, 1, "oracle execution identity kind")?;
    match (a, b) {
        (Monomorphic(x), Monomorphic(y)) => text(x.as_str(), y.as_str(), function, budget),
        (Generic(x), Generic(y)) => text(x.as_str(), y.as_str(), function, budget),
        (Monomorphic(_), Generic(_)) => Ok(Ordering::Less),
        (Generic(_), Monomorphic(_)) => Ok(Ordering::Greater),
    }
}

fn target(
    a: &crate::hir::ControlTarget,
    b: &crate::hir::ControlTarget,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    use crate::hir::ControlTarget::{Function, Loop};
    budget.charge(function, 1, "oracle control target kind")?;
    match (a, b) {
        (Function(x), Function(y)) => execution(x, y, function, budget),
        (Function(_), Loop { .. }) => Ok(Ordering::Less),
        (Loop { .. }, Function(_)) => Ok(Ordering::Greater),
        (
            Loop {
                owner: xo,
                site: xs,
            },
            Loop {
                owner: yo,
                site: ys,
            },
        ) => {
            decide!(execution(xo, yo, function, budget)?);
            text(xs.as_str(), ys.as_str(), function, budget)
        }
    }
}

fn mismatch(function: &ResolvedFunction) -> Diagnostic {
    replay_error(function, "oracle order ordinal disagrees with variant")
}

// ---------------------------------------------------------------- types ----

fn type_ordinal(ty: &ResolvedType) -> u8 {
    match ty {
        ResolvedType::Never => 0,
        ResolvedType::OnceFunction => 1,
        ResolvedType::OnceFunctionI64 => 2,
        ResolvedType::OnceFunctionI64Pair => 3,
        ResolvedType::MutFunctionI64 => 4,
        ResolvedType::Function { .. } => 5,
        ResolvedType::Unit => 6,
        ResolvedType::I64 => 7,
        ResolvedType::I32 => 8,
        ResolvedType::U32 => 23,
        ResolvedType::Char => 9,
        ResolvedType::U8 => 10,
        ResolvedType::Usize => 11,
        ResolvedType::ArrayU8(_) => 12,
        ResolvedType::F32 => 13,
        ResolvedType::F64 => 14,
        ResolvedType::Bool => 15,
        ResolvedType::String => 16,
        ResolvedType::Bytes => 17,
        ResolvedType::Str => 18,
        ResolvedType::SliceU8 => 19,
        ResolvedType::StringMap => 20,
        ResolvedType::TypeParameter { .. } => 21,
        ResolvedType::Nominal { .. } => 22,
    }
}

/// Pending work on the paid explicit stack. Depth follows type nesting only;
/// sequences are walked lazily by cursor, so an early difference never pays
/// for unevaluated members.
enum Frame<'a> {
    Pair(&'a ResolvedType, &'a ResolvedType),
    Seq {
        a: &'a [ResolvedType],
        b: &'a [ResolvedType],
        next: usize,
    },
}

fn grow<T>(
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
    values: &mut Vec<T>,
    additional: usize,
    phase: &str,
) -> Result<(), Diagnostic> {
    let required = values
        .len()
        .checked_add(additional)
        .ok_or_else(|| replay_error(function, "oracle type stack length overflowed"))?;
    if required > values.capacity() {
        budget.charge(function, values.len(), "oracle type stack relocation")?;
        if values.capacity() != 0 {
            budget.charge(function, 1, "oracle type old backing release")?;
        }
    }
    budget.reserve_vec(function, values, additional, phase)
}

pub(super) fn resolved_type(
    a: &ResolvedType,
    b: &ResolvedType,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    // Frame holds only borrowed references/scalars, so its slots have no
    // destructor walk. The sole receiving buffer release is prepaid here.
    budget.charge(
        function,
        2,
        "oracle type stack acquisition and final release",
    )?;
    let mut stack: Vec<Frame<'_>> = Vec::new();
    grow(function, budget, &mut stack, 1, "oracle type initial frame")?;
    stack.push(Frame::Pair(a, b));
    while let Some(top) = stack.last_mut() {
        budget.charge(function, 1, "oracle type frame")?;
        match top {
            Frame::Seq { a, b, next } => {
                let (xs, ys, index) = (*a, *b, *next);
                if index < xs.len() && index < ys.len() {
                    *next = index + 1;
                    grow(function, budget, &mut stack, 1, "oracle type member frame")?;
                    stack.push(Frame::Pair(&xs[index], &ys[index]));
                } else {
                    stack.pop();
                    budget.charge(function, 1, "oracle type sequence length")?;
                    decide!(xs.len().cmp(&ys.len()));
                }
            }
            Frame::Pair(x, y) => {
                let (x, y) = (*x, *y);
                stack.pop();
                decide!(type_ordinal(x).cmp(&type_ordinal(y)));
                match (x, y) {
                    (
                        ResolvedType::Function {
                            parameters: xp,
                            result: xr,
                        },
                        ResolvedType::Function {
                            parameters: yp,
                            result: yr,
                        },
                    ) => {
                        budget.charge(function, 2, "oracle type function frames")?;
                        grow(
                            function,
                            budget,
                            &mut stack,
                            2,
                            "oracle type function frames",
                        )?;
                        // Result runs last; parameters run first.
                        stack.push(Frame::Pair(xr, yr));
                        stack.push(Frame::Seq {
                            a: xp,
                            b: yp,
                            next: 0,
                        });
                    }
                    (
                        ResolvedType::Nominal {
                            declaration: xd,
                            arguments: xa,
                        },
                        ResolvedType::Nominal {
                            declaration: yd,
                            arguments: ya,
                        },
                    ) => {
                        decide!(text(xd.as_str(), yd.as_str(), function, budget)?);
                        budget.charge(function, 1, "oracle type argument frame")?;
                        grow(
                            function,
                            budget,
                            &mut stack,
                            1,
                            "oracle type argument frame",
                        )?;
                        stack.push(Frame::Seq {
                            a: xa,
                            b: ya,
                            next: 0,
                        });
                    }
                    (
                        ResolvedType::TypeParameter {
                            owner: xo,
                            index: xi,
                        },
                        ResolvedType::TypeParameter {
                            owner: yo,
                            index: yi,
                        },
                    ) => {
                        decide!(text(xo.as_str(), yo.as_str(), function, budget)?);
                        decide!(scalar(
                            xi,
                            yi,
                            function,
                            budget,
                            "oracle type parameter index"
                        )?);
                    }
                    (ResolvedType::ArrayU8(xn), ResolvedType::ArrayU8(yn)) => {
                        decide!(scalar(
                            xn,
                            yn,
                            function,
                            budget,
                            "oracle type array length"
                        )?);
                    }
                    (ResolvedType::Never, ResolvedType::Never)
                    | (ResolvedType::OnceFunction, ResolvedType::OnceFunction)
                    | (ResolvedType::OnceFunctionI64, ResolvedType::OnceFunctionI64)
                    | (ResolvedType::OnceFunctionI64Pair, ResolvedType::OnceFunctionI64Pair)
                    | (ResolvedType::MutFunctionI64, ResolvedType::MutFunctionI64)
                    | (ResolvedType::Unit, ResolvedType::Unit)
                    | (ResolvedType::I64, ResolvedType::I64)
                    | (ResolvedType::I32, ResolvedType::I32)
                    | (ResolvedType::U32, ResolvedType::U32)
                    | (ResolvedType::Char, ResolvedType::Char)
                    | (ResolvedType::U8, ResolvedType::U8)
                    | (ResolvedType::Usize, ResolvedType::Usize)
                    | (ResolvedType::F32, ResolvedType::F32)
                    | (ResolvedType::F64, ResolvedType::F64)
                    | (ResolvedType::Bool, ResolvedType::Bool)
                    | (ResolvedType::String, ResolvedType::String)
                    | (ResolvedType::Bytes, ResolvedType::Bytes)
                    | (ResolvedType::Str, ResolvedType::Str)
                    | (ResolvedType::SliceU8, ResolvedType::SliceU8)
                    | (ResolvedType::StringMap, ResolvedType::StringMap) => {}
                    _ => return Err(mismatch(function)),
                }
            }
        }
    }
    Ok(Ordering::Equal)
}

// --------------------------------------------------------- staged source ----

macro_rules! canonical_staged {
    ($a:expr, $b:expr, $function:expr, $budget:expr) => {{
        decide!(staged_ordinal($a).cmp(&staged_ordinal($b)));
        match ($a, $b) {
            (
                StagedCopyResultSource::Body {
                    expression: xe,
                    instance: xi,
                },
                StagedCopyResultSource::Body {
                    expression: ye,
                    instance: yi,
                },
            ) => {
                decide!(text(xe.as_str(), ye.as_str(), $function, $budget)?);
                resolved_type(xi, yi, $function, $budget)
            }
            (
                StagedCopyResultSource::TryResidual {
                    expression: xe,
                    operand: xo,
                    source_instance: xs,
                    target_instance: xt,
                    result: xr,
                    ok_case: xoc,
                    ok_field: xof,
                    err_case: xec,
                    err_field: xef,
                },
                StagedCopyResultSource::TryResidual {
                    expression: ye,
                    operand: yo,
                    source_instance: ys,
                    target_instance: yt,
                    result: yr,
                    ok_case: yoc,
                    ok_field: yof,
                    err_case: yec,
                    err_field: yef,
                },
            ) => {
                decide!(text(xe.as_str(), ye.as_str(), $function, $budget)?);
                decide!(text(xo.as_str(), yo.as_str(), $function, $budget)?);
                decide!(resolved_type(xs, ys, $function, $budget)?);
                decide!(resolved_type(xt, yt, $function, $budget)?);
                decide!(text(xr.as_str(), yr.as_str(), $function, $budget)?);
                decide!(text(xoc.as_str(), yoc.as_str(), $function, $budget)?);
                decide!(text(xof.as_str(), yof.as_str(), $function, $budget)?);
                decide!(text(xec.as_str(), yec.as_str(), $function, $budget)?);
                decide!(text(xef.as_str(), yef.as_str(), $function, $budget)?);
                Ok(Ordering::Equal)
            }
            (
                StagedCopyResultSource::TryOptionNone {
                    expression: xe,
                    operand: xo,
                    source_instance: xs,
                    target_instance: xt,
                    option: xp,
                    some_case: xsc,
                    some_field: xsf,
                    none_case: xnc,
                },
                StagedCopyResultSource::TryOptionNone {
                    expression: ye,
                    operand: yo,
                    source_instance: ys,
                    target_instance: yt,
                    option: yp,
                    some_case: ysc,
                    some_field: ysf,
                    none_case: ync,
                },
            ) => {
                decide!(text(xe.as_str(), ye.as_str(), $function, $budget)?);
                decide!(text(xo.as_str(), yo.as_str(), $function, $budget)?);
                decide!(resolved_type(xs, ys, $function, $budget)?);
                decide!(resolved_type(xt, yt, $function, $budget)?);
                decide!(text(xp.as_str(), yp.as_str(), $function, $budget)?);
                decide!(text(xsc.as_str(), ysc.as_str(), $function, $budget)?);
                decide!(text(xsf.as_str(), ysf.as_str(), $function, $budget)?);
                decide!(text(xnc.as_str(), ync.as_str(), $function, $budget)?);
                Ok(Ordering::Equal)
            }
            _ => Err(mismatch($function)),
        }
    }};
}

fn compact_staged(
    a: &super::super::compact_stage::CopySource,
    b: &super::super::compact_stage::CopySource,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    use super::super::compact_stage::{CopySource, Residual};
    // Keep the original kind-work admission before new metadata payment.
    budget.charge(function, 1, "oracle staged source kind")?;
    // One-use query bank precedes both matches! receivers and the optional
    // residual payment. No nested staged Result survives on the residual arm.
    budget.reserve_bytes(
        function,
        2 * std::mem::size_of::<Result<(), Diagnostic>>()
            + 2 * std::mem::size_of::<&ResolvedFunction>()
            + 2 * std::mem::size_of::<&mut ReplayBudget>()
            + 2 * std::mem::size_of::<&str>()
            + 2 * std::mem::size_of::<usize>()
            + 2 * std::mem::size_of::<&CopySource>()
            + std::mem::size_of::<(&CopySource, &CopySource)>()
            + 3 * std::mem::size_of::<bool>(),
        "compact staged comparison query controls",
    )?;
    if matches!(a, CopySource::Residual(_)) && matches!(b, CopySource::Residual(_)) {
        // Two pattern refs, two accessor receivers, two returned canonical
        // refs and their two named lexical receivers, plus the two Box-field
        // borrows inside the accessors. No old Result credit.
        budget.reserve_bytes(
            function,
            4 * std::mem::size_of::<&Residual>()
                + 4 * std::mem::size_of::<&StagedCopyResultSource>()
                + 2 * std::mem::size_of::<&Box<StagedCopyResultSource>>(),
            "compact staged residual comparison references",
        )?;
    }
    match (a, b) {
        (CopySource::Residual(a), CopySource::Residual(b)) => {
            let a = a.canonical();
            let b = b.canonical();
            canonical_staged!(a, b, function, budget)
        }
        (
            CopySource::Body {
                expression: xe,
                instance: xi,
            },
            CopySource::Body {
                expression: ye,
                instance: yi,
            },
        ) => {
            decide!(text(xe.as_str(), ye.as_str(), function, budget)?);
            resolved_type(xi, yi, function, budget)
        }
        (CopySource::Body { .. }, CopySource::Residual(_)) => Ok(Ordering::Less),
        (CopySource::Residual(_), CopySource::Body { .. }) => Ok(Ordering::Greater),
    }
}

fn staged_ordinal(source: &StagedCopyResultSource) -> u8 {
    match source {
        StagedCopyResultSource::Body { .. } => 0,
        StagedCopyResultSource::TryResidual { .. } => 1,
        StagedCopyResultSource::TryOptionNone { .. } => 2,
    }
}

#[cfg(test)]
pub(super) fn staged(
    a: &StagedCopyResultSource,
    b: &StagedCopyResultSource,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    budget.charge(function, 1, "oracle staged source kind")?;
    decide!(staged_ordinal(a).cmp(&staged_ordinal(b)));
    macro_rules! ids {
        ($($x:expr, $y:expr);+ $(;)?) => {$(
            decide!(text($x.as_str(), $y.as_str(), function, budget)?);
        )+};
    }
    match (a, b) {
        (
            StagedCopyResultSource::Body {
                expression: xe,
                instance: xi,
            },
            StagedCopyResultSource::Body {
                expression: ye,
                instance: yi,
            },
        ) => {
            ids!(xe, ye);
            resolved_type(xi, yi, function, budget)
        }
        (
            StagedCopyResultSource::TryResidual {
                expression: xe,
                operand: xo,
                source_instance: xs,
                target_instance: xt,
                result: xr,
                ok_case: xoc,
                ok_field: xof,
                err_case: xec,
                err_field: xef,
            },
            StagedCopyResultSource::TryResidual {
                expression: ye,
                operand: yo,
                source_instance: ys,
                target_instance: yt,
                result: yr,
                ok_case: yoc,
                ok_field: yof,
                err_case: yec,
                err_field: yef,
            },
        ) => {
            ids!(xe, ye; xo, yo);
            decide!(resolved_type(xs, ys, function, budget)?);
            decide!(resolved_type(xt, yt, function, budget)?);
            ids!(xr, yr; xoc, yoc; xof, yof; xec, yec; xef, yef);
            Ok(Ordering::Equal)
        }
        (
            StagedCopyResultSource::TryOptionNone {
                expression: xe,
                operand: xo,
                source_instance: xs,
                target_instance: xt,
                option: xp,
                some_case: xsc,
                some_field: xsf,
                none_case: xnc,
            },
            StagedCopyResultSource::TryOptionNone {
                expression: ye,
                operand: yo,
                source_instance: ys,
                target_instance: yt,
                option: yp,
                some_case: ysc,
                some_field: ysf,
                none_case: ync,
            },
        ) => {
            ids!(xe, ye; xo, yo);
            decide!(resolved_type(xs, ys, function, budget)?);
            decide!(resolved_type(xt, yt, function, budget)?);
            ids!(xp, yp; xsc, ysc; xsf, ysf; xnc, ync);
            Ok(Ordering::Equal)
        }
        _ => Err(mismatch(function)),
    }
}

// ----------------------------------------------------------- observation ----

fn ordinal(observation: &SkeletonObservation) -> u8 {
    match observation {
        SkeletonObservation::ReserveRenewal { .. } => 0,
        SkeletonObservation::Initialize { .. } => 1,
        SkeletonObservation::Transfer { .. } => 2,
        SkeletonObservation::CallCommit { .. } => 3,
        SkeletonObservation::Boolean { .. } => 4,
        SkeletonObservation::VariantCase { .. } => 5,
        SkeletonObservation::ArmSelected { .. } => 6,
        SkeletonObservation::Status { .. } => 7,
        SkeletonObservation::StageCopyResult(_) => 8,
        SkeletonObservation::LexicalExit { .. } => 9,
        SkeletonObservation::LoopLatch { .. } => 10,
    }
}

pub(super) fn observation(
    a: &SkeletonObservation,
    b: &SkeletonObservation,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    observation_order::<false>(a, b, function, budget)
}

fn observation_order<const SHARED: bool>(
    a: &SkeletonObservation,
    b: &SkeletonObservation,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    use SkeletonObservation as O;
    budget.charge(function, 1, "oracle observation kind")?;
    decide!(ordinal(a).cmp(&ordinal(b)));
    match (a, b) {
        (
            O::ReserveRenewal {
                at: xa,
                binding: xb,
            },
            O::ReserveRenewal {
                at: ya,
                binding: yb,
            },
        ) => {
            decide!(compare_text::<SHARED>(
                xa.as_str(),
                ya.as_str(),
                function,
                budget
            )?);
            place(xb, yb, function, budget)
        }
        (
            O::Initialize {
                at: xa,
                destination: xd,
            },
            O::Initialize {
                at: ya,
                destination: yd,
            },
        ) => {
            decide!(compare_text::<SHARED>(
                xa.as_str(),
                ya.as_str(),
                function,
                budget
            )?);
            place(xd, yd, function, budget)
        }
        (
            O::Transfer {
                at: xa,
                source: xs,
                destination: xd,
            },
            O::Transfer {
                at: ya,
                source: ys,
                destination: yd,
            },
        ) => {
            decide!(compare_text::<SHARED>(
                xa.as_str(),
                ya.as_str(),
                function,
                budget
            )?);
            decide!(place(xs, ys, function, budget)?);
            place(xd, yd, function, budget)
        }
        (
            O::CallCommit {
                call: xc,
                arguments: xa,
            },
            O::CallCommit {
                call: yc,
                arguments: ya,
            },
        ) => {
            decide!(compare_text::<SHARED>(
                xc.as_str(),
                yc.as_str(),
                function,
                budget
            )?);
            arguments(xa, ya, function, budget)
        }
        (
            O::Boolean {
                expression: xe,
                value: xv,
            },
            O::Boolean {
                expression: ye,
                value: yv,
            },
        ) => {
            decide!(compare_text::<SHARED>(
                xe.as_str(),
                ye.as_str(),
                function,
                budget
            )?);
            scalar(xv, yv, function, budget, "oracle boolean value")
        }
        (
            O::VariantCase {
                scrutinee: xs,
                case: xc,
                matches: xm,
            },
            O::VariantCase {
                scrutinee: ys,
                case: yc,
                matches: ym,
            },
        ) => {
            decide!(compare_text::<SHARED>(
                xs.as_str(),
                ys.as_str(),
                function,
                budget
            )?);
            decide!(compare_text::<SHARED>(
                xc.as_str(),
                yc.as_str(),
                function,
                budget
            )?);
            scalar(xm, ym, function, budget, "oracle variant match flag")
        }
        (
            O::ArmSelected {
                scrutinee: xs,
                arm: xa,
                selected: xv,
            },
            O::ArmSelected {
                scrutinee: ys,
                arm: ya,
                selected: yv,
            },
        ) => {
            decide!(compare_text::<SHARED>(
                xs.as_str(),
                ys.as_str(),
                function,
                budget
            )?);
            decide!(scalar(xa, ya, function, budget, "oracle arm ordinal")?);
            scalar(xv, yv, function, budget, "oracle arm selected flag")
        }
        (
            O::Status {
                source: xs,
                success: xv,
            },
            O::Status {
                source: ys,
                success: yv,
            },
        ) => {
            decide!(compare_text::<SHARED>(
                xs.expression.as_str(),
                ys.expression.as_str(),
                function,
                budget
            )?);
            decide!(scalar(
                &xs.lane,
                &ys.lane,
                function,
                budget,
                "oracle status lane"
            )?);
            scalar(xv, yv, function, budget, "oracle status success flag")
        }
        (O::StageCopyResult(x), O::StageCopyResult(y)) => compact_staged(x, y, function, budget),
        (
            O::LexicalExit {
                site: xs,
                kind: xk,
                target: xt,
            },
            O::LexicalExit {
                site: ys,
                kind: yk,
                target: yt,
            },
        ) => {
            decide!(compare_text::<SHARED>(
                xs.as_str(),
                ys.as_str(),
                function,
                budget
            )?);
            decide!(scalar(
                xk,
                yk,
                function,
                budget,
                "oracle lexical exit kind"
            )?);
            target(xt, yt, function, budget)
        }
        (O::LoopLatch { target: x }, O::LoopLatch { target: y }) => target(x, y, function, budget),
        _ => Err(mismatch(function)),
    }
}

// ------------------------------------------------------- label and path ----

pub(super) fn label(
    a: &Label,
    b: &Label,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    budget.charge(function, 1, "oracle label kind")?;
    match (a, b) {
        (Label::Observation(x), Label::Observation(y)) => {
            observation(x.as_ref(), y.as_ref(), function, budget)
        }
        (Label::Observation(_), Label::End(_)) => Ok(Ordering::Less),
        (Label::End(_), Label::Observation(_)) => Ok(Ordering::Greater),
        (Label::End(x), Label::End(y)) => scalar(x, y, function, budget, "oracle label terminal"),
    }
}

// This bank covers only the newly introduced comparison operation. A miss
// still executes the complete original observation comparison below.
// Fixed source-level ABI packet: Rc comparison actual/formal loans and
// booleans, plus the surviving block result/local and receiving match. Both
// function argument tuples are absent; no inner/helper payment is credited.
const FLAT_IDENTITY_RECEIVERS: usize = {
    use std::mem::size_of;
    2 * size_of::<(&Rc<SkeletonObservation>, &Rc<SkeletonObservation>)>()
        + 2 * size_of::<bool>()
        + 2 * size_of::<Result<(), physical_budget::ByteFailure>>()
};
const BEFORE_BYTE_IDENTITY_RECEIVERS: usize = {
    use std::mem::size_of;
    2 * size_of::<(&Rc<SkeletonObservation>, &Rc<SkeletonObservation>)>()
        + 2 * size_of::<bool>()
        + 2 * size_of::<(&mut ReplayBudget, &ResolvedFunction, usize, &str)>()
        + 2 * size_of::<Result<(), physical_budget::ByteFailure>>()
};
#[cfg(test)]
const BEFORE_LEXICAL_IDENTITY_RECEIVERS: usize = {
    use std::mem::size_of;
    2 * size_of::<(&Rc<SkeletonObservation>, &Rc<SkeletonObservation>)>()
        + 2 * size_of::<bool>()
        + 4 * size_of::<(&mut ReplayBudget, &ResolvedFunction, usize, &str)>()
        + 4 * size_of::<Result<(), physical_budget::ByteFailure>>()
};

// The original first iterator member/work frontier is retained below. Its
// successful work payment precedes this once-only entry; no new mutable flag,
// failure owner, or caller-paid global budget field is initialized before it.
// At most one compact failure exits this invocation. Its conversion consumes
// this bank once; all unused entry/tail controls remain charged on early exit.
const FLAT_IDENTITY_ENTRY: usize = {
    use std::mem::size_of;
    type Item = Rc<SkeletonObservation>;
    type Iter = std::slice::Iter<'static, Item>;
    type Pairs = std::iter::Zip<Iter, Iter>;
    // Entry payment actual/formal arguments and complete return/receiver.
    2 * size_of::<(&mut ReplayBudget, &ResolvedFunction, usize, &str)>()
        + 2 * size_of::<Result<(), Diagnostic>>()
        // The one ByteFailure::into_diagnostic terminal conversion, plus a
        // possible preceding ByteFailure::from_budget conversion inside the
        // compact producer. Both actual/formal and return/receiving families
        // are prepaid even on a path where only the terminal conversion runs.
        // No callback/authority assumption or unused refusal text funds them.
        + 4 * size_of::<physical_budget::ByteFailure>()
        + 4 * size_of::<Diagnostic>()
        // Two tail Index receivers, results and iter() receiver pairs.
        + 12 * size_of::<&[Item]>()
        + 4 * size_of::<std::ops::RangeFrom<usize>>()
        // Two iter() return/receivers plus zip actual/formal iterator values.
        + 8 * size_of::<Iter>()
        // zip result/receiver, IntoIterator actual/formal and result/receiver.
        + 6 * size_of::<Pairs>()
};

#[cfg(test)]
macro_rules! before_lexical_identity_items {
    ($a:ident, $b:ident, $function:ident, $budget:ident) => {{
        // This is the original first zip/next/Some member binding. In particular,
        // zero work still refuses at the original member before any new byte bank.
        if let Some((x, y)) = $a.iter().zip($b).next() {
            $budget.charge($function, 1, "oracle flat observation member")?;
            $budget.reserve_bytes($function, FLAT_IDENTITY_ENTRY, "oracle flat identity entry")?;
            physical_budget::compact_try!($budget.reserve_compact_bytes(
                $function,
                BEFORE_LEXICAL_IDENTITY_RECEIVERS,
                "oracle flat identity receivers",
            ));
            physical_budget::compact_try!($budget.charge_compact(
                $function,
                1,
                "oracle flat observation identity"
            ));
            if Rc::ptr_eq(x, y) {
            } else {
                decide!(observation(x.as_ref(), y.as_ref(), $function, $budget)?);
            }
            // Both first elements existed above. All new slices, ranges, iterator
            // returns and IntoIterator moves are now prepaid; no length is repaired.
            for (x, y) in $a[1..].iter().zip($b[1..].iter()) {
                $budget.charge($function, 1, "oracle flat observation member")?;
                physical_budget::compact_try!($budget.reserve_compact_bytes(
                    $function,
                    BEFORE_LEXICAL_IDENTITY_RECEIVERS,
                    "oracle flat identity receivers",
                ));
                physical_budget::compact_try!($budget.charge_compact(
                    $function,
                    1,
                    "oracle flat observation identity"
                ));
                if Rc::ptr_eq(x, y) {
                    continue;
                }
                decide!(observation(x.as_ref(), y.as_ref(), $function, $budget)?);
            }
        }
        $budget.charge($function, 1, "oracle flat observation length")?;
        Ok($a.len().cmp(&$b.len()))
    }};
}

// OPT950: fixed-positive lexical byte producer. No budget/function/phase/byte
// aliases, forwarding tuple or closure is formed. Every failure joins the
// shared observer completion before the original compact diagnostic conversion.
macro_rules! reserve_flat_identity {
    ($budget:ident, $function:ident) => {{
        let ticket = crate::cleanup_plan::replay::merge_census::before(
            $budget, $function, $crate::cleanup_plan::replay::factored::oracle_order::FLAT_IDENTITY_RECEIVERS, "oracle flat identity receivers",
        );
        let result = 'reservation: {
            match $budget.prepare_builder($function) {
                Ok(()) => (),
                Err(error) => break 'reservation Err(physical_budget::ByteFailure::from_budget(error)),
            };
            let accepted = match $budget.payer {
                AllocationPayer::LegacyUnobserved => true,
                AllocationPayer::ActiveBuilder => {
                    !$budget.refusal_spent
                        && !crate::bounded_output::active_refused()
                        && crate::bounded_output::reserve_active_required($crate::cleanup_plan::replay::factored::oracle_order::FLAT_IDENTITY_RECEIVERS)
                }
                AllocationPayer::Oracle(lease) => {
                    !$budget.refusal_spent && !lease.refused()
                        && lease.charge($crate::cleanup_plan::replay::factored::oracle_order::FLAT_IDENTITY_RECEIVERS).is_ok()
                }
                AllocationPayer::SelectedReservation => $budget
                    .physical.as_deref_mut().expect("selected reservation payer")
                    .reserve($crate::cleanup_plan::replay::factored::oracle_order::FLAT_IDENTITY_RECEIVERS).is_ok(),
            };
            if accepted {
                Ok(())
            } else {
                Err($budget.compact_refusal(
                    $function, "cleanup replay physical reservation exhausted during ",
                    "oracle flat identity receivers",
                ))
            }
        };
        crate::cleanup_plan::replay::merge_census::after(ticket, $budget, $function, result.is_ok());
        physical_budget::compact_try!(result);
    }};
}

fn before_byte_items(
    a: &[Rc<SkeletonObservation>],
    b: &[Rc<SkeletonObservation>],
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    #[cfg(test)]
    if flat_identity_tests::lexical_before_selected() {
        return before_lexical_identity_items!(a, b, function, budget);
    }
    // This is the original first zip/next/Some member binding. In particular,
    // zero work still refuses at the original member before any new byte bank.
    if let Some((x, y)) = a.iter().zip(b).next() {
        budget.charge(function, 1, "oracle flat observation member")?;
        budget.reserve_bytes(function, FLAT_IDENTITY_ENTRY, "oracle flat identity entry")?;
        physical_budget::compact_try!(budget.reserve_compact_bytes(
            function,
            BEFORE_BYTE_IDENTITY_RECEIVERS,
            "oracle flat identity receivers",
        ));
        physical_budget::charge_flat_identity!(budget, function, std::panic::Location::caller());
        if Rc::ptr_eq(x, y) {
        } else {
            decide!(observation(x.as_ref(), y.as_ref(), function, budget)?);
        }
        // Both first elements existed above. All new slices, ranges, iterator
        // returns and IntoIterator moves are now prepaid; no length is repaired.
        for (x, y) in a[1..].iter().zip(b[1..].iter()) {
            budget.charge(function, 1, "oracle flat observation member")?;
            physical_budget::compact_try!(budget.reserve_compact_bytes(
                function,
                BEFORE_BYTE_IDENTITY_RECEIVERS,
                "oracle flat identity receivers",
            ));
            physical_budget::charge_flat_identity!(
                budget,
                function,
                std::panic::Location::caller()
            );
            if Rc::ptr_eq(x, y) {
                continue;
            }
            decide!(observation(x.as_ref(), y.as_ref(), function, budget)?);
        }
    }
    budget.charge(function, 1, "oracle flat observation length")?;
    Ok(a.len().cmp(&b.len()))
}

fn items(
    a: &[Rc<SkeletonObservation>],
    b: &[Rc<SkeletonObservation>],
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    // This is the original first zip/next/Some member binding. In particular,
    // zero work still refuses at the original member before any new byte bank.
    if let Some((x, y)) = a.iter().zip(b).next() {
        budget.charge(function, 1, "oracle flat observation member")?;
        budget.reserve_bytes(function, FLAT_IDENTITY_ENTRY, "oracle flat identity entry")?;
        reserve_flat_identity!(budget, function);
        physical_budget::charge_flat_identity!(budget, function, std::panic::Location::caller());
        if Rc::ptr_eq(x, y) {
        } else {
            decide!(observation(x.as_ref(), y.as_ref(), function, budget)?);
        }
        // Both first elements existed above. All new slices, ranges, iterator
        // returns and IntoIterator moves are now prepaid; no length is repaired.
        for (x, y) in a[1..].iter().zip(b[1..].iter()) {
            budget.charge(function, 1, "oracle flat observation member")?;
            reserve_flat_identity!(budget, function);
            physical_budget::charge_flat_identity!(
                budget,
                function,
                std::panic::Location::caller()
            );
            if Rc::ptr_eq(x, y) {
                continue;
            }
            decide!(observation(x.as_ref(), y.as_ref(), function, budget)?);
        }
    }
    budget.charge(function, 1, "oracle flat observation length")?;
    Ok(a.len().cmp(&b.len()))
}

/// Exact existing prefix pointer identity, then every flat observation.
/// A pointer here identifies shared proof storage; it never grants admission.
fn observations(
    a: &Observations,
    b: &Observations,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    let (ap, ai) = a.parts();
    let (bp, bi) = b.parts();
    let ap = ap.map(|node| Rc::as_ptr(node) as usize);
    let bp = bp.map(|node| Rc::as_ptr(node) as usize);
    decide!(scalar(
        &ap,
        &bp,
        function,
        budget,
        "oracle observation prefix identity"
    )?);
    // Sorting repeatedly compares the same paths. Stream the complete
    // observations without buying an identity receiver for each member.
    for (x, y) in ai.iter().zip(bi) {
        budget.charge(function, 1, "oracle flat observation member")?;
        decide!(observation_order::<true>(
            x.as_ref(),
            y.as_ref(),
            function,
            budget,
        )?);
    }
    budget.charge(function, 1, "oracle flat observation length")?;
    Ok(ai.len().cmp(&bi.len()))
}

pub(super) fn path(
    a: &SkeletonPath,
    b: &SkeletonPath,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<Ordering, Diagnostic> {
    decide!(observations(
        &a.observations,
        &b.observations,
        function,
        budget
    )?);
    scalar(
        &a.terminal,
        &b.terminal,
        function,
        budget,
        "oracle path terminal",
    )
}

/// Fallible heapsort over the already owned paths. Every probe and swap is
/// paid before execution; no standard-library sort scratch is acquired and
/// no provisional ordering can escape a refused comparison.
pub(super) fn sort(
    paths: &mut [SkeletonPath],
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<(), Diagnostic> {
    budget.charge(function, 1, "oracle sort header")?;
    let length = paths.len();
    for root in (0..length / 2).rev() {
        sift(paths, root, length, function, budget)?;
    }
    for end in (1..length).rev() {
        budget.charge(function, 1, "oracle sort root swap")?;
        paths.swap(0, end);
        sift(paths, 0, end, function, budget)?;
    }
    Ok(())
}
fn sift(
    paths: &mut [SkeletonPath],
    mut root: usize,
    end: usize,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<(), Diagnostic> {
    loop {
        budget.charge(function, 1, "oracle sort child index")?;
        let Some(left) = root.checked_mul(2).and_then(|i| i.checked_add(1)) else {
            return Ok(());
        };
        if left >= end {
            return Ok(());
        }
        let mut child = left;
        let right = left + 1;
        budget.charge(function, 1, "oracle sort sibling probe")?;
        if right < end && path(&paths[left], &paths[right], function, budget)? == Ordering::Less {
            child = right;
        }
        budget.charge(function, 1, "oracle sort parent probe")?;
        if path(&paths[root], &paths[child], function, budget)? != Ordering::Less {
            return Ok(());
        }
        budget.charge(function, 1, "oracle sort sift swap")?;
        paths.swap(root, child);
        root = child;
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[allow(
    dead_code,
    reason = "Complete independently executable original Oracle order."
)]
mod before_flat_identity;
#[cfg(test)]
mod flat_identity_tests;
