//! Record Invariants v1: routing every record production through its check.
//!
//! A record declared with `requires` clauses gets synthesized functions, both
//! ordinary source functions:
//!
//! ```text
//! fn Name#invariant(field: T, ...) -> bool
//!     requires <each clause, over the fields by bare name>
//! { true }
//! fn Name#check(value: Name) -> Name
//!     requires Name#invariant(value.field, ...)
//! { value }
//! ```
//!
//! Every place that produces a new value of such a record then calls the
//! check on that value: a record literal `Name { ... }` becomes
//! `Name#check(Name { ... })`, an update `base with { ... }` becomes
//! `Name#check(base with { ... })`, and a field assignment `t.f = v;` becomes
//! `t.f = { let #value = v; let #record = Name { f: #value, g: t.g, ... };
//! #value };`, whose literal is checked like any other. A violated clause is
//! therefore the ordinary contract failure of a failing precondition, with
//! its status, label, and cleanup exactly as for any other call, on every
//! backend that executes the program. Evaluation order is unchanged: literal
//! and update fields still evaluate in authored order, and the assigned value
//! evaluates before any field of the record is read.
//!
//! Only Copy records are routed through `Name#check`: a record holding an
//! owned `string` remains outside the executable record layout when it carries
//! invariants, so its clauses are carried by `Name#invariant` alone,
//! where the graph and every later lowering see them.
//!
//! The rewrite runs on a clone of the verified program after one resolution
//! of the original has supplied the record type of every update and field
//! assignment, keyed by source span. `#` cannot appear in a source
//! identifier, so the synthesized names never collide with user names. A
//! program without invariants is never cloned.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    Expr, ExprKind, FieldDeclaration, FieldInitializer, Function, Param, ParamMode, Program, Span,
    Statement, Type, TypeDeclarationKind,
};

use super::expr_nodes::{ResolvedExprKind, ResolvedStatement};
use super::nodes::{ResolvedProgram, ResolvedType};

/// The locals of a rewritten field assignment: the assigned value, and the
/// record it would produce, checked before the field is written.
const ASSIGNED: &str = "#value";
const RECORD: &str = "#record";

/// A clone of `program` whose record productions call their invariant
/// checks, or `None` when no record declares an invariant.
pub(super) fn desugar(program: &Program, resolved: &ResolvedProgram) -> Option<Program> {
    desugar_with_identity(program, resolved, |declaration| {
        super::DeclarationIndex::reuse_or_unfunded(
            Some(&resolved.declarations),
            &declaration.stable_id,
        )
    })
}

