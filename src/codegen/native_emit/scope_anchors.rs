//! Lexical scope-exit anchors for native blocks.
//!
//! Every block settles the finalizable slots in its own canonical region,
//! including String operands nested in scalar statements and tails. Nested
//! blocks and match arms settle their own regions and are not entered.

use std::collections::BTreeSet;

use super::is_direct_plan_owned;
use crate::cleanup_plan::StorageId;
use crate::hir::{ResolvedExpr, ResolvedExprKind, ResolvedProgram, ResolvedStatement};

pub(super) fn block_anchors(
    program: &ResolvedProgram,
    plan: &crate::codegen::native_bytes::NativeBytesPlan,
    block: &ResolvedExpr,
) -> BTreeSet<StorageId> {
    let (ResolvedExprKind::Block { statements, tail }
    | ResolvedExprKind::VecConstructor {
        statements, tail, ..
    }) = &block.kind
    else {
        return BTreeSet::new();
    };
    let owned = |storage: &StorageId, ty: &crate::hir::ResolvedType| {
        is_direct_plan_owned(program, ty) || plan.has_projected_leaves(storage)
    };
    let mut anchors = BTreeSet::new();
    for statement in statements {
        if let ResolvedStatement::Let { binding, .. } = statement {
            let storage = StorageId::Value(binding.id.clone());
            if owned(&storage, &binding.ty) {
                anchors.insert(storage);
            }
        }
        let value = match statement {
            ResolvedStatement::Let { value, .. }
            | ResolvedStatement::Assign { value, .. }
            | ResolvedStatement::CopyDiscard { value, .. } => Some(value),
            ResolvedStatement::Unsafe { body, .. } => Some(body.as_ref()),
            ResolvedStatement::While { .. } | ResolvedStatement::LexicalWhile { .. } => None,
        };
        if let Some(value) = value {
            let storage = StorageId::Temporary(value.id.clone());
            if owned(&storage, &value.ty) {
                anchors.insert(storage);
            }
            nested_temporaries(value, plan, &mut anchors);
        }
    }
    nested_temporaries(tail, plan, &mut anchors);
    anchors
}

/// A block's direct storage: its owned `let` bindings and owned statement
/// values. These always live in the block's own region.
fn direct_block_anchors(
    program: &ResolvedProgram,
    plan: &crate::codegen::native_bytes::NativeBytesPlan,
    block: &ResolvedExpr,
) -> BTreeSet<StorageId> {
    let (ResolvedExprKind::Block { statements, tail }
    | ResolvedExprKind::VecConstructor {
        statements, tail, ..
    }) = &block.kind
    else {
        return BTreeSet::new();
    };
    let owned = |storage: &StorageId, ty: &crate::hir::ResolvedType| {
        is_direct_plan_owned(program, ty) || plan.has_projected_leaves(storage)
    };
    let mut anchors = BTreeSet::new();
    // The block's own result slot belongs to its region too.
    let result = StorageId::Temporary(tail.id.clone());
    if plan.is_region_slot(&result) {
        anchors.insert(result);
    }
    for statement in statements {
        if let ResolvedStatement::Let { binding, .. } = statement {
            let storage = StorageId::Value(binding.id.clone());
            if owned(&storage, &binding.ty) {
                anchors.insert(storage);
            }
        }
        if let ResolvedStatement::Let { value, .. }
        | ResolvedStatement::Assign { value, .. }
        | ResolvedStatement::CopyDiscard { value, .. } = statement
        {
            let storage = StorageId::Temporary(value.id.clone());
            if owned(&storage, &value.ty) {
                anchors.insert(storage);
            }
        }
    }
    anchors
}

/// Finalizable temporaries of `root` and its descendants in the same
/// lexical region.
fn nested_temporaries(
    root: &ResolvedExpr,
    plan: &crate::codegen::native_bytes::NativeBytesPlan,
    anchors: &mut BTreeSet<StorageId>,
) {
    let mut pending = vec![root];
    while let Some(expression) = pending.pop() {
        let storage = StorageId::Temporary(expression.id.clone());
        if plan.is_region_slot(&storage) {
            anchors.insert(storage.clone());
        }
        match &expression.kind {
            ResolvedExprKind::Block { .. }
            | ResolvedExprKind::VecConstructor { .. }
            | ResolvedExprKind::Closure { .. } => {}
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                // Direct HIR arms share this region. A Block arm's result
                // slot belongs here too, but its children belong to its own
                // region and are excluded by the Block case above.
                pending.extend([
                    else_branch.as_ref(),
                    then_branch.as_ref(),
                    condition.as_ref(),
                ]);
            }
            ResolvedExprKind::Match {
                mode,
                scrutinee,
                arms,
            } => {
                pending.push(scrutinee);
                if crate::hir::match_arms_share_region(*mode, scrutinee, arms) {
                    pending.extend(arms.iter().map(|arm| &arm.value));
                }
            }
            // An owning update settles its base and replacements at the end of
            // a region of its own.
            ResolvedExprKind::UpdateRecord { .. } if plan.has_projected_leaves(&storage) => {}
            _ => crate::interpreter::push_trace_child_expressions(expression, &mut pending),
        }
    }
}

