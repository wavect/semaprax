//! Record Invariants v1 as every workspace validator expects it.
//!
//! HIR resolution gives a record with `requires` clauses the function
//! `Name#invariant` and, when the record is Copy, `Name#check`, and routes each
//! production through the check. This module derives the same facts again from
//! the authored record declaration. It never calls the lowering, and it never
//! reads the graph to learn what to expect: a missing, additional, renamed or
//! altered function, an unchecked production, or a check around anything else
//! is refused.
use std::collections::{BTreeMap, BTreeSet};

use super::{
    graph_error, reserve_builder_structure, LinkFact, GRAPH_ACCOUNTED_RESOLVED_FUNCTION_BYTES,
};
use crate::ast::{
    Expr, ExprKind, FieldDeclaration, MatchPattern, ModuleUseKind, Program, Statement, Type,
    TypeDeclaration, TypeDeclarationKind,
};
use crate::diagnostic::Diagnostic;
use crate::hir::{
    self, OwnershipMode, PlaceProjection, ResolvedExpr, ResolvedExprKind, ResolvedFunction,
    ResolvedStatement, ResolvedType,
};

type Result<T> = std::result::Result<T, Vec<Diagnostic>>;

const INVARIANT: &str = "#invariant";
const CHECK: &str = "#check";

fn refused(record: &str) -> Vec<Diagnostic> {
    vec![graph_error(
        "SPX-G173",
        format!("invariant functions of record `{record}` disagree with its declaration"),
    )]
}

fn unchecked(record: &str) -> Vec<Diagnostic> {
    vec![graph_error(
        "SPX-G173",
        format!("a production of record `{record}` disagrees with its invariant check"),
    )]
}

/// One authored record that declares invariants.
pub(super) struct Derived<'a> {
    pub(super) record: &'a TypeDeclaration,
    fields: &'a [FieldDeclaration],
}

pub(super) fn derive(program: &Program) -> impl Iterator<Item = Derived<'_>> {
    program
        .types
        .iter()
        .filter_map(|record| match &record.kind {
            TypeDeclarationKind::Record { fields } if !record.invariants().is_empty() => {
                Some(Derived { record, fields })
            }
            _ => None,
        })
}

impl Derived<'_> {
    pub(super) fn invariant_id(&self) -> String {
        crate::bounded_output::budgeted_format(format_args!("{}{INVARIANT}", self.record.stable_id))
    }

    fn check_id(&self) -> String {
        crate::bounded_output::budgeted_format(format_args!("{}{CHECK}", self.record.stable_id))
    }

    /// Source admission refuses every owned field except a direct `string`, and
    /// only a Copy record gets a production check.
    fn checked(&self) -> bool {
        self.fields.iter().all(|field| field.ty != Type::String)
    }

    /// The identities of the functions this declaration must have.
    pub(super) fn function_ids(&self) -> Vec<String> {
        let mut ids = vec![self.invariant_id()];
        if self.checked() {
            ids.push(self.check_id());
        }
        ids
    }
}

/// Compare every synthesized function of `resolved` with the declarations, and
/// prove that every production goes through its check.
pub(super) fn verify(program: &Program, resolved: &hir::ResolvedProgram) -> Result<Sites> {
    let mut expected = 0usize;
    for derived in derive(program) {
        let fail = || refused(&derived.record.stable_id);
        let find = |id: &str| {
            let mut found = resolved
                .functions
                .iter()
                .filter(|function| function.id.as_str() == id);
            match (found.next(), found.next()) {
                (Some(function), None) => Ok(function),
                _ => Err(fail()),
            }
        };
        let source = Source {
            program,
            derived: &derived,
        };
        if !source.invariant(find(&derived.invariant_id())?) {
            return Err(fail());
        }
        expected += 1;
        if derived.checked() {
            if !source.check(find(&derived.check_id())?) {
                return Err(fail());
            }
            expected += 1;
        }
    }
    let synthesized = |function: &&ResolvedFunction| {
        hir::record_invariants::is_synthesized(&function.name)
            || resolved
                .declarations
                .declaration(&function.id)
                .is_some_and(|item| item.identity_origin == hir::IdentityOrigin::CompilerOwned)
    };
    let mut actual = resolved.functions.iter().filter(synthesized);
    if actual.clone().count() != expected {
        let id = actual
            .next()
            .map_or("", |function| function.id.as_str())
            .to_owned();
        return Err(refused(&id));
    }
    Sites::of(program, resolved)
}