fn desugar_with_identity(
    program: &Program,
    resolved: &ResolvedProgram,
    identity: impl Fn(&crate::ast::TypeDeclaration) -> super::DeclarationId,
) -> Option<Program> {
    let declared = program
        .types
        .iter()
        .filter(|declaration| !declaration.invariants().is_empty())
        .filter_map(|declaration| match &declaration.kind {
            TypeDeclarationKind::Record { fields } => Some((declaration, fields.as_slice())),
            _ => None,
        })
        .collect::<Vec<_>>();
    if declared.is_empty() {
        return None;
    }
    let checked = declared
        .iter()
        .filter(|(declaration, _)| {
            let ty = ResolvedType::Nominal {
                declaration: identity(declaration),
                arguments: Vec::new(),
            };
            resolved
                .declarations
                .type_facts(&ty)
                .is_some_and(|facts| facts.copy)
                || owned_checkable(declaration)
        })
        .map(|(declaration, fields)| {
            (
                declaration.stable_id.as_str(),
                (declaration.name.clone(), *fields),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let sites = Sites::collect(resolved, &checked);
    let mut rewritten = program.clone();
    for (declaration, fields) in &declared {
        rewritten
            .functions
            .push(invariant_function(declaration, fields));
    }
    let mut roots = Vec::new();
    for function in &mut rewritten.functions {
        roots.push(&mut function.body);
        roots.extend(function.requires.iter_mut());
        roots.extend(function.ensures.iter_mut());
    }
    for declaration in &mut rewritten.types {
        if let TypeDeclarationKind::Class { methods, .. } = &mut declaration.kind {
            for method in methods {
                roots.push(&mut method.body);
                roots.extend(method.requires.iter_mut());
                roots.extend(method.ensures.iter_mut());
            }
        }
    }
    let produced = rewrite(roots, &sites);
    for (declaration, fields) in declared {
        if !checked.contains_key(declaration.stable_id.as_str()) {
            continue;
        }
        // A record that owns a text is checked only where the program has a
        // value of it, so that declaring it alone adds nothing that runs.
        let check = if !owned_checkable(declaration) {
            check_function(declaration, fields)
        } else if produced.contains(&declaration.name) || sites.held.contains(&declaration.name) {
            owned_check_function(declaration, fields)
        } else {
            continue;
        };
        rewritten.functions.push(check);
    }
    Some(rewritten)
}

/// Resolve authored clauses as ordinary synthesized preconditions so their
/// update sites have the same typed inventory as function contracts.
pub(super) fn clause_program(program: &Program) -> Option<Program> {
    if !program
        .types
        .iter()
        .any(|declaration| !declaration.invariants().is_empty())
    {
        return None;
    }
    let mut augmented = program.clone();
    for declaration in &program.types {
        if !declaration.invariants().is_empty() {
            if let TypeDeclarationKind::Record { fields } = &declaration.kind {
                augmented
                    .functions
                    .push(invariant_function(declaration, fields));
                // The check is what admits a record that owns a text.
                if owned_checkable(declaration) {
                    augmented
                        .functions
                        .push(owned_check_function(declaration, fields));
                }
            }
        }
    }
    (augmented.functions.len() != program.functions.len()).then_some(augmented)
}

/// Whether `name` is a synthesized invariant function: `#` never occurs in a
/// source identifier.
pub(crate) fn is_synthesized(name: &str) -> bool {
    name.ends_with("#check") || name.ends_with("#invariant")
}

/// Whether `function` is a synthesized function of one of the linked records.
/// The scalar linker admits no other function over record values.
pub(super) fn is_linked_function(
    types: &[super::nodes::ResolvedTypeDeclaration],
    function: &super::nodes::ResolvedFunction,
) -> bool {
    use super::nodes::{OwnershipMode, ResolvedTypeDeclarationKind};
    let (id, name) = (function.id.as_str(), function.name.as_str());
    types.iter().any(|record| {
        let ResolvedTypeDeclarationKind::Record { fields } = &record.kind else {
            return false;
        };
        let suffix = id.strip_prefix(record.id.as_str());
        if suffix.is_none() || suffix != name.strip_prefix(record.name.as_str()) {
            return false;
        }
        let is_record = |ty: &ResolvedType| {
            matches!(ty, ResolvedType::Nominal { declaration, arguments }
                if declaration == &record.id && arguments.is_empty())
        };
        match suffix {
            Some("#invariant") => {
                function.return_type == ResolvedType::Bool
                    && function.params.len() == fields.len()
                    && function
                        .params
                        .iter()
                        .zip(fields.iter())
                        .all(|(param, field)| param.ty == field.ty)
            }
            Some("#check") => {
                is_record(&function.return_type)
                    && matches!(function.params.as_slice(), [param]
                        if is_record(&param.ty) && param.ownership == OwnershipMode::Value)
            }
            _ => false,
        }
    })
}

/// The synthesized check name for record `name`.
pub(crate) fn check_name(name: &str) -> String {
    format!("{name}#check")
}

fn invariant_name(name: &str) -> String {
    format!("{name}#invariant")
}

/// Every record production of a checked record. Literals name their record;
/// updates map their source span to the record's name, and field assignments
/// map theirs to the record, its declared field names, and the assigned one.
struct Sites {
    records: BTreeSet<String>,
    productions: BTreeMap<(usize, usize), String>,
    assignments: BTreeMap<(usize, usize), Assignment>,
    /// The records that an authored function takes, returns or computes.
    held: BTreeSet<String>,
}

struct Assignment {
    record: String,
    fields: Vec<String>,
    assigned: String,
}

impl Sites {
    fn collect(
        resolved: &ResolvedProgram,
        checked: &BTreeMap<&str, (String, &[FieldDeclaration])>,
    ) -> Self {
        let mut sites = Self {
            records: checked.values().map(|(name, _)| name.clone()).collect(),
            productions: BTreeMap::new(),
            assignments: BTreeMap::new(),
            held: BTreeSet::new(),
        };
        let checked_name = |ty: &ResolvedType| match ty {
            ResolvedType::Nominal {
                declaration,
                arguments,
            } if arguments.is_empty() => checked
                .get(declaration.as_str())
                .map(|(name, fields)| (name.clone(), *fields)),
            _ => None,
        };
        let mut pending = Vec::new();
        for function in resolved.functions.iter().chain(
            resolved
                .function_instances
                .iter()
                .map(|item| &item.function),
        ) {
            // Only the check of a record that owns a text is here already, and
            // its own value is not one that the program holds.
            if function.name.ends_with("#check") {
                continue;
            }
            for param in &function.params {
                sites
                    .held
                    .extend(checked_name(&param.ty).map(|(name, _)| name));
            }
            pending.push(&function.body);
            pending.extend(function.requires.iter().chain(&function.ensures));
        }
        while let Some(expression) = pending.pop() {
            let key = (expression.span.start, expression.span.end);
            if let Some((name, _)) = checked_name(&expression.ty) {
                if matches!(expression.kind, ResolvedExprKind::UpdateRecord { .. }) {
                    sites.productions.insert(key, name.clone());
                }
                sites.held.insert(name);
            }
            match &expression.kind {
                ResolvedExprKind::Block { statements, .. }
                | ResolvedExprKind::VecConstructor { statements, .. } => {
                    for statement in statements {
                        let ResolvedStatement::Assign {
                            binding,
                            field: Some(field),
                            span,
                            ..
                        } = statement
                        else {
                            continue;
                        };
                        let Some((name, fields)) = checked_name(&binding.ty) else {
                            continue;
                        };
                        if let Some(declared) = fields
                            .iter()
                            .find(|declared| declared.stable_id == field.as_str())
                        {
                            sites.assignments.insert(
                                (span.start, span.end),
                                Assignment {
                                    record: name,
                                    fields: fields.iter().map(|field| field.name.clone()).collect(),
                                    assigned: declared.name.clone(),
                                },
                            );
                        }
                    }
                }
                _ => {}
            }
            if let ResolvedExprKind::Closure { body, .. } = &expression.kind {
                pending.push(body);
            }
            super::push_resolved_expression_children_in_authored_order(expression, &mut pending);
        }
        sites
    }
}

fn expr(kind: ExprKind, span: Span) -> Expr {
    Expr { kind, span }
}

fn call(name: String, args: Vec<Expr>, span: Span) -> Expr {
    expr(
        ExprKind::Call {
            name,
            type_arguments: Vec::new(),
            args,
        },
        span,
    )
}

fn project(base: Expr, field: &str, span: Span) -> Expr {
    expr(
        ExprKind::Project {
            base: Box::new(base),
            field: field.to_owned(),
            field_span: span,
        },
        span,
    )
}

/// Rewrites every production site below `roots`, iteratively, and names the
/// records that are produced.
fn rewrite(roots: Vec<&mut Expr>, sites: &Sites) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut pending = roots;
    while let Some(expression) = pending.pop() {
        let key = (expression.span.start, expression.span.end);
        let produced = match &expression.kind {
            ExprKind::ConstructRecord {
                type_name,
                type_arguments,
                ..
            } if type_arguments.is_empty() && sites.records.contains(type_name) => {
                Some(type_name.clone())
            }
            ExprKind::UpdateRecord { .. } => sites.productions.get(&key).cloned(),
            _ => None,
        };
        {
            if let Some(name) = produced {
                names.insert(name.clone());
                let span = expression.span;
                let original = std::mem::replace(expression, expr(ExprKind::Bool(true), span));
                *expression = call(check_name(&name), vec![original], span);
                let ExprKind::Call { args, .. } = &mut expression.kind else {
                    unreachable!("the check call was just built");
                };
                push_children(&mut args[0], &mut pending);
                continue;
            }
        }
        if let ExprKind::Block { statements, .. } = &mut expression.kind {
            for statement in statements.iter_mut() {
                rewrite_assignment(statement, sites);
            }
        }
        push_children(expression, &mut pending);
    }
    names
}

/// `t.f = v;` becomes
/// `t.f = { let #value = v; let #record = Name { ..., f: #value, ... }; #value };`.
/// The literal is pushed back for rewriting, which wraps it in its check.
fn rewrite_assignment(statement: &mut Statement, sites: &Sites) {
    let Statement::Assign {
        name: binding,
        name_span,
        field: Some(_),
        value,
        span,
    } = statement
    else {
        return;
    };
    let Some(assignment) = sites.assignments.get(&(span.start, span.end)) else {
        return;
    };
    let span = value.span;
    let assigned = std::mem::replace(value, expr(ExprKind::Bool(true), span));
    let fields = assignment
        .fields
        .iter()
        .map(|field| FieldInitializer {
            name: field.clone(),
            name_span: span,
            value: if *field == assignment.assigned {
                expr(ExprKind::Var(ASSIGNED.to_owned()), span)
            } else {
                project(
                    expr(ExprKind::Var(binding.clone()), *name_span),
                    field,
                    span,
                )
            },
            span,
        })
        .collect();
    let record = expr(
        ExprKind::ConstructRecord {
            type_name: assignment.record.clone(),
            type_span: span,
            type_arguments: Vec::new(),
            fields,
        },
        span,
    );
    let local = |name: &str, value: Expr| Statement::Let {
        syntax: crate::ast::LetSyntax::Authored,
        name: name.to_owned(),
        name_span: span,
        mutable: false,
        declared: None,
        value,
        span,
    };
    *value = expr(
        ExprKind::Block {
            statements: vec![local(ASSIGNED, assigned), local(RECORD, record)],
            tail: Box::new(expr(ExprKind::Var(ASSIGNED.to_owned()), span)),
        },
        span,
    );
}

fn push_children<'e>(expression: &'e mut Expr, pending: &mut Vec<&'e mut Expr>) {
    match &mut expression.kind {
        ExprKind::Closure { body, .. } => pending.push(body),
        ExprKind::Call { args, .. } | ExprKind::SuperMethod { args, .. } => {
            pending.extend(args.iter_mut())
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            pending.push(receiver);
            pending.extend(args.iter_mut());
        }
        ExprKind::LexicalExit { value, .. } => pending.extend(value.as_deref_mut()),
        ExprKind::VecConstructor { value, .. }
        | ExprKind::Unary { value, .. }
        | ExprKind::Try { operand: value }
        | ExprKind::Project { base: value, .. }
        | ExprKind::Yield { request: value } => pending.push(value),
        ExprKind::Binary { left, right, .. } => {
            pending.push(left);
            pending.push(right);
        }
        ExprKind::Block { statements, tail } => {
            for statement in statements {
                match statement {
                    Statement::Let { value, .. } | Statement::Assign { value, .. } => {
                        pending.push(value)
                    }
                    Statement::Unsafe { body, .. } => pending.push(body),
                    Statement::While {
                        condition, body, ..
                    } => {
                        pending.push(condition);
                        pending.push(body);
                    }
                    Statement::For { values, body, .. }
                    | Statement::ForBorrow { values, body, .. }
                    | Statement::ForOwn { values, body, .. } => {
                        pending.push(values);
                        pending.push(body);
                    }
                }
            }
            pending.push(tail);
        }
        ExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            pending.push(condition);
            pending.push(then_branch);
            pending.push(else_branch);
        }
        ExprKind::ConstructRecord { fields, .. } | ExprKind::ConstructVariant { fields, .. } => {
            pending.extend(fields.iter_mut().map(|field| &mut field.value))
        }
        ExprKind::UpdateRecord { base, fields } => {
            pending.push(base);
            pending.extend(fields.iter_mut().map(|field| &mut field.value));
        }
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            pending.push(scrutinee);
            for arm in arms {
                if let Some(guard) = &mut arm.guard {
                    pending.push(guard);
                }
                pending.push(&mut arm.value);
            }
        }
        ExprKind::Int(_)
        | ExprKind::Int32(_)
        | ExprKind::Uint32(_)
        | ExprKind::Char(_)
        | ExprKind::Uint8(_)
        | ExprKind::Usize(_)
        | ExprKind::ArrayU8(_)
        | ExprKind::RepeatArrayU8 { .. }
        | ExprKind::Float32(_)
        | ExprKind::Float64(_)
        | ExprKind::Bool(_)
        | ExprKind::String(_)
        | ExprKind::BorrowedUtf8Literal(_)
        | ExprKind::Var(_) => {}
    }
}