impl<'a, O: super::COutput> super::CEmitter<'a, O> {
    /// Owned temporaries that `value` evaluates directly in the region around
    /// it. They anchor a match arm or guard that binds no owner itself.
    pub(super) fn region_temporaries(&self, value: &ResolvedExpr) -> BTreeSet<StorageId> {
        let mut anchors = BTreeSet::new();
        if let Some(plan) = self.bytes_plan {
            nested_temporaries(value, &plan, &mut anchors);
            anchors.retain(|storage| plan.has_runtime_lifecycle(storage));
        }
        anchors
    }

    /// Replay the scope exit of an `own` or `borrow` match arm. The owned
    /// bindings identify its region, or else the temporaries of its value.
    pub(super) fn emit_match_arm_scope_exit(
        &mut self,
        bindings: BTreeSet<StorageId>,
        value: &ResolvedExpr,
    ) -> Result<(), crate::diagnostic::Diagnostic> {
        let anchors = if bindings.is_empty() {
            self.region_temporaries(value)
        } else {
            bindings
        };
        if let Some(plan) = self.bytes_plan {
            for line in plan.scope_exit(&anchors)?.lines() {
                self.line(line);
            }
        }
        Ok(())
    }

    pub(super) fn emit_block_plan_scope_exit(
        &mut self,
        block: &ResolvedExpr,
    ) -> Result<(), crate::diagnostic::Diagnostic> {
        if let Some(plan) = self.bytes_plan {
            let cleanup = plan.block_scope_exit(
                &block_anchors(self.program, &plan, block),
                &direct_block_anchors(self.program, &plan, block),
            )?;
            for line in cleanup.lines() {
                self.line(line);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_hir_if_arms_remain_in_the_enclosing_block_region() {
        let ast = crate::parse(
            r#"module test.direct_if;
@id("app.main") fn main() -> i64 {
    let mut i = 0;
    let limit = 3;
    while i < limit {
        let size = if i == 0 { string_len("ab") } else { string_len("c") };
        i = i + size;
        0
    }
    i
}"#,
            "direct-if-arms.spx",
        )
        .unwrap();
        let mut program = crate::hir::resolve(&ast).unwrap();
        let function = &mut program.functions[0];
        let execution = crate::hir::FunctionExecutionId::Monomorphic(function.id.clone());
        let ResolvedExprKind::Block { statements, .. } = &mut function.body.kind else {
            panic!()
        };
        let ResolvedStatement::While { body, .. } = &mut statements[2] else {
            panic!()
        };
        let ResolvedExprKind::Block { statements, .. } = &mut body.kind else {
            panic!()
        };
        let ResolvedStatement::Let { value, .. } = &mut statements[0] else {
            panic!()
        };
        let ResolvedExprKind::If {
            then_branch,
            else_branch,
            ..
        } = &mut value.kind
        else {
            panic!()
        };
        let mut expected = BTreeSet::new();
        for (suffix, branch) in [("then", then_branch), ("else", else_branch)] {
            let ResolvedExprKind::Block { statements, tail } = &branch.kind else {
                panic!()
            };
            assert!(statements.is_empty());
            *branch = tail.clone();
            let path = format!("body.s2.body.s0.value.{suffix}");
            branch.id = crate::hir::ExpressionId::new(&execution, &path);
            let ResolvedExprKind::Call { args, .. } = &mut branch.kind else {
                panic!()
            };
            for (index, argument) in args.iter_mut().enumerate() {
                argument.id =
                    crate::hir::ExpressionId::new(&execution, &format!("{path}.arg.{index}"));
            }
            expected.insert(StorageId::Temporary(args[0].id.clone()));
        }
        // This admitted HIR shape has no lexical branch Blocks. Rebuild every
        // derived ownership proof, then require ordinary validation/replay.
        program.functions[0].loan_plan =
            crate::loan_plan::build_plan(&program, &program.functions[0]).unwrap();
        program.functions[0].cleanup =
            crate::cleanup::build_inventory(&program, &program.functions[0]).unwrap();
        program.functions[0].cleanup_plan =
            crate::cleanup_plan::build_plan(&program, &program.functions[0]).unwrap();
        crate::hir::validate(&program).unwrap();
        let function = &program.functions[0];
        let plan = crate::codegen::native_bytes::NativeBytesPlan::build(function)
            .unwrap()
            .unwrap();
        let ResolvedExprKind::Block { statements, .. } = &function.body.kind else {
            panic!()
        };
        let ResolvedStatement::While { body, .. } = &statements[2] else {
            panic!()
        };
        let anchors = block_anchors(&program, &plan, body);
        assert_eq!(anchors, expected);
        let region = function
            .cleanup_plan
            .regions
            .iter()
            .find(|region| region.slots.contains(anchors.first().unwrap()))
            .unwrap();
        assert!(anchors.iter().all(|anchor| region.slots.contains(anchor)));
        let exit = &function.cleanup_plan.exits[region.normal_scope_end.0 as usize];
        assert_eq!(exit.finalize_in_order.len(), 2);
        assert!(!plan.scope_exit(&anchors).unwrap().is_empty());
        crate::codegen::emit_hir_c(&program).unwrap();
    }
}
