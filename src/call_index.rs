use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::hir::{
    self, DeclarationId, ExpressionId, FunctionInstanceId, IdentityOrigin, ResolvedExpr,
    ResolvedExprKind, ResolvedProgram, ResolvedType,
};

#[cfg(test)]
thread_local! {
    static CAPACITY_HIGH_WATER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
fn reset_capacity_high_water() {
    CAPACITY_HIGH_WATER.with(|water| water.set(0));
}
#[cfg(test)]
fn capacity_high_water() -> usize {
    CAPACITY_HIGH_WATER.with(std::cell::Cell::get)
}
#[cfg(test)]
fn note_capacity_high_water(bytes: usize) {
    CAPACITY_HIGH_WATER.with(|water| water.set(water.get().max(bytes)));
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum PersistentCallableKind {
    Function,
    FunctionTemplate,
}

impl PersistentCallableKind {
    pub(crate) const fn text(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::FunctionTemplate => "function_template",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum CallRegion {
    Requires,
    Body,
    Ensures,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PersistentCallSite {
    pub(crate) expression: ExpressionId,
    pub(crate) owner: DeclarationId,
    pub(crate) owner_kind: PersistentCallableKind,
    pub(crate) owner_origin: IdentityOrigin,
    pub(crate) region: CallRegion,
    pub(crate) callee: DeclarationId,
    pub(crate) type_arguments: Vec<ResolvedType>,
    pub(crate) instance: Option<FunctionInstanceId>,
}

pub(crate) struct PersistentCallIndex {
    sites_by_expression: BTreeMap<String, PersistentCallSite>,
    calls_by_owner: BTreeMap<DeclarationId, BTreeSet<DeclarationId>>,
    callers_by_callee: BTreeMap<DeclarationId, BTreeSet<DeclarationId>>,
    kinds_by_owner: BTreeMap<DeclarationId, PersistentCallableKind>,
    origins_by_owner: BTreeMap<DeclarationId, IdentityOrigin>,
}

/// Complete ordinary HIR validation of this exact immutable program borrow.
/// This is a live compiler receipt, with no serialized or unchecked constructor.
/// It carries no allocation or publication authority.
#[repr(transparent)]
pub(crate) struct ValidatedBorrow<'a>(&'a ResolvedProgram);

impl<'a> ValidatedBorrow<'a> {
    pub(crate) fn validate(program: &'a ResolvedProgram) -> Result<Self, Diagnostic> {
        hir::validate(program)?;
        Ok(Self(program))
    }

    pub(crate) fn program(&self) -> &'a ResolvedProgram {
        self.0
    }

    // Descriptor replay can borrow the same validation, but cannot recover
    // or invent a staged selection once that decision has been discarded.
    pub(crate) fn receipt(&self) -> OrdinaryValidatedProgram<'a> {
        OrdinaryValidatedProgram {
            validation: Self(self.0),
            static_text: None,
        }
    }
}

/// A cross-target receipt can also retain the validator's Wasm decision.
pub(crate) struct OrdinaryValidatedProgram<'a> {
    validation: ValidatedBorrow<'a>,
    static_text: Option<bool>,
}
impl<'a> OrdinaryValidatedProgram<'a> {
    pub(crate) fn validate(program: &'a ResolvedProgram) -> Result<Self, Diagnostic> {
        Ok(ValidatedBorrow::validate(program)?.receipt())
    }

    pub(crate) fn into_borrow(self) -> ValidatedBorrow<'a> {
        self.validation
    }

    /// Complete validation for an explicit compiler stage. Replay scratch has
    /// its existing bounded owner; the returned borrow grants no output bytes.
    pub(crate) fn validate_staged(program: &'a ResolvedProgram) -> Result<Self, Diagnostic> {
        let static_text = hir::validate_with_static_text(program)?;
        Ok(Self {
            validation: ValidatedBorrow(program),
            static_text: Some(static_text),
        })
    }
    /// Whether the staged validation of this program selected borrowed text
    /// from literals. A receipt of `validate` does not hold the answer.
    pub(crate) fn static_text(&self) -> Option<bool> {
        self.static_text
    }
    pub(crate) fn program(&self) -> &'a ResolvedProgram {
        self.validation.program()
    }
}