fn synthesized(
    declaration: &crate::ast::TypeDeclaration,
    name: String,
    suffix: &str,
    params: Vec<Param>,
    return_type: Type,
    requires: Vec<Expr>,
    body: ExprKind,
) -> Function {
    Function {
        stable_id: format!("{}{suffix}", declaration.stable_id),
        explicit_id: declaration.explicit_id,
        name,
        name_span: declaration.name_span,
        type_parameters: Vec::new(),
        params,
        return_type,
        effects: Vec::new(),
        yields: None,
        follows: None,
        requires,
        ensures: Vec::new(),
        body: expr(body, declaration.span),
        span: declaration.span,
    }
}

fn invariant_function(
    declaration: &crate::ast::TypeDeclaration,
    fields: &[FieldDeclaration],
) -> Function {
    synthesized(
        declaration,
        invariant_name(&declaration.name),
        "#invariant",
        fields
            .iter()
            .map(|field| Param {
                name: field.name.clone(),
                mode: ParamMode::Value,
                ty: field.ty.clone(),
                span: field.name_span,
            })
            .collect(),
        Type::Bool,
        declaration.invariants().to_vec(),
        ExprKind::Bool(true),
    )
}

fn check_function(
    declaration: &crate::ast::TypeDeclaration,
    fields: &[FieldDeclaration],
) -> Function {
    let span = declaration.span;
    let value = || expr(ExprKind::Var("value".to_owned()), span);
    let record = Type::Named {
        name: declaration.name.clone(),
        arguments: Vec::new(),
    };
    synthesized(
        declaration,
        check_name(&declaration.name),
        "#check",
        vec![Param {
            name: "value".to_owned(),
            mode: ParamMode::Value,
            ty: record.clone(),
            span: declaration.name_span,
        }],
        record,
        vec![call(
            invariant_name(&declaration.name),
            fields
                .iter()
                .map(|field| project(value(), &field.name, field.name_span))
                .collect(),
            span,
        )],
        ExprKind::Var("value".to_owned()),
    )
}