/// The functions with the authored clauses, without the production checks.
pub(super) fn clauses(facts: Vec<LinkFact>) -> Vec<ResolvedFunction> {
    let functions = facts.into_iter().filter_map(|fact| match fact {
        LinkFact::Invariant(function) if function.name.ends_with(INVARIANT) => Some(*function),
        _ => None,
    });
    functions.collect()
}

/// Copy the already compared functions into the retained module. Linking needs
/// them: every production in a retained body calls its check.
pub(super) fn retain(program: &Program, functions: &[ResolvedFunction]) -> Result<Vec<LinkFact>> {
    let mut retained = Vec::new();
    for derived in derive(program) {
        for id in derived.function_ids() {
            let function = functions
                .iter()
                .find(|function| function.id.as_str() == id)
                .ok_or_else(|| refused(&derived.record.stable_id))?;
            reserve_builder_structure(GRAPH_ACCOUNTED_RESOLVED_FUNCTION_BYTES)?;
            reserve_builder_structure(super::retained_function_loan_bytes(function)?)?;
            retained.push(LinkFact::Invariant(Box::new(function.clone())));
        }
    }
    Ok(retained)
}

/// The authored record that owns a retained `Name#invariant` function.
pub(super) fn invariant_owner(function: &ResolvedFunction) -> Option<&str> {
    function.id.as_str().strip_suffix(INVARIANT)
}

/// An authored type name of the module `program`, by identity.
fn type_id<'a>(program: &'a Program, name: &str) -> Option<&'a str> {
    let local = program.types.iter().find(|item| item.name == name);
    local.map(|item| item.stable_id.as_str()).or_else(|| {
        let mut imports = program.module_uses.iter();
        imports
            .find(|item| item.kind == ModuleUseKind::Type && item.alias == name)
            .map(|item| item.persistent_id.as_str())
    })
}

/// Whether `resolved` is the type that `source` names in the module `program`.
pub(super) fn same_type(program: &Program, source: &Type, resolved: &ResolvedType) -> bool {
    match (source, resolved) {
        (Type::I64, ResolvedType::I64)
        | (Type::I32, ResolvedType::I32)
        | (Type::Char, ResolvedType::Char)
        | (Type::U8, ResolvedType::U8)
        | (Type::Usize, ResolvedType::Usize)
        | (Type::F32, ResolvedType::F32)
        | (Type::F64, ResolvedType::F64)
        | (Type::Bool, ResolvedType::Bool)
        | (Type::String, ResolvedType::String)
        | (Type::Bytes, ResolvedType::Bytes)
        | (Type::Str, ResolvedType::Str)
        | (Type::SliceU8, ResolvedType::SliceU8)
        | (Type::StringMap, ResolvedType::StringMap)
        | (Type::OnceFunction, ResolvedType::OnceFunction)
        | (Type::OnceFunctionI64, ResolvedType::OnceFunctionI64)
        | (Type::OnceFunctionI64Pair, ResolvedType::OnceFunctionI64Pair)
        | (Type::MutFunctionI64, ResolvedType::MutFunctionI64) => true,
        (Type::ArrayU8(source), ResolvedType::ArrayU8(resolved)) => source == resolved,
        (
            Type::Named { name, arguments },
            ResolvedType::Nominal {
                declaration,
                arguments: resolved,
            },
        ) => {
            let declared = |item: &TypeDeclaration| item.stable_id == declaration.as_str();
            type_id(program, name).map_or_else(
                || !program.types.iter().any(declared),
                |id| id == declaration.as_str(),
            ) && arguments.len() == resolved.len()
                && arguments
                    .iter()
                    .zip(resolved)
                    .all(|(source, resolved)| same_type(program, source, resolved))
        }
        (
            Type::Function { parameters, result },
            ResolvedType::Function {
                parameters: resolved,
                result: resolved_result,
            },
        ) => {
            parameters.len() == resolved.len()
                && parameters
                    .iter()
                    .zip(resolved)
                    .all(|(source, resolved)| same_type(program, source, resolved))
                && same_type(program, result, resolved_result)
        }
        _ => false,
    }
}

struct Source<'a> {
    program: &'a Program,
    derived: &'a Derived<'a>,
}