impl PersistentCallIndex {
    pub(crate) fn build(program: &ResolvedProgram) -> Result<Self, Diagnostic> {
        let validated = OrdinaryValidatedProgram::validate(program)?;
        Self::build_validated(&validated)
    }
    pub(crate) fn build_validated(
        validated: &OrdinaryValidatedProgram<'_>,
    ) -> Result<Self, Diagnostic> {
        // Reusing semantic validation never clears or bypasses a sticky account.
        if !crate::bounded_output::reserve_active_required(0) {
            return Err(Diagnostic::io("SPX-H006", String::new()));
        }
        let program = validated.program();
        let mut index = Self {
            sites_by_expression: BTreeMap::new(),
            calls_by_owner: BTreeMap::new(),
            callers_by_callee: BTreeMap::new(),
            kinds_by_owner: BTreeMap::new(),
            origins_by_owner: BTreeMap::new(),
        };
        for function in &program.functions {
            index.add_owner(
                program,
                &function.id,
                PersistentCallableKind::Function,
                &function.requires,
                &function.body,
                &function.ensures,
            )?;
        }
        for template in &program.function_templates {
            index.add_owner(
                program,
                &template.id,
                PersistentCallableKind::FunctionTemplate,
                &template.requires,
                &template.body,
                &template.ensures,
            )?;
        }

        // Graph v36 call closure includes conservative indirect candidates.
        // Direct call-site records stay direct: one invocation is not forged
        // into several independent source call expressions.
        for function in &program.functions {
            let mut dependencies = BTreeSet::new();
            hir::function_value::walk(function, |expression| match &expression.kind {
                // Persistent dependencies retain body callees for linking and
                // review. Creation is still an atomic Copy operation; exact
                // execution edges belong to the derived closure body graph.
                ResolvedExprKind::Closure { body, .. } => {
                    hir::visit_resolved_calls(body, &mut |callee, _, _| {
                        dependencies.insert(callee.clone());
                    });
                }
                ResolvedExprKind::FunctionReference { target } => {
                    dependencies.insert(target.clone());
                }
                ResolvedExprKind::Invoke { callable, .. } => dependencies.extend(
                    hir::function_value::compatible_targets(program, &callable.ty)
                        .into_iter()
                        .map(|target| target.id.clone()),
                ),
                _ => {}
            });
            index
                .calls_by_owner
                .get_mut(&function.id)
                .expect("registered function")
                .extend(dependencies);
        }

        let owners = index
            .kinds_by_owner
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>();
        for callees in index.calls_by_owner.values_mut() {
            callees.retain(|callee| owners.contains(callee));
        }
        index.callers_by_callee = owners
            .iter()
            .cloned()
            .map(|owner| (owner, BTreeSet::new()))
            .collect();
        for (caller, callees) in &index.calls_by_owner {
            for callee in callees {
                if owners.contains(callee) {
                    index
                        .callers_by_callee
                        .get_mut(callee)
                        .expect("known callable has a reverse-index entry")
                        .insert(caller.clone());
                }
            }
        }
        Ok(index)
    }

    pub(crate) fn site(&self, expression: &str) -> Option<&PersistentCallSite> {
        self.sites_by_expression.get(expression)
    }

    pub(crate) fn calls_by_owner(&self) -> &BTreeMap<DeclarationId, BTreeSet<DeclarationId>> {
        &self.calls_by_owner
    }

    pub(crate) fn callers_by_callee(&self) -> &BTreeMap<DeclarationId, BTreeSet<DeclarationId>> {
        &self.callers_by_callee
    }

    pub(crate) fn kind(&self, owner: &DeclarationId) -> Option<PersistentCallableKind> {
        self.kinds_by_owner.get(owner).copied()
    }

    pub(crate) fn origin(&self, owner: &DeclarationId) -> Option<IdentityOrigin> {
        self.origins_by_owner.get(owner).copied()
    }

