//! Complete ordinary inventory validation with bounded retained directories.
//! This compatibility collector has no physical payer. Paid adoption is separate;
//! it must not be confused with the selected primitive constructor boundary.
use super::inventory_builder::OrdinaryShape;
use super::*;
mod generic_record;
mod support;
#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Summary {
    pub(crate) has_nested_owned_bytes: bool,
    pub(crate) has_variant: bool,
    pub(crate) has_iterator: bool,
    pub(crate) storage_count: usize,
    pub(crate) flag_count: usize,
}

#[derive(Default)]
struct Slots {
    count: usize,
    last: Option<CleanupStorageSlot>,
    nested: bool,
    variant: bool,
    profile_error: Option<Diagnostic>,
}
impl Slots {
    fn len(&self) -> usize {
        self.count
    }
    fn iter(&self) -> std::option::Iter<'_, CleanupStorageSlot> {
        self.last.iter()
    }
    fn push(&mut self, slot: CleanupStorageSlot) {
        // add_slot checks u32 conversion before every push, so count cannot wrap.
        self.count += 1;
        self.variant |= shape_contains_variant(&slot.shape);
        match cleanup_shape_profile(&slot.shape) {
            Ok(profile) => self.nested |= profile.has_nested_owned_bytes,
            Err(error) if self.profile_error.is_none() => self.profile_error = Some(error),
            Err(_) => {}
        }
        // conditional_entry only queries the slot just returned by add_slot.
        self.last = Some(slot);
    }
}
#[derive(Default)]
struct Flags {
    count: usize,
    iterator: bool,
}
impl Flags {
    fn len(&self) -> usize {
        self.count
    }
    fn push(&mut self, flag: CleanupFlag) {
        // Each flag constructor checks u32 conversion before this append.
        self.count += 1;
        self.iterator |= flag.lifecycle.as_str() == ITER_DROP_LIFECYCLE_ID;
    }
}
struct Discard<T>(std::marker::PhantomData<T>);
impl<T> Default for Discard<T> {
    fn default() -> Self {
        Self(std::marker::PhantomData)
    }
}
impl<T> Discard<T> {
    fn push(&mut self, _value: T) {}
}

pub(crate) fn collect(
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
) -> Result<Summary, Diagnostic> {
    let mut builder = InventoryBuilder {
        program,
        slots: Slots::default(),
        flags: Flags::default(),
        live_owned_parameters: Discard::default(),
        conditional_owned_parameters: Discard::default(),
    };

    for (parameter_index, parameter) in function.params.iter().enumerate() {
        builder.charge(1)?;
        if parameter.ownership == OwnershipMode::Own && builder.needs_drop(&parameter.ty)? {
            let storage = builder.add_slot(
                CleanupStorageOrigin::Parameter {
                    value: builder.clone_owned(&parameter.id)?,
                    parameter_index: u32::try_from(parameter_index)
                        .map_err(|_| cleanup_error("too many function parameters"))?,
                },
                builder.clone_owned(&parameter.ty)?,
            )?;
            if let Some(entry) = builder.conditional_entry(storage)? {
                support::reserve(&mut builder.conditional_owned_parameters, 1)?;
                builder.conditional_owned_parameters.push(entry);
            } else {
                support::reserve(&mut builder.live_owned_parameters, 1)?;
                builder.live_owned_parameters.push(storage);
            }
        }
    }

    for expression in &function.requires {
        builder.collect_expression(expression)?;
    }
    builder.collect_expression(&function.body)?;
    if builder.needs_drop(&function.return_type)? {
        builder.add_slot(
            CleanupStorageOrigin::ProvisionalResult {
                value: builder.clone_owned(&function.result_id)?,
            },
            builder.clone_owned(&function.return_type)?,
        )?;
    }
    for expression in &function.ensures {
        builder.collect_expression(expression)?;
    }

    // Publication follows the entire signature/contracts/body/ensures walk.
    // The old second profile pass selects the first slot failure only after that
    // walk. Keep that delayed selection even though completed shapes are released.
    if let Some(error) = builder.slots.profile_error {
        return Err(error);
    }
    Ok(Summary {
        has_nested_owned_bytes: builder.slots.nested,
        has_variant: builder.slots.variant,
        has_iterator: builder.flags.iterator,
        storage_count: builder.slots.count,
        flag_count: builder.flags.count,
    })
}