impl Source<'_> {
    fn invariant(&self, function: &ResolvedFunction) -> bool {
        let clauses = self.derived.record.invariants();
        named(function, &self.derived.record.name, INVARIANT)
            && function.return_type == ResolvedType::Bool
            && matches!(function.body.kind, ResolvedExprKind::Bool(true))
            && function.params.len() == self.derived.fields.len()
            && function
                .params
                .iter()
                .zip(self.derived.fields)
                .all(|(param, field)| {
                    param.name == field.name
                        && (field.ty == Type::String || param.ownership == OwnershipMode::Value)
                        && self.ty(&field.ty, &param.ty)
                })
            && function.requires.len() == clauses.len()
            && function
                .requires
                .iter()
                .zip(clauses)
                .all(|(resolved, clause)| self.clause(function, clause, resolved))
    }

    fn check(&self, function: &ResolvedFunction) -> bool {
        let is_record = |ty: &ResolvedType| {
            matches!(ty, ResolvedType::Nominal { declaration, arguments }
                if declaration.as_str() == self.derived.record.stable_id && arguments.is_empty())
        };
        let ([param], [requires]) = (function.params.as_slice(), function.requires.as_slice())
        else {
            return false;
        };
        let ResolvedExprKind::Call { callee, args, .. } = &requires.kind else {
            return false;
        };
        named(function, &self.derived.record.name, CHECK)
            && param.name == "value"
            && param.ownership == OwnershipMode::Value
            && is_record(&param.ty)
            && is_record(&function.return_type)
            && is_place(&function.body, &param.id, None)
            && callee.as_str() == self.derived.invariant_id()
            && args.len() == self.derived.fields.len()
            && args
                .iter()
                .zip(self.derived.fields)
                .all(|(argument, field)| is_place(argument, &param.id, Some(&field.stable_id)))
    }

    fn type_id(&self, name: &str) -> Option<&str> {
        type_id(self.program, name)
    }

    fn function_id(&self, name: &str) -> Option<&str> {
        self.program
            .functions
            .iter()
            .find(|item| item.name == name)
            .map(|item| item.stable_id.as_str())
            .or_else(|| self.import(ModuleUseKind::Function, name))
    }

    fn import(&self, kind: ModuleUseKind, alias: &str) -> Option<&str> {
        self.program
            .module_uses
            .iter()
            .find(|item| item.kind == kind && item.alias == alias)
            .map(|item| item.persistent_id.as_str())
    }

    fn ty(&self, source: &Type, resolved: &ResolvedType) -> bool {
        same_type(self.program, source, resolved)
    }

    /// A bare name in a clause: a field is exactly its own parameter. A name
    /// bound inside the clause may shadow a field, but it is no parameter.
    fn name(&self, function: &ResolvedFunction, name: &str, root: &hir::ValueId) -> bool {
        match function.params.iter().position(|param| &param.id == root) {
            Some(index) => self.derived.fields[index].name == name,
            None => true,
        }
    }

    fn field(&self, id: &hir::DeclarationId, name: &str) -> bool {
        self.program
            .types
            .iter()
            .flat_map(|item| match &item.kind {
                TypeDeclarationKind::Record { fields }
                | TypeDeclarationKind::Class { fields, .. } => fields.as_slice(),
                _ => &[],
            })
            .find(|field| field.stable_id == id.as_str())
            .is_none_or(|field| field.name == name)
    }

    fn place(
        &self,
        function: &ResolvedFunction,
        clause: &Expr,
        root: &hir::ValueId,
        projections: &[PlaceProjection],
    ) -> bool {
        match (&clause.kind, projections.split_last()) {
            (ExprKind::Var(name), None) => self.name(function, name, root),
            (ExprKind::Project { base, field, .. }, Some((PlaceProjection::Field(id), rest))) => {
                self.field(id, field) && self.place(function, base, root, rest)
            }
            _ => false,
        }
    }

    fn case(&self, id: &hir::DeclarationId, name: &str) -> bool {
        self.program
            .types
            .iter()
            .flat_map(|item| match &item.kind {
                TypeDeclarationKind::Variant { cases } => cases.as_slice(),
                _ => &[],
            })
            .find(|case| case.stable_id == id.as_str())
            .is_none_or(|case| case.name == name)
    }

    fn pattern(&self, source: &MatchPattern, resolved: &hir::ResolvedMatchPattern) -> bool {
        use hir::ResolvedMatchPattern as R;
        use MatchPattern as S;
        match (source, resolved) {
            (S::Variant { case_name, .. }, R::Variant { case, .. }) => self.case(case, case_name),
            (S::Literal { value, .. }, R::Literal(resolved)) => {
                &hir::PatternValue::from_ast(*value) == resolved
            }
            (S::Or { alternatives, .. }, R::Or(resolved)) => {
                alternatives.len() == resolved.len()
                    && alternatives
                        .iter()
                        .zip(resolved)
                        .all(|(source, resolved)| self.pattern(source, resolved))
            }
            (S::Record { .. }, R::Record { .. })
            | (S::Wildcard { .. }, R::Wildcard)
            | (S::Binding { .. }, R::Binding(_)) => true,
            _ => false,
        }
    }

    fn children(
        &self,
        function: &ResolvedFunction,
        source: &Expr,
        resolved: &ResolvedExpr,
    ) -> bool {
        (0..)
            .map(|index| {
                (
                    source.child(index),
                    hir::lexical_exit::child(resolved, index),
                )
            })
            .take_while(|pair| !matches!(pair, (None, None)))
            .all(|pair| {
                matches!(pair, (Some(source), Some(resolved))
                    if self.clause(function, source, resolved))
            })
    }

    /// Whether one resolved clause still states the authored one, node by node.
    /// A block with statements other than `let` keeps only its authored span.
    fn clause(&self, function: &ResolvedFunction, source: &Expr, resolved: &ResolvedExpr) -> bool {
        use ExprKind as S;
        use ResolvedExprKind as R;
        // A production inside a clause is checked like any other one.
        let resolved = match (&source.kind, &resolved.kind) {
            (S::ConstructRecord { .. } | S::UpdateRecord { .. }, R::Call { callee, args, .. })
                if callee.as_str().ends_with(CHECK) && args.len() == 1 =>
            {
                &args[0]
            }
            (_, R::Upcast { source }) => source,
            _ => crate::recursive_variants::authored(resolved),
        };
        let all = |source: &[Expr], resolved: &[ResolvedExpr]| {
            source.len() == resolved.len()
                && source
                    .iter()
                    .zip(resolved)
                    .all(|(source, resolved)| self.clause(function, source, resolved))
        };
        match (&source.kind, &resolved.kind) {
            (S::Bool(source), R::Bool(resolved)) => source == resolved,
            (S::Int(source), R::Int(resolved)) => source == resolved,
            (S::Int32(source), R::Int32(resolved)) => source == resolved,
            (S::Char(source), R::Char(resolved)) => source == resolved,
            (S::Uint8(source), R::Uint8(resolved)) => source == resolved,
            (S::Usize(source), R::Usize(resolved)) => source == resolved,
            (S::Float32(source), R::Float32(resolved)) => source == resolved,
            (S::Float64(source), R::Float64(resolved)) => source == resolved,
            (S::String(source), R::String(resolved)) => source.as_str() == resolved.as_str(),
            (S::Var(_) | S::Project { .. }, R::Place(place) | R::BorrowPlace { place, .. }) => {
                self.place(function, source, &place.root, &place.projections)
            }
            (
                S::Project { base, field, .. },
                R::Project {
                    base: resolved,
                    field: id,
                },
            ) => self.field(id, field) && self.clause(function, base, resolved),
            (
                S::Unary { op, value },
                R::Unary {
                    op: resolved_op,
                    value: resolved,
                },
            ) => op == resolved_op && self.clause(function, value, resolved),
            (
                S::Binary { op, left, right },
                R::Binary {
                    op: resolved_op,
                    left: resolved_left,
                    right: resolved_right,
                },
            ) => {
                op == resolved_op
                    && self.clause(function, left, resolved_left)
                    && self.clause(function, right, resolved_right)
            }
            (
                S::If {
                    condition,
                    then_branch,
                    else_branch,
                },
                R::If {
                    condition: resolved_condition,
                    then_branch: resolved_then,
                    else_branch: resolved_else,
                },
            ) => {
                self.clause(function, condition, resolved_condition)
                    && self.clause(function, then_branch, resolved_then)
                    && self.clause(function, else_branch, resolved_else)
            }
            (
                S::Call { name, args, .. },
                R::Call {
                    callee,
                    args: resolved,
                    ..
                },
            ) => match self.function_id(name) {
                Some(id) => id == callee.as_str() && all(args, resolved),
                // A builtin may be fused with an argument, but it never
                // becomes a function of this module.
                None => {
                    self.program
                        .functions
                        .iter()
                        .all(|item| item.stable_id != callee.as_str())
                        && (args.len() != resolved.len() || all(args, resolved))
                }
            },
            (S::Call { name, .. }, R::ByteRange { .. } | R::LiteralFormat { .. }) => {
                self.function_id(name).is_none() && source.span == resolved.span
            }
            (S::Call { name, args, .. }, R::BorrowPlace { place, .. }) => {
                self.function_id(name).is_none()
                    && args.first().is_some_and(|argument| {
                        self.place(function, argument, &place.root, &place.projections)
                    })
            }
            (S::String(source), R::BorrowedUtf8Literal(resolved))
            | (S::BorrowedUtf8Literal(source), R::BorrowedUtf8Literal(resolved)) => {
                source.as_str() == resolved.as_str()
            }
            (S::ArrayU8(source), R::ArrayU8(resolved)) => source == resolved,
            (
                S::RepeatArrayU8 { value, count },
                R::RepeatArrayU8 {
                    value: resolved_value,
                    count: resolved_count,
                },
            ) => value == resolved_value && count == resolved_count,
            (S::Match { arms, .. }, R::Match { arms: other, .. }) => {
                arms.len() == other.len()
                    && arms.iter().zip(other).all(|(arm, other)| {
                        arm.guard.is_some() == other.guard.is_some()
                            && self.pattern(&arm.pattern, &other.pattern)
                    })
                    && self.children(function, source, resolved)
            }
            (S::ConstructVariant { case_name, .. }, R::ConstructVariant { case, .. }) => {
                self.case(case, case_name) && self.children(function, source, resolved)
            }
            (S::ConstructRecord { type_name, .. }, R::ConstructRecord { record, .. }) => {
                self.type_id(type_name)
                    .is_none_or(|id| id == record.as_str())
                    && self.children(function, source, resolved)
            }
            (S::MethodCall { .. }, R::Call { .. })
            | (S::UpdateRecord { .. }, R::UpdateRecord { .. }) => {
                self.children(function, source, resolved)
            }
            // A loop lowers to other statements, so only `let` is compared.
            (S::Block { statements, .. }, R::Block { .. }) => {
                source.span == resolved.span
                    && (statements
                        .iter()
                        .any(|statement| !matches!(statement, Statement::Let { .. }))
                        || self.children(function, source, resolved))
            }
            _ => false,
        }
    }
}

