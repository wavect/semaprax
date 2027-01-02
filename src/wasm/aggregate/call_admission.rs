//! Core Wasm call-depth admission (issue #293 P2-1).
//!
//! Every backend that claims equivalent checked behavior must refuse the
//! same unbounded recursion the same way. The interpreter enforces
//! `MAX_CALL_DEPTH` (`crate::interpreter::MAX_CALL_DEPTH`, 256) in
//! `call_frame`, before its own semantic charge; the native C11 backend
//! enforces the identical `SPX_MAX_CALL_DEPTH` in every emitted function's
//! prologue, before `semantic_charge`, and decrements a per-context counter
//! in its shared `spx_epilogue`. Core Wasm previously had neither, so a
//! recursive metered function diverged into fuel exhaustion or an
//! uncontrolled host-engine stack trap instead of a reported
//! `CallDepthExceeded` outcome.
//!
//! This module gives `emit_function_profile` (`super::emit_function_profile`)
//! the same admission, expressed with one always-on mutable global per
//! module build: a live-frame counter, incremented at every function's
//! entry (before its own `semantic_charge`, before its preconditions) and
//! decremented once at the shared exit every recoverable status already
//! converges on. Unlike native's check-then-increment plus an
//! entry-guard flag, this increments unconditionally and only then compares
//! against the ceiling; because the shared exit decrements unconditionally
//! too, a refused frame's increment and its own decrement cancel exactly,
//! so no extra per-function local is needed to guard against underflow --
//! the two orderings refuse the identical prior depth
//! (`prior_depth >= MAX_CALL_DEPTH`) and leave the counter at the identical
//! value afterward.
//!
//! Admission is activated per top-level module build (`activate`), not
//! globally: a build that never calls `activate` gets no depth global and no
//! check at all, unchanged from before this module existed. Both module
//! families the Agent Stage executor and the ordinary compiled-Wasm target
//! reach (`emit_byte_exports_profile` and `emit_profile_with_scalar_exports`)
//! activate it; the narrower WIT-component test harnesses under
//! `src/wasm/*_component_v*.rs` (reached only through
//! `lower_selected_functions`/`lower_selected_function_instances`) do not,
//! and so keep their pre-existing behavior.

use std::cell::Cell;

use super::*;

/// Fixed call-depth ceiling; exceeding it is a compiler-capacity outcome,
/// never a language status. Matches `interpreter::MAX_CALL_DEPTH` and native
/// C11's `SPX_MAX_CALL_DEPTH`.
pub(crate) const MAX_CALL_DEPTH: i64 = 256;

/// The private status a refused call-depth admission propagates through the
/// ordinary status lane. It lies outside the public `1..=10` arithmetic and
/// contract range, and outside every other private status this backend
/// already reserves (through `STATUS_BOX_ALLOCATION_FAILURE = 17`).
pub(crate) const CALL_DEPTH_STATUS: i32 = 18;

/// Exported sticky marker a depth-refused build sets. The status value alone
/// is not decodable by the generated JS observers -- their raw-status
/// convention only recognizes `1..=10` -- so the executor observes this flag
/// directly instead, exactly as it already observes Agent Stage Semantic
/// Work v1's `spx_semantic_fuel_exhausted` sticky global.
pub(crate) const CALL_DEPTH_EXCEEDED_EXPORT: &str = "spx_call_depth_exceeded";

/// Number of globals `append_globals` appends: the live-frame counter, the
/// sticky exceeded flag, then the refused declaration of an opted-in build.
pub(super) fn global_count() -> u32 {
    2 + site_count()
}

/// One more global and export while `crate::depth_site` records, else none.
pub(super) fn site_count() -> u32 {
    u32::from(crate::depth_site::active())
}

thread_local! {
    static GLOBAL_INDEX: Cell<Option<u32>> = const { Cell::new(None) };
}