struct InventoryBuilder<'a> {
    program: &'a dyn crate::cleanup::ReplayContext,
    slots: Slots,
    flags: Flags,
    live_owned_parameters: Discard<CleanupStorageId>,
    conditional_owned_parameters: Discard<ConditionalVariantEntry>,
}
impl<'a> OrdinaryShape<'a> for InventoryBuilder<'a> {
    fn context(&self) -> &'a dyn ReplayContext {
        self.program
    }
    fn charge_frame(&self) -> Result<(), Diagnostic> {
        self.charge(1)
    }
    fn shape_needs_drop(&self, ty: &ResolvedType) -> Result<bool, Diagnostic> {
        self.needs_drop(ty)
    }
    fn generic_shape(
        &mut self,
        ty: &ResolvedType,
        storage: CleanupStorageId,
        projections: &[DeclarationId],
    ) -> Result<FieldLivenessShape, Diagnostic> {
        self.shape_for_concrete_generic_record(ty, storage, projections)
    }
    fn flag_count(&self) -> usize {
        self.flags.len()
    }
    fn push_flag(&mut self, flag: CleanupFlag) {
        self.flags.push(flag);
    }
}

impl InventoryBuilder<'_> {
    fn charge(&self, _units: usize) -> Result<(), Diagnostic> {
        Ok(())
    }
    fn needs_drop(&self, ty: &ResolvedType) -> Result<bool, Diagnostic> {
        type_needs_resource_cleanup(self.program, ty).map_err(cleanup_error)
    }
    fn clone_owned<T: Clone>(&self, value: &T) -> Result<T, Diagnostic> {
        Ok(value.clone())
    }
    fn add_slot(
        &mut self,
        origin: CleanupStorageOrigin,
        ty: ResolvedType,
    ) -> Result<CleanupStorageId, Diagnostic> {
        let index = u32::try_from(self.slots.len())
            .map_err(|_| cleanup_error("too many cleanup storage candidates"))?;
        let storage = CleanupStorageId(index);
        let shape = self.ordinary_shape(&ty, storage)?;
        support::reserve(&mut self.slots, 1)?;
        self.slots.push(CleanupStorageSlot {
            id: storage,
            discovery_index: index,
            origin,
            ty,
            shape,
        });
        Ok(storage)
    }

    fn conditional_entry(
        &self,
        storage: CleanupStorageId,
    ) -> Result<Option<ConditionalVariantEntry>, Diagnostic> {
        let slot = self
            .slots
            .iter()
            .find(|slot| slot.id == storage)
            .ok_or_else(|| cleanup_error("conditional entry references unknown storage"))?;
        let FieldLivenessShape::Variant { declaration, cases } = &slot.shape else {
            return Ok(None);
        };
        let mut conditional_cases = Vec::with_capacity(cases.len());
        for case in cases {
            let mut live_flags = Vec::new();
            for field in &case.fields {
                collect_shape_flags(&field.shape, &mut live_flags);
            }
            conditional_cases.push(ConditionalVariantCase {
                case: case.case.clone(),
                live_flags,
            });
        }
        Ok(Some(ConditionalVariantEntry {
            storage,
            variant: declaration.clone(),
            cases: conditional_cases,
        }))
    }

    fn collect_expression(&mut self, expression: &ResolvedExpr) -> Result<(), Diagnostic> {
        enum Frame<'a> {
            Enter(&'a ResolvedExpr),
            Children(&'a ResolvedExpr, usize),
            Finish(&'a ResolvedExpr),
            AddBinding(&'a ResolvedBinding),
            AddPatternBindings(&'a crate::hir::ResolvedMatchPattern),
            AddUpdateBase(&'a ResolvedExpr),
        }

        const { assert!(std::mem::size_of::<Frame<'static>>() == 24) };

        let mut frames = vec![Frame::Enter(expression)];
        while let Some(frame) = frames.pop() {
            self.charge(1)?;

            match frame {
                Frame::Enter(expression) => {
                    support::reserve_legacy(
                        &mut frames,
                        2,
                        "cleanup traversal capacity exceeds address space",
                    )?;
                    frames.push(Frame::Finish(expression));
                    frames.push(Frame::Children(expression, 0));
                }
                Frame::Children(expression, index) => {
                    support::reserve_legacy(
                        &mut frames,
                        2,
                        "cleanup traversal capacity exceeds address space",
                    )?;
                    let mut enter = None;
                    let mut action = None;
                    match &expression.kind {
                        ResolvedExprKind::Closure { captures, .. } => {
                            enter = captures.get(index).map(|capture| &capture.value);
                        }
                        ResolvedExprKind::FunctionReference { .. } => {}
                        ResolvedExprKind::Invoke { callable, args } => {
                            enter = if index == 0 {
                                Some(callable.as_ref())
                            } else {
                                args.get(index - 1)
                            };
                        }
                        ResolvedExprKind::Call { args, .. }
                        | ResolvedExprKind::LiteralFormat { args, .. }
                        | ResolvedExprKind::VecFieldRead { args, .. }
                        | ResolvedExprKind::RowLoan { args, .. } => {
                            enter = args.get(index);
                        }
                        ResolvedExprKind::NativeRustImportCall(call) => {
                            enter = call.args.get(index);
                        }
                        ResolvedExprKind::HostCommandCall(call) => {
                            enter = call.args.get(index);
                        }
                        ResolvedExprKind::ByteRange {
                            source, start, end, ..
                        } => {
                            enter = [source.as_ref(), start.as_ref(), end.as_ref()]
                                .get(index)
                                .copied();
                        }
                        ResolvedExprKind::Unary { value, .. }
                        | ResolvedExprKind::Project { base: value, .. }
                        | ResolvedExprKind::Try { operand: value, .. }
                        | ResolvedExprKind::TryOption { operand: value, .. }
                        | ResolvedExprKind::Upcast { source: value }
                        | ResolvedExprKind::Yield { request: value } => {
                            enter = (index == 0).then_some(value.as_ref());
                        }
                        ResolvedExprKind::LexicalExit { value, .. } => {
                            enter = value.as_deref().filter(|_| index == 0);
                        }
                        ResolvedExprKind::Binary { left, right, .. } => {
                            enter = match index {
                                0 => Some(left),
                                1 => Some(right),
                                _ => None,
                            };
                        }
                        ResolvedExprKind::Block { statements, tail }
                        | ResolvedExprKind::VecConstructor {
                            statements, tail, ..
                        } => {
                            // Only lets add a trailing binding step; other statements keep walking.
                            let per_statement = |statement: &ResolvedStatement| {
                                statement.child_count().saturating_add(usize::from(matches!(
                                    statement,
                                    ResolvedStatement::Let { .. }
                                )))
                            };
                            let mut offset = 0usize;
                            let mut matched = None;
                            for statement in statements.iter() {
                                self.charge(1)?;
                                let steps = per_statement(statement);
                                if index < offset + steps {
                                    let within = index - offset;
                                    if within < statement.child_count() {
                                        enter = statement.child(within);
                                    }
                                    // Only `let` statements carry bindings;
                                    // assignment, unsafe, and while
                                    // statements add none here.
                                    if within == statement.child_count() {
                                        if let ResolvedStatement::Let { binding, .. } = statement {
                                            action = Some(Frame::AddBinding(binding));
                                        }
                                    }
                                    matched = Some(());
                                    break;
                                }
                                offset += steps;
                            }
                            if matched.is_none() && index == offset {
                                enter = Some(tail);
                            }
                        }
                        ResolvedExprKind::If {
                            condition,
                            then_branch,
                            else_branch,
                        } => {
                            enter = match index {
                                0 => Some(condition),
                                1 => Some(then_branch),
                                2 => Some(else_branch),
                                _ => None,
                            };
                        }
                        ResolvedExprKind::ConstructRecord { fields, .. }
                        | ResolvedExprKind::ConstructVariant { fields, .. } => {
                            enter = fields.get(index).map(|field| &field.value);
                        }
                        ResolvedExprKind::Match {
                            scrutinee, arms, ..
                        } => {
                            enter = if index == 0 {
                                Some(scrutinee)
                            } else {
                                let mut cursor = index - 1;
                                let mut found = None;
                                for arm in arms {
                                    self.charge(1)?;
                                    if cursor == 0 {
                                        action = Some(Frame::AddPatternBindings(&arm.pattern));
                                        break;
                                    }
                                    cursor -= 1;
                                    if let Some(guard) = &arm.guard {
                                        if cursor == 0 {
                                            found = Some(guard.as_ref());
                                            break;
                                        }
                                        cursor -= 1;
                                    }
                                    if cursor == 0 {
                                        found = Some(&arm.value);
                                        break;
                                    }
                                    cursor -= 1;
                                }
                                found
                            };
                        }
                        ResolvedExprKind::UpdateRecord { base, fields, .. } => {
                            if index == 0 {
                                enter = Some(base);
                            } else if index == 1 {
                                action = Some(Frame::AddUpdateBase(base));
                            } else {
                                enter = fields.get(index - 2).map(|field| &field.value);
                            }
                        }
                        ResolvedExprKind::Int(_)
                        | ResolvedExprKind::Int32(_)
                        | ResolvedExprKind::Char(_)
                        | ResolvedExprKind::Uint8(_)
                        | ResolvedExprKind::Usize(_)
                        | ResolvedExprKind::ArrayU8(_)
                        | ResolvedExprKind::RepeatArrayU8 { .. }
                        | ResolvedExprKind::Float32(_)
                        | ResolvedExprKind::Float64(_)
                        | ResolvedExprKind::Bool(_)
                        | ResolvedExprKind::String(_)
                        | ResolvedExprKind::BorrowedUtf8Literal(_)
                        | ResolvedExprKind::Place(_)
                        | ResolvedExprKind::BorrowPlace { .. } => {}
                    }
                    if enter.is_some() || action.is_some() {
                        frames.push(Frame::Children(expression, index + 1));
                        if let Some(action) = action {
                            frames.push(action);
                        }
                        if let Some(child) = enter {
                            frames.push(Frame::Enter(child));
                        }
                    }
                }
                Frame::Finish(expression) => self.collect_owned_temporary(expression)?,
                Frame::AddBinding(binding) => {
                    if binding.ownership == OwnershipMode::Own && self.needs_drop(&binding.ty)? {
                        self.add_slot(
                            CleanupStorageOrigin::Binding {
                                value: self.clone_owned(&binding.id)?,
                            },
                            self.clone_owned(&binding.ty)?,
                        )?;
                    }
                }
                Frame::AddPatternBindings(pattern) => {
                    self.collect_pattern_bindings(pattern)?;
                }
                Frame::AddUpdateBase(base) => {
                    // A place expression normally needs no temporary. Record
                    // update deliberately materializes an owned base epoch.
                    if matches!(base.kind, ResolvedExprKind::Place(_))
                        && base.ownership == OwnershipMode::Own
                        && self.needs_drop(&base.ty)?
                    {
                        self.add_slot(
                            CleanupStorageOrigin::Temporary {
                                expression: self.clone_owned(&base.id)?,
                            },
                            self.clone_owned(&base.ty)?,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    fn collect_pattern_bindings(
        &mut self,
        pattern: &crate::hir::ResolvedMatchPattern,
    ) -> Result<(), Diagnostic> {
        use crate::hir::{ResolvedMatchPattern, ResolvedRecordMatchFieldPattern};

        enum Item<'a> {
            Pattern(&'a ResolvedMatchPattern),
            RecordField(&'a ResolvedRecordMatchFieldPattern),
        }
        let mut pending = vec![Item::Pattern(pattern)];
        while let Some(item) = pending.pop() {
            self.charge(1)?;
            match item {
                Item::Pattern(ResolvedMatchPattern::Binding(binding)) => {
                    if binding.ownership == OwnershipMode::Own && self.needs_drop(&binding.ty)? {
                        self.add_slot(
                            CleanupStorageOrigin::Binding {
                                value: self.clone_owned(&binding.id)?,
                            },
                            self.clone_owned(&binding.ty)?,
                        )?;
                    }
                }
                Item::Pattern(ResolvedMatchPattern::Record { record, fields, .. }) => {
                    let declared = self
                        .program
                        .declarations()
                        .record_fields(record)
                        .ok_or_else(|| cleanup_error("record pattern has no field inventory"))?;
                    for declaration in declared.iter().rev() {
                        let field = fields
                            .iter()
                            .find(|field| field.field == declaration.id)
                            .ok_or_else(|| {
                                cleanup_error("record pattern field inventory is incomplete")
                            })?;
                        support::reserve(&mut pending, 1)?;
                        pending.push(Item::RecordField(&field.pattern));
                    }
                }
                Item::Pattern(ResolvedMatchPattern::Variant { fields, .. }) => {
                    for field in fields {
                        self.charge(1)?;
                        if field.binding.ownership == OwnershipMode::Own
                            && self.needs_drop(&field.binding.ty)?
                        {
                            self.add_slot(
                                CleanupStorageOrigin::Binding {
                                    value: self.clone_owned(&field.binding.id)?,
                                },
                                self.clone_owned(&field.binding.ty)?,
                            )?;
                        }
                    }
                }
                Item::Pattern(
                    ResolvedMatchPattern::Wildcard
                    | ResolvedMatchPattern::Literal(_)
                    | ResolvedMatchPattern::Or(_),
                ) => {}
                Item::RecordField(ResolvedRecordMatchFieldPattern::Binding(binding)) => {
                    if binding.ownership == OwnershipMode::Own && self.needs_drop(&binding.ty)? {
                        self.add_slot(
                            CleanupStorageOrigin::Binding {
                                value: self.clone_owned(&binding.id)?,
                            },
                            self.clone_owned(&binding.ty)?,
                        )?;
                    }
                }
                Item::RecordField(ResolvedRecordMatchFieldPattern::Record {
                    record,
                    fields,
                    ..
                }) => {
                    let declared = self
                        .program
                        .declarations()
                        .record_fields(record)
                        .ok_or_else(|| {
                            cleanup_error("nested record pattern has no field inventory")
                        })?;
                    for declaration in declared.iter().rev() {
                        let field = fields
                            .iter()
                            .find(|field| field.field == declaration.id)
                            .ok_or_else(|| {
                                cleanup_error("nested record pattern field inventory is incomplete")
                            })?;
                        support::reserve(&mut pending, 1)?;
                        pending.push(Item::RecordField(&field.pattern));
                    }
                }
                Item::RecordField(ResolvedRecordMatchFieldPattern::Wildcard) => {}
            }
        }
        Ok(())
    }

    fn collect_owned_temporary(&mut self, expression: &ResolvedExpr) -> Result<(), Diagnostic> {
        if expression.ownership == OwnershipMode::Own
            && self.needs_drop(&expression.ty)?
            && (expression.ty == ResolvedType::String
                || !matches!(expression.kind, ResolvedExprKind::Place(_)))
        {
            self.add_slot(
                CleanupStorageOrigin::Temporary {
                    expression: self.clone_owned(&expression.id)?,
                },
                self.clone_owned(&expression.ty)?,
            )?;
        }
        Ok(())
    }
}
