//! Give the names of one module their spelling in the joined program.
//!
//! A map holds the names whose spelling changes. Every place of the module
//! that spells such a name gets the new one: the declaration, each use, and
//! each parameter or binding that hides it. The new spelling occurs in no
//! source of the Project, so what a name means inside its module stays the
//! same. Members (fields, cases and methods) are found through their type and
//! keep their names.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    Expr, ExprKind, Function, MatchPattern, Program, RecordMatchFieldPattern,
    RecordMatchPatternField, Statement, Type, TypeDeclarationKind, TypeParameterDeclaration,
};

/// The spellings that change in one module.
#[derive(Default)]
pub(super) struct Names {
    /// Functions, parameters and bindings.
    pub(super) values: BTreeMap<String, String>,
    /// Types, type parameters and protocols.
    pub(super) types: BTreeMap<String, String>,
    /// Every name in these places, for a caller that asks for them.
    seen: Option<RefCell<BTreeSet<String>>>,
}

/// The names that `function` spells, without its own.
pub(super) fn mentioned_by(function: &Function) -> BTreeSet<String> {
    mentioned(|names| names.function(&mut function.clone()))
}

/// The names that the types and protocols of `program` spell.
pub(super) fn mentioned_by_types(program: &Program) -> BTreeSet<String> {
    let mut types = program.clone();
    types.functions.clear();
    mentioned(|names| names.apply(&mut types))
}

fn mentioned(visit: impl FnOnce(&Names)) -> BTreeSet<String> {
    let names = Names {
        seen: Some(RefCell::default()),
        ..Names::default()
    };
    visit(&names);
    names.seen.map(RefCell::into_inner).unwrap_or_default()
}

impl Names {
    pub(super) fn apply(&self, program: &mut Program) {
        if self.values.is_empty() && self.types.is_empty() && self.seen.is_none() {
            return;
        }
        for function in &mut program.functions {
            self.value(&mut function.name);
            self.function(function);
        }
        for declaration in &mut program.types {
            self.type_name(&mut declaration.name);
            self.parameters(&mut declaration.type_parameters);
            if let Some(parent) = &mut declaration.extends {
                self.ty(parent);
            }
            let mut fields = BTreeSet::new();
            match &mut declaration.kind {
                TypeDeclarationKind::Resource { .. } => {}
                TypeDeclarationKind::Record { fields: members } => {
                    for field in members {
                        self.ty(&mut field.ty);
                        fields.insert(field.name.clone());
                    }
                }
                TypeDeclarationKind::Variant { cases } => {
                    for field in cases.iter_mut().flat_map(|case| case.fields.iter_mut()) {
                        self.ty(&mut field.ty);
                    }
                }
                TypeDeclarationKind::Class {
                    fields: members,
                    methods,
                } => {
                    for field in members {
                        self.ty(&mut field.ty);
                    }
                    for method in methods {
                        self.function(method);
                    }
                }
            }
            // A clause reads the fields of its record by their bare names.
            if let Some(clauses) = &mut declaration.invariants {
                for clause in clauses.iter_mut() {
                    self.expression(clause, &fields);
                }
            }
        }
        for protocol in &mut program.protocols {
            self.type_name(&mut protocol.name);
            for method in &mut protocol.methods {
                for parameter in &mut method.params {
                    self.ty(&mut parameter.ty);
                }
                self.ty(&mut method.return_type);
            }
        }
    }

    fn note(&self, name: &str) {
        if let Some(seen) = &self.seen {
            seen.borrow_mut().insert(name.to_owned());
        }
    }

    fn value(&self, name: &mut String) {
        self.note(name);
        if let Some(new) = self.values.get(name.as_str()) {
            name.clone_from(new);
        }
    }

    fn type_name(&self, name: &mut String) {
        self.note(name);
        if let Some(new) = self.types.get(name.as_str()) {
            name.clone_from(new);
        }
    }

    fn parameters(&self, parameters: &mut [TypeParameterDeclaration]) {
        for parameter in parameters {
            self.type_name(&mut parameter.name);
        }
    }

    fn ty(&self, ty: &mut Type) {
        match ty {
            Type::Named { name, arguments } => {
                self.type_name(name);
                self.types(arguments);
            }
            Type::Function { parameters, result } => {
                self.types(parameters);
                self.ty(result);
            }
            _ => {}
        }
    }

    fn types(&self, types: &mut [Type]) {
        for ty in types {
            self.ty(ty);
        }
    }

    /// Everything of `function` but its own name, which a method keeps.
    fn function(&self, function: &mut Function) {
        let nothing = BTreeSet::new();
        self.parameters(&mut function.type_parameters);
        for parameter in &mut function.params {
            self.value(&mut parameter.name);
            self.ty(&mut parameter.ty);
        }
        self.ty(&mut function.return_type);
        if let Some(yields) = &mut function.yields {
            self.ty(&mut yields.request_type);
            self.ty(&mut yields.response_type);
        }
        for clause in &mut function.requires {
            self.expression(clause, &nothing);
        }
        // In an `ensures` clause `result` is the returned value.
        let result = BTreeSet::from(["result".to_owned()]);
        for clause in &mut function.ensures {
            self.expression(clause, &result);
        }
        self.expression(&mut function.body, &nothing);
    }