/// Deactivates call-depth admission for the current thread when dropped,
/// including on unwind. Held for the lifetime of one top-level module build.
pub(super) struct Scope;

impl Drop for Scope {
    fn drop(&mut self) {
        GLOBAL_INDEX.with(|cell| cell.set(None));
    }
}

/// Activate call-depth admission for one top-level module build. `index` is
/// the module's next free global index once every other global -- including
/// `append_globals`' own -- has been counted; callers append those
/// globals themselves via [`append_globals`] before activating. Returns a
/// guard that deactivates admission when the build function returns.
pub(super) fn activate(index: u32) -> Result<Scope, Diagnostic> {
    GLOBAL_INDEX.with(|cell| {
        if cell.get().is_some() {
            return Err(error(
                "call-depth admission is already active on this thread",
            ));
        }
        cell.set(Some(index));
        Ok(())
    })?;
    Ok(Scope)
}

fn global_index() -> Option<u32> {
    GLOBAL_INDEX.with(Cell::get)
}

/// Whether [`Emitter::call_depth_admission`] refuses a frame without room.
pub(super) fn is_active() -> bool {
    global_index().is_some()
}

/// Append the [`global_count`] globals, all mutable `i32`, all initialized zero.
pub(super) fn append_globals(globals: &mut Vec<u8>) {
    for _ in 0..global_count() {
        globals.extend([I32, 0x01, 0x41, 0x00, 0x0b]);
    }
}

/// Export the refused declaration of an opted-in build; see `site_count`.
pub(super) fn append_site_export(exports: &mut Vec<u8>) {
    if let Some(global) = site_global() {
        write_name(exports, crate::depth_site::WASM_EXPORT);
        exports.push(0x03);
        write_u32(exports, global);
    }
}

fn site_global() -> Option<u32> {
    global_index()
        .filter(|_| crate::depth_site::active())
        .map(|base| base + 2)
}

/// Forget the refusal of an earlier invocation, at an export's own entry.
pub(super) fn emit_site_reset(body: &mut Vec<u8>) {
    if let Some(global) = site_global() {
        body.extend([0x41, 0x00, 0x24]);
        write_u32(body, global);
    }
}

/// Export the sticky exceeded-flag global (the frame counter itself is a
/// private implementation detail, never observed). No-op unless admission is
/// active for this build.
pub(super) fn append_exports(exports: &mut Vec<u8>) {
    let Some(base) = global_index() else {
        return;
    };
    write_name(exports, CALL_DEPTH_EXCEEDED_EXPORT);
    exports.push(0x03);
    write_u32(exports, base + 1);
}