    fn add_owner(
        &mut self,
        program: &ResolvedProgram,
        owner: &DeclarationId,
        kind: PersistentCallableKind,
        requires: &[ResolvedExpr],
        body: &ResolvedExpr,
        ensures: &[ResolvedExpr],
    ) -> Result<(), Diagnostic> {
        let declaration = program.declarations.declaration(owner).ok_or_else(|| {
            call_index_error(format!(
                "callable `{owner}` is absent from declaration metadata"
            ))
        })?;
        if self.kinds_by_owner.insert(owner.clone(), kind).is_some()
            || self
                .origins_by_owner
                .insert(owner.clone(), declaration.identity_origin)
                .is_some()
            || self
                .calls_by_owner
                .insert(owner.clone(), BTreeSet::new())
                .is_some()
        {
            return Err(call_index_error(format!(
                "duplicate callable owner `{owner}`"
            )));
        }
        for expression in requires {
            self.visit_expr(
                owner,
                kind,
                declaration.identity_origin,
                CallRegion::Requires,
                expression,
            )?;
        }
        self.visit_expr(
            owner,
            kind,
            declaration.identity_origin,
            CallRegion::Body,
            body,
        )?;
        for expression in ensures {
            self.visit_expr(
                owner,
                kind,
                declaration.identity_origin,
                CallRegion::Ensures,
                expression,
            )?;
        }
        Ok(())
    }