/// Whether `declaration` is a record that owns a `string` and whose clauses can
/// be checked where one is produced: every field is a `string` or a scalar, and
/// a clause reads the scalars and `string_len` of a text, and nothing else.
pub(crate) fn owned_checkable(declaration: &crate::ast::TypeDeclaration) -> bool {
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return false;
    };
    if !declaration.type_parameters.is_empty() || declaration.invariants().is_empty() {
        return false;
    }
    let (mut texts, mut scalars) = (BTreeSet::new(), BTreeSet::new());
    for field in fields {
        match field.ty {
            Type::String => texts.insert(field.name.as_str()),
            Type::I64
            | Type::I32
            | Type::U8
            | Type::Usize
            | Type::Char
            | Type::F32
            | Type::F64
            | Type::Bool => scalars.insert(field.name.as_str()),
            _ => return false,
        };
    }
    let mut pending: Vec<&Expr> = declaration.invariants().iter().collect();
    while let Some(clause) = pending.pop() {
        match &clause.kind {
            ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Char(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_) => {}
            ExprKind::Var(name) if scalars.contains(name.as_str()) => {}
            ExprKind::Unary { value, .. } => pending.push(value),
            ExprKind::Binary { left, right, .. } => pending.extend([&**left, &**right]),
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } if name == "string_len" && type_arguments.is_empty() => match args.as_slice() {
                [Expr {
                    kind: ExprKind::Var(text),
                    ..
                }] if texts.contains(text.as_str()) => {}
                _ => return false,
            },
            _ => return false,
        }
    }
    !texts.is_empty()
}