impl Emitter<'_> {
    fn call_units(&self) -> u32 {
        crate::hir::call_units::call_units(&self.program.declarations, self.function)
    }

    /// Refuse admission at the same call-depth ceiling the interpreter and
    /// native C11 backend enforce, before this function's own semantic
    /// charge and before its preconditions. A no-op when admission is not
    /// active for this build.
    ///
    /// A frame for which the shadow stack has no room is refused the same way.
    /// Counted from the floor of the stack, its base wrapped around below zero, so
    /// it is above the old stack pointer. Nothing before this writes to the frame, and the refused exit
    /// only releases what the caller handed over, which is outside the frame.
    pub(super) fn call_depth_admission(
        &mut self,
        bounded_leaves: Option<BoundedLeaves>,
    ) -> Result<(), Diagnostic> {
        let Some(depth_global) = global_index() else {
            return Ok(());
        };
        let exceeded_global = depth_global + 1;
        let units = i64::from(self.call_units());
        if site_global().is_some() {
            // if depth == 0 { site = 0 }: a root entry, also of a direct export
            self.output.push(0x23);
            write_u32(self.output, depth_global);
            self.output.extend([0x45, 0x04, 0x40]);
            emit_site_reset(self.output);
            self.output.push(0x0b);
        }
        // depth += units, almost always 1
        self.output.push(0x23);
        write_u32(self.output, depth_global);
        self.output.push(0x41);
        write_i64(self.output, units);
        self.output.extend([0x6a, 0x24]);
        write_u32(self.output, depth_global);
        // if depth > MAX_CALL_DEPTH
        self.output.push(0x23);
        write_u32(self.output, depth_global);
        self.output.push(0x41);
        write_i64(self.output, MAX_CALL_DEPTH);
        self.output.push(0x4b); // i32.gt_u
        if self.plan.frame_size != 0 && bounded_leaves.is_none() {
            // || frame_base - floor > old_stack
            self.output.push(0x20);
            write_u32(self.output, self.plan.frame_base);
            if shadow_stack::floor() != 0 {
                self.output.push(0x41);
                write_i64(self.output, i64::from(shadow_stack::floor()));
                self.output.push(0x6b);
            }
            self.output.push(0x20);
            write_u32(self.output, self.plan.old_stack);
            self.output.extend([0x4b, 0x72]); // i32.gt_u; i32.or
        }
        self.output.extend([0x04, 0x40]); // if (void)
        self.output.extend([0x41, 0x01, 0x24]);
        write_u32(self.output, exceeded_global);
        if let (Some(global), Some(ordinal)) =
            (site_global(), crate::depth_site::ordinal(self.function))
        {
            self.output.push(0x41);
            write_i64(self.output, i64::from(ordinal));
            self.output.push(0x24);
            write_u32(self.output, global);
        }
        self.output.push(0x41);
        write_i64(self.output, i64::from(CALL_DEPTH_STATUS));
        self.output.push(0x21);
        write_u32(self.output, self.plan.status);
        if self.cleanup_plan.lexical_control.is_some() {
            let function = self.function;
            self.emit_execution_boundary_cleanup(
                crate::cleanup_plan::ExecutionBoundaryKind::FunctionEntry,
                &function.body.id,
            )?;
        }
        self.output.push(0x0c);
        write_u32(
            self.output,
            self.control_depth + self.status_exit_extra_depth,
        );
        self.output.push(0x0b); // end if
        Ok(())
    }
}

/// Subtract the function's `units` from the live-frame counter at its shared
/// exit. Every
/// entered frame -- refused or not -- incremented it exactly once in
/// [`Emitter::call_depth_admission`], so this runs unconditionally too,
/// with no entry-guard flag needed (see the module documentation). A no-op
/// unless admission is active for this build.
pub(super) fn emit_decrement(body: &mut Vec<u8>, units: u32) {
    let Some(depth_global) = global_index() else {
        return;
    };
    body.push(0x23);
    write_u32(body, depth_global);
    body.push(0x41);
    write_i64(body, i64::from(units));
    body.extend([0x6b, 0x24]);
    write_u32(body, depth_global);
}

/// Only classic data wrappers can enter these functions. Each reserves eight
/// bytes before calling its target. The target needs at most one scalar call
/// slot and can only call out to the slice validator, *after* depth admission.
/// Both depth and stack globals are private. Even if that import reenters
/// another wrapper, every suspended activation counts at least one unit.
/// A throwing import strands its depth charge too (an outer return can
/// restore more stack, never less). The first refused activation cannot call
/// out. Thus the original pre-subtraction check cannot fire. As elsewhere we
/// assume sufficient engine resources, not reuse after arbitrary interruption
/// between the wrapper's subtraction and guest call.
#[derive(Clone, Copy)]
pub(super) struct BoundedLeaves(());

pub(super) const DATA_STACK_TOP: u32 = 131_072;
const LEAF_SLOT: u32 = 8;
const _: () = assert!(
    (MAX_CALL_DEPTH as u32 + 1) * (8 + LEAF_SLOT)
        <= DATA_STACK_TOP - super::super::data_exports::SCRATCH_CAPACITY
);