fn named(function: &ResolvedFunction, record: &str, suffix: &str) -> bool {
    function.name.strip_suffix(suffix) == Some(record)
        && function.effects.is_empty()
        && function.yields.is_none()
        && function.ensures.is_empty()
}

/// `root`, or `root.<field>`.
fn is_place(expression: &ResolvedExpr, root: &hir::ValueId, field: Option<&str>) -> bool {
    let ResolvedExprKind::Place(place) = &expression.kind else {
        return false;
    };
    &place.root == root
        && match (place.projections.as_slice(), field) {
            ([], None) => true,
            ([PlaceProjection::Field(id)], Some(field)) => id.as_str() == field,
            _ => false,
        }
}

/// The checks around productions in resolved bodies.
///
/// `Name { .. }` resolves as `Name#check(Name { .. })`, and `t.f = v;` as
/// `t.f = { let #value = v; let #record = Name#check(..); #value };`. The
/// authored children therefore sit one step deeper than in the source.
/// The value of a node field of a recursive variant sits below its node call.
/// Collecting proves that every production of a checked record has exactly this
/// shape, and `authored` then maps an identity back to its source path.
#[derive(Default)]
pub(super) struct Sites {
    /// Resolved path prefixes per identity owner, with the length of the added
    /// last step.
    shifts: BTreeMap<String, Vec<(String, usize)>>,
    wrappers: BTreeSet<String>,
}