/// `clause` over the fields of `value` instead of the fields by bare name. It
/// is a clause that [`owned_checkable`] admits.
fn over_value(clause: &mut Expr) {
    let span = clause.span;
    match &mut clause.kind {
        ExprKind::Var(field) => {
            let field = std::mem::take(field);
            let value = expr(ExprKind::Var("value".to_owned()), span);
            *clause = project(value, &field, span);
        }
        ExprKind::Unary { value, .. } => over_value(value),
        ExprKind::Binary { left, right, .. } => {
            over_value(left);
            over_value(right);
        }
        ExprKind::Call { args, .. } => args.iter_mut().for_each(over_value),
        _ => {}
    }
}

/// `fn Name#check(value: own Name) -> Name`, with the clauses themselves as its
/// preconditions: passing the fields to `Name#invariant` would move the texts
/// out of the value. A failed clause releases the value with the frame.
fn owned_check_function(
    declaration: &crate::ast::TypeDeclaration,
    fields: &[FieldDeclaration],
) -> Function {
    let mut check = check_function(declaration, fields);
    check.params[0].mode = ParamMode::Own;
    check.requires = declaration.invariants().to_vec();
    check.requires.iter_mut().for_each(over_value);
    check
}

#[path = "record_invariants/source.rs"]
pub(super) mod source;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_identity_reuse_depends_on_spelling_even_in_a_detached_index() {
        let source = r#"module detached;
            @id("item.é") record Alias { @id("i") i:i64, }
            @id("main") fn main()->i64 {0}"#;
        let program = crate::parse(source, "index.spx").unwrap();
        let resolved = crate::hir::resolve(&program).unwrap();
        let index = &resolved.declarations;
        for (lookup, text, allocations) in [
            (Some(index), "item.é", 0),
            (Some(index), "item.e", 1),
            (None, "item.é", 1),
        ] {
            let (id, observed) = crate::test_allocation_observer::measure(|| {
                crate::hir::DeclarationIndex::reuse_or_unfunded(lookup, text)
            });
            assert!(!observed.invalid);
            assert_eq!(observed.allocations, allocations);
            assert_eq!(observed.reallocations, 0);
            assert_eq!(id.as_str(), text);
        }
    }

    #[test]
    fn invariant_rewrite_matches_the_owned_identity_with_detached_indexes() {
        let authored = r#"module invariant.test;
            @id("item") record Item { @id("n") n:i64, } requires n>0
            @id("main") fn main()->i64 { let item=Item{n:2};item.n }"#;
        let program = crate::parse(authored, "authored.spx").unwrap();
        for (fields, has_check) in [
            (r#"@id("item") record Item { @id("i") i:i64, }"#, true),
            (r#"@id("item") record Item { @id("s") s:string, }"#, false),
            (r#"@id("item") record Alias { @id("i") i:i64, }"#, true),
            (r#"@id("other") record Item { @id("i") i:i64, }"#, false),
            (
                r#"@id("other") record Item { @id("s") s:string, }
                @id("item") record Alias { @id("i") i:i64, }"#,
                true,
            ),
            ("", false),
        ] {
            let source = format!("module detached; {fields} @id(\"main\") fn main()->i64 {{0}}");
            let index_program = crate::parse(&source, "index.spx").unwrap();
            let index = crate::hir::resolve(&index_program).unwrap();
            let old = desugar_with_identity(&program, &index, |declaration| {
                crate::hir::DeclarationId::new(declaration.stable_id.clone())
            })
            .unwrap();
            assert_eq!(
                old.functions.iter().any(|f| f.stable_id == "item#check"),
                has_check,
                "{fields}"
            );
            assert_eq!(desugar(&program, &index).unwrap(), old, "{fields}");
        }
    }
}