impl BoundedLeaves {
    pub(super) fn prove(program: &ResolvedProgram) -> Option<Self> {
        (is_active()
            && shadow_stack::floor() == 0
            && shadow_stack::top(DATA_STACK_TOP) == DATA_STACK_TOP
            && program.permits.is_empty()
            && program.function_instances.is_empty()
            && program.function_templates.is_empty()
            && program.functions.iter().all(scalar_leaf))
        .then_some(Self(()))
    }

    pub(super) fn check_frame(self, bytes: u32) -> Result<(), Diagnostic> {
        if bytes > LEAF_SLOT {
            return Err(error("data leaf exceeded its proven shadow frame bound"));
        }
        Ok(())
    }
}

fn scalar_leaf(function: &ResolvedFunction) -> bool {
    use crate::hir::{OwnershipMode, ResolvedExprKind as Kind, ResolvedType as Ty};

    if !function.effects.is_empty()
        || function.yields.is_some()
        || !function.requires.is_empty()
        || !function.ensures.is_empty()
        || function.cleanup_plan.lexical_control.is_some()
        || !matches!(function.return_type, Ty::I64 | Ty::Usize | Ty::Bool)
        || !function.params.iter().all(|p| {
            matches!(
                (&p.ty, &p.ownership),
                (Ty::SliceU8, OwnershipMode::Borrow)
                    | (Ty::I64 | Ty::Usize | Ty::Bool, OwnershipMode::Value)
            )
        })
    {
        return false;
    }
    let parameter = |expr: &ResolvedExpr| {
        matches!(&expr.kind, Kind::Place(place)
            if place.projections.is_empty()
                && function.params.iter().any(|p| p.id == place.root && p.ty == expr.ty))
    };
    let mut expr = &function.body;
    while let Kind::Block { statements, tail } = &expr.kind {
        if !statements.is_empty() {
            return false;
        }
        expr = tail;
    }
    match &expr.kind {
        Kind::Int(_) | Kind::Usize(_) | Kind::Bool(_) => true,
        Kind::Place(_) => parameter(expr),
        Kind::Call {
            callee,
            type_arguments,
            instance: None,
            args,
        } => {
            type_arguments.is_empty()
                && matches!(
                    crate::byte_ops::by_id(callee.as_str()),
                    Some(crate::byte_ops::ByteOp::Len)
                )
                && matches!(args.as_slice(), [arg] if arg.ty == Ty::SliceU8 && parameter(arg))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn bounded_data_leaves_require_the_complete_inventory_and_actual_frame_bound() {
        let _scope = activate(4).unwrap();
        let classify = |extra: &str| {
            let source = format!(
                r#"module leaf.inventory;
@id("leaf.length") fn length(data: borrow Slice<u8>) -> usize {{ byte_len(data) }}
@id("app.main") fn main() -> i64 {{ 0 }}
@id("leaf.extra") {extra}
"#
            );
            let ast = crate::parse(&source, Path::new("leaf.spx")).unwrap();
            let program = crate::hir::resolve(&ast).unwrap();
            BoundedLeaves::prove(&program)
        };
        let proof = classify("fn other(n: i64) -> i64 { n }").unwrap();
        proof.check_frame(0).unwrap();
        proof.check_frame(8).unwrap();
        assert!(proof.check_frame(9).is_err());
        assert!(proof.check_frame(u32::MAX).is_err());
        for extra in [
            "fn other(data: borrow Slice<u8>) -> usize { length(data) }",
            "fn other(data: borrow Slice<u8>) -> usize { let n = byte_len(data); byte_len(data) }",
            "fn other(n: i64) -> i64 { n + 1 }",
            "fn other(n: i64) -> i64 requires n >= 0 { n }",
            "fn other(data: borrow Slice<u8>) -> Bytes { bytes_copy(data) }",
        ] {
            assert!(classify(extra).is_none(), "{extra}");
        }
    }
}