impl Sites {
    pub(super) fn of(program: &Program, resolved: &hir::ResolvedProgram) -> Result<Self> {
        let mut sites = Self::default();
        let instances = resolved.function_instances.iter();
        for function in resolved
            .functions
            .iter()
            .chain(instances.map(|instance| &instance.function))
        {
            sites.function(program, function)?;
        }
        for template in &resolved.function_templates {
            sites.template(program, template)?;
        }
        Ok(sites)
    }

    pub(super) fn function(
        &mut self,
        program: &Program,
        function: &ResolvedFunction,
    ) -> Result<()> {
        self.collect(
            program,
            [&function.body]
                .into_iter()
                .chain(&function.requires)
                .chain(&function.ensures),
            true,
        )
    }

    /// An uninstantiated generic body may keep an unchecked update. It never
    /// executes, and each instance is collected as a function.
    pub(super) fn template(
        &mut self,
        program: &Program,
        template: &hir::ResolvedFunctionTemplate,
    ) -> Result<()> {
        self.collect(
            program,
            [&template.body]
                .into_iter()
                .chain(&template.requires)
                .chain(&template.ensures),
            false,
        )
    }

    fn collect<'a>(
        &mut self,
        program: &Program,
        roots: impl Iterator<Item = &'a ResolvedExpr>,
        executable: bool,
    ) -> Result<()> {
        let checked = derive(program)
            .filter(Derived::checked)
            .map(|derived| (derived.record.stable_id.as_str(), derived.fields))
            .collect::<BTreeMap<_, _>>();
        let types_nodes = program
            .types
            .iter()
            .any(|item| matches!(item.kind, TypeDeclarationKind::Variant { .. }))
            || program
                .module_uses
                .iter()
                .any(|item| item.kind == ModuleUseKind::Type);
        if checked.is_empty()
            && !types_nodes
            && program.types.iter().all(|item| item.extends.is_none())
        {
            return Ok(());
        }
        let mut pending = roots.map(|root| (root, false)).collect::<Vec<_>>();
        while let Some((expression, wrapped)) = pending.pop() {
            match &expression.kind {
                ResolvedExprKind::ConstructRecord { record, .. }
                | ResolvedExprKind::UpdateRecord { record, .. }
                    if executable && !wrapped && checked.contains_key(record.as_str()) =>
                {
                    return Err(unchecked(record.as_str()));
                }
                ResolvedExprKind::Call { callee, args, .. } => {
                    if let Some(owner) = callee
                        .as_str()
                        .strip_suffix(CHECK)
                        .filter(|owner| checked.contains_key(owner))
                    {
                        let production = args.first().filter(|production| {
                            args.len() == 1
                                && matches!(&production.kind,
                                    ResolvedExprKind::ConstructRecord { record, .. }
                                    | ResolvedExprKind::UpdateRecord { record, .. }
                                        if record.as_str() == owner)
                        });
                        let production = production.ok_or_else(|| unchecked(owner))?;
                        self.shift(expression, ".arg.0")?;
                        pending.push((production, true));
                        continue;
                    }
                    if crate::recursive_variants::node_value(expression).is_some()
                        || crate::recursive_variants::text_value(expression).is_some()
                    {
                        self.shift(expression, ".arg.0")?;
                    }
                }
                // The source has the consumed descendant where HIR has the upcast.
                ResolvedExprKind::Upcast { .. } => self.shift(expression, ".source")?,
                ResolvedExprKind::Block { statements, .. }
                | ResolvedExprKind::VecConstructor { statements, .. } => {
                    for statement in statements {
                        let ResolvedStatement::Assign {
                            binding,
                            field: Some(field),
                            value,
                            ..
                        } = statement
                        else {
                            continue;
                        };
                        let ResolvedType::Nominal { declaration, .. } = &binding.ty else {
                            continue;
                        };
                        let Some(fields) = checked.get(declaration.as_str()) else {
                            continue;
                        };
                        if assignment(declaration, fields, binding, field, value) {
                            self.shift(value, ".s0.value")?;
                        } else if executable {
                            return Err(unchecked(declaration.as_str()));
                        }
                    }
                }
                _ => {}
            }
            let mut index = 0;
            while let Some(child) = hir::lexical_exit::child(expression, index) {
                pending.push((child, false));
                index += 1;
            }
        }
        Ok(())
    }

    fn shift(&mut self, wrapper: &ResolvedExpr, step: &str) -> Result<()> {
        let id = wrapper.id.as_str();
        let (owner, path) = split_identity(id).ok_or_else(|| unchecked(id))?;
        reserve_builder_structure(id.len().saturating_mul(2).saturating_add(step.len()))?;
        self.shifts
            .entry(owner.to_owned())
            .or_default()
            .push((format!("{path}{step}"), step.len()));
        self.wrappers.insert(id.to_owned());
        Ok(())
    }

    /// Whether the source has no expression of its own at this identity.
    pub(super) fn is_wrapper(&self, identity: &str) -> bool {
        self.wrappers.contains(identity)
    }

    /// The source identity of a resolved expression, when a check moved it.
    pub(super) fn authored(&self, identity: &str) -> Option<String> {
        if self.shifts.is_empty() {
            return None;
        }
        let (owner, path) = split_identity(identity)?;
        let path = self.path(owner, path)?;
        Some(format!("{owner}{}:{path}", path.len()))
    }

    /// `authored`, or the unchanged identity.
    pub(super) fn source<'a>(&self, identity: &'a str) -> std::borrow::Cow<'a, str> {
        self.authored(identity).map_or(
            std::borrow::Cow::Borrowed(identity),
            std::borrow::Cow::Owned,
        )
    }

    /// The source path of a resolved expression path in function `owner`.
    pub(super) fn authored_path(&self, owner: &str, path: &str) -> Option<String> {
        if self.shifts.is_empty() {
            return None;
        }
        let root = hir::ExpressionId::monomorphic_text(owner, "");
        self.path(split_identity(&root)?.0, path)
    }

    fn path(&self, owner: &str, path: &str) -> Option<String> {
        let mut cuts = self
            .shifts
            .get(owner)?
            .iter()
            .filter(|(prefix, _)| {
                path.strip_prefix(prefix.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
            })
            .map(|(prefix, added)| (prefix.len() - added, prefix.len()))
            .collect::<Vec<_>>();
        if cuts.is_empty() {
            return None;
        }
        cuts.sort_unstable();
        cuts.dedup();
        let mut authored = String::with_capacity(path.len());
        let mut start = 0;
        for (from, to) in cuts {
            authored.push_str(&path[start..from]);
            start = to;
        }
        authored.push_str(&path[start..]);
        Some(authored)
    }
}