    /// `kept` are names that read something other than a function or binding.
    fn expression(&self, expression: &mut Expr, kept: &BTreeSet<String>) {
        match &mut expression.kind {
            ExprKind::Var(name) => {
                if !kept.contains(name.as_str()) {
                    self.value(name);
                }
            }
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } => {
                self.value(name);
                self.types(type_arguments);
                self.expressions(args, kept);
            }
            ExprKind::MethodCall {
                receiver,
                type_arguments,
                args,
                ..
            } => {
                self.expression(receiver, kept);
                self.types(type_arguments);
                self.expressions(args, kept);
            }
            ExprKind::SuperMethod { args, .. } => self.expressions(args, kept),
            ExprKind::VecConstructor { element, value, .. } => {
                self.ty(element);
                self.expression(value, kept);
            }
            ExprKind::LexicalExit { value, .. } => {
                if let Some(value) = value {
                    self.expression(value, kept);
                }
            }
            ExprKind::Closure {
                params,
                return_type,
                body,
                ..
            } => {
                for parameter in params {
                    self.value(&mut parameter.name);
                    self.ty(&mut parameter.ty);
                }
                self.ty(return_type);
                self.expression(body, kept);
            }
            ExprKind::Unary { value, .. }
            | ExprKind::Try { operand: value }
            | ExprKind::Project { base: value, .. }
            | ExprKind::Yield { request: value } => self.expression(value, kept),
            ExprKind::Binary { left, right, .. } => {
                self.expression(left, kept);
                self.expression(right, kept);
            }
            ExprKind::Block { statements, tail } => {
                for statement in statements {
                    self.statement(statement, kept);
                }
                self.expression(tail, kept);
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expression(condition, kept);
                self.expression(then_branch, kept);
                self.expression(else_branch, kept);
            }
            ExprKind::ConstructRecord {
                type_name,
                type_arguments,
                fields,
                ..
            }
            | ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                fields,
                ..
            } => {
                self.type_name(type_name);
                self.types(type_arguments);
                for field in fields {
                    self.expression(&mut field.value, kept);
                }
            }
            ExprKind::UpdateRecord { base, fields } => {
                self.expression(base, kept);
                for field in fields {
                    self.expression(&mut field.value, kept);
                }
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.expression(scrutinee, kept);
                for arm in arms {
                    self.pattern(&mut arm.pattern);
                    if let Some(guard) = &mut arm.guard {
                        self.expression(guard, kept);
                    }
                    self.expression(&mut arm.value, kept);
                }
            }
            ExprKind::Int(_)
            | ExprKind::Uint32(_)
            | ExprKind::Int32(_)
            | ExprKind::Char(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::ArrayU8(_)
            | ExprKind::RepeatArrayU8 { .. }
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_)
            | ExprKind::String(_)
            | ExprKind::BorrowedUtf8Literal(_) => {}
        }
    }

    fn expressions(&self, expressions: &mut [Expr], kept: &BTreeSet<String>) {
        for expression in expressions {
            self.expression(expression, kept);
        }
    }

    fn statement(&self, statement: &mut Statement, kept: &BTreeSet<String>) {
        match statement {
            Statement::Let {
                name,
                declared,
                value,
                ..
            } => {
                self.value(name);
                if let Some(declared) = declared {
                    self.ty(declared);
                }
                self.expression(value, kept);
            }
            Statement::Assign { name, value, .. } => {
                self.value(name);
                self.expression(value, kept);
            }
            Statement::Unsafe { body, .. } => self.expression(body, kept),
            Statement::While {
                condition, body, ..
            } => {
                self.expression(condition, kept);
                self.expression(body, kept);
            }
            Statement::For {
                item, values, body, ..
            }
            | Statement::ForOwn {
                item, values, body, ..
            } => {
                self.value(item);
                self.expression(values, kept);
                self.expression(body, kept);
            }
            Statement::ForBorrow {
                item,
                index,
                values,
                body,
                ..
            } => {
                self.value(item);
                if let Some(index) = index {
                    self.value(&mut index.name);
                }
                self.expression(values, kept);
                self.expression(body, kept);
            }
        }
    }

    fn pattern(&self, pattern: &mut MatchPattern) {
        match pattern {
            MatchPattern::Variant {
                type_name, fields, ..
            } => {
                self.type_name(type_name);
                for field in fields {
                    self.value(&mut field.binding);
                }
            }
            MatchPattern::Record {
                type_name, fields, ..
            } => {
                self.type_name(type_name);
                self.record_fields(fields);
            }
            MatchPattern::Or { alternatives, .. } => {
                for alternative in alternatives {
                    self.pattern(alternative);
                }
            }
            MatchPattern::Binding { name, .. } => self.value(name),
            MatchPattern::Wildcard { .. } | MatchPattern::Literal { .. } => {}
        }
    }

    fn record_fields(&self, fields: &mut [RecordMatchPatternField]) {
        for field in fields {
            match &mut field.pattern {
                RecordMatchFieldPattern::Binding { name, .. } => self.value(name),
                RecordMatchFieldPattern::Wildcard { .. } => {}
                RecordMatchFieldPattern::Record {
                    type_name, fields, ..
                } => {
                    self.type_name(type_name);
                    self.record_fields(fields);
                }
            }
        }
    }
}