    fn visit_expr(
        &mut self,
        owner: &DeclarationId,
        owner_kind: PersistentCallableKind,
        owner_origin: IdentityOrigin,
        region: CallRegion,
        expression: &ResolvedExpr,
    ) -> Result<(), Diagnostic> {
        enum Frame<'a> {
            Enter(&'a ResolvedExpr),
            Children(&'a ResolvedExpr, usize),
        }
        #[cfg(target_pointer_width = "64")]
        const {
            assert!(std::mem::size_of::<Frame<'static>>() == 16)
        };
        fn child(expression: &ResolvedExpr, index: usize) -> Option<&ResolvedExpr> {
            match &expression.kind {
                ResolvedExprKind::Closure { captures, .. } => {
                    captures.get(index).map(|capture| &capture.value)
                }
                ResolvedExprKind::FunctionReference { .. } => None,
                ResolvedExprKind::Invoke { callable, args } => std::iter::once(callable.as_ref())
                    .chain(args.iter())
                    .nth(index),
                ResolvedExprKind::Call { args, .. }
                | ResolvedExprKind::LiteralFormat { args, .. }
                | ResolvedExprKind::VecFieldRead { args, .. }
                | ResolvedExprKind::RowLoan { args, .. } => args.get(index),
                ResolvedExprKind::NativeRustImportCall(call) => call.args.get(index),
                ResolvedExprKind::HostCommandCall(call) => call.args.get(index),
                ResolvedExprKind::ByteRange {
                    source, start, end, ..
                } => [source.as_ref(), start.as_ref(), end.as_ref()]
                    .get(index)
                    .copied(),
                ResolvedExprKind::LexicalExit { value, .. } => {
                    (index == 0).then_some(value.as_deref()).flatten()
                }
                ResolvedExprKind::Unary { value, .. }
                | ResolvedExprKind::Project { base: value, .. }
                | ResolvedExprKind::Try { operand: value, .. }
                | ResolvedExprKind::TryOption { operand: value, .. }
                | ResolvedExprKind::Upcast { source: value }
                | ResolvedExprKind::Yield { request: value } => (index == 0).then_some(value),
                ResolvedExprKind::Binary { left, right, .. } => {
                    [left.as_ref(), right.as_ref()].get(index).copied()
                }
                ResolvedExprKind::Block { statements, tail }
                | ResolvedExprKind::VecConstructor {
                    statements, tail, ..
                } => {
                    let mut offset = 0;
                    for statement in statements {
                        let count = statement.child_count();
                        if index < offset + count {
                            return statement.child(index - offset);
                        }
                        offset += count;
                    }
                    (index == offset).then_some(tail)
                }
                ResolvedExprKind::If {
                    condition,
                    then_branch,
                    else_branch,
                } => [
                    condition.as_ref(),
                    then_branch.as_ref(),
                    else_branch.as_ref(),
                ]
                .get(index)
                .copied(),
                ResolvedExprKind::ConstructRecord { fields, .. }
                | ResolvedExprKind::ConstructVariant { fields, .. } => {
                    fields.get(index).map(|field| &field.value)
                }
                ResolvedExprKind::Match {
                    scrutinee, arms, ..
                } => {
                    if index == 0 {
                        Some(scrutinee)
                    } else {
                        // Refutable Match v1: guards are evaluated children
                        // between the scrutinee and the arm values.
                        let mut cursor = index - 1;
                        for arm in arms {
                            if let Some(guard) = &arm.guard {
                                if cursor == 0 {
                                    return Some(guard.as_ref());
                                }
                                cursor -= 1;
                            }
                            if cursor == 0 {
                                return Some(&arm.value);
                            }
                            cursor -= 1;
                        }
                        None
                    }
                }
                ResolvedExprKind::UpdateRecord { base, fields, .. } => {
                    if index == 0 {
                        Some(base)
                    } else {
                        fields.get(index - 1).map(|field| &field.value)
                    }
                }
                ResolvedExprKind::Int(_)
                | ResolvedExprKind::Uint32(_)
                | ResolvedExprKind::Int32(_)
                | ResolvedExprKind::Char(_)
                | ResolvedExprKind::Uint8(_)
                | ResolvedExprKind::Usize(_)
                | ResolvedExprKind::Float32(_)
                | ResolvedExprKind::Float64(_)
                | ResolvedExprKind::Bool(_)
                | ResolvedExprKind::String(_)
                | ResolvedExprKind::BorrowedUtf8Literal(_)
                | ResolvedExprKind::ArrayU8(_)
                | ResolvedExprKind::RepeatArrayU8 { .. }
                | ResolvedExprKind::BorrowPlace { .. }
                | ResolvedExprKind::Place(_) => None,
            }
        }

        let mut frames = vec![Frame::Enter(expression)];
        while let Some(frame) = frames.pop() {
            #[cfg(test)]
            note_capacity_high_water(
                frames.capacity() * std::mem::size_of::<Frame<'_>>()
                    + self
                        .sites_by_expression
                        .iter()
                        .map(|(key, site)| {
                            std::mem::size_of::<(String, PersistentCallSite)>()
                                + key.capacity()
                                + site.type_arguments.capacity()
                                    * std::mem::size_of::<ResolvedType>()
                        })
                        .sum::<usize>()
                    + self
                        .calls_by_owner
                        .values()
                        .map(|values| values.len() * std::mem::size_of::<DeclarationId>())
                        .sum::<usize>(),
            );
            match frame {
                Frame::Enter(expression) => {
                    if let ResolvedExprKind::Call {
                        callee,
                        type_arguments,
                        instance,
                        ..
                    } = &expression.kind
                    {
                        let site = PersistentCallSite {
                            expression: expression.id.clone(),
                            owner: owner.clone(),
                            owner_kind,
                            owner_origin,
                            region,
                            callee: callee.clone(),
                            type_arguments: type_arguments.clone(),
                            instance: instance.clone(),
                        };
                        if self
                            .sites_by_expression
                            .insert(expression.id.as_str().to_owned(), site)
                            .is_some()
                        {
                            return Err(call_index_error(format!(
                                "call expression `{}` has multiple source owners",
                                expression.id
                            )));
                        }
                        self.calls_by_owner
                            .get_mut(owner)
                            .expect("registered owner remains indexed")
                            .insert(callee.clone());
                    }
                    frames.push(Frame::Children(expression, 0));
                }
                Frame::Children(expression, index) => {
                    if let Some(next) = child(expression, index) {
                        frames.push(Frame::Children(expression, index + 1));
                        frames.push(Frame::Enter(next));
                    }
                }
            }
        }
        Ok(())
    }
}

fn call_index_error(message: String) -> Diagnostic {
    Diagnostic::io("SPX-G003", message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expression_lookup_requires_the_exact_indexed_id() {
        let source = r#"module call.index;
@id("helper.answer") fn answer()->i64{42}
@id("app.main") fn main()->i64{answer()}
"#;
        let program = crate::parse(source, std::path::Path::new("call-index.spx")).unwrap();
        let resolved = hir::resolve(&program).unwrap();
        reset_capacity_high_water();
        let index = PersistentCallIndex::build(&resolved).unwrap();
        assert!(capacity_high_water() > 0);
        let expression = index.sites_by_expression.keys().next().unwrap().clone();

        assert_eq!(
            index.site(&expression).unwrap().expression.as_str(),
            expression
        );
        assert!(index.site(&format!("{expression}.suffix")).is_none());
    }
}

#[cfg(test)]
mod validation_receipt_tests;