/// `{ let #value = v; let #record = Name#check(Name { .., f: #value }); #value }`
fn assignment(
    record: &hir::DeclarationId,
    fields: &[FieldDeclaration],
    target: &hir::ResolvedBinding,
    assigned: &hir::DeclarationId,
    value: &ResolvedExpr,
) -> bool {
    let ResolvedExprKind::Block { statements, tail } = &value.kind else {
        return false;
    };
    let [ResolvedStatement::Let {
        binding: assigned_value,
        ..
    }, ResolvedStatement::Let {
        binding: produced,
        value: check,
        ..
    }] = statements.as_slice()
    else {
        return false;
    };
    let ResolvedExprKind::Call { callee, args, .. } = &check.kind else {
        return false;
    };
    let [ResolvedExpr {
        kind:
            ResolvedExprKind::ConstructRecord {
                record: constructed,
                fields: initializers,
            },
        ..
    }] = args.as_slice()
    else {
        return false;
    };
    assigned_value.name == "#value"
        && produced.name == "#record"
        && is_place(tail, &assigned_value.id, None)
        && callee.as_str().strip_suffix(CHECK) == Some(record.as_str())
        && constructed == record
        && initializers.len() == fields.len()
        && fields.iter().all(|field| {
            initializers
                .iter()
                .find(|item| item.field.as_str() == field.stable_id)
                .is_some_and(|item| {
                    if &item.field == assigned {
                        is_place(&item.value, &assigned_value.id, None)
                    } else {
                        is_place(&item.value, &target.id, Some(&field.stable_id))
                    }
                })
        })
}

/// Split `<scope>:<length>:<owner>:expression:<length>:<path>` before the path
/// length.
fn split_identity(identity: &str) -> Option<(&str, &str)> {
    let (_, rest) = identity.split_once(':')?;
    let (length, rest) = rest.split_once(':')?;
    let rest = rest
        .get(length.parse::<usize>().ok()?..)?
        .strip_prefix(":expression:")?;
    let (length, path) = rest.split_once(':')?;
    if length.parse::<usize>().ok()? != path.len() {
        return None;
    }
    Some((identity.get(..identity.len() - rest.len())?, path))
}

#[cfg(test)]
mod tests;
