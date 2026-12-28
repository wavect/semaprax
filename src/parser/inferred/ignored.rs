//! `_` in the scope of another `_`: `for _ in 0..3 { for _ in 0..3 { … } }`,
//! `let _ = f(a); let _ = f(b);`, `Some(_)` in an arm of `Some(_)`.
//!
//! `_` is a name of the program, and a name is bound once, so the inner one was
//! refused (`SPX-T209`, `SPX-M104`). It takes a name of its own here. The first
//! `_` of a scope keeps its text, so no program that was accepted changes.

use crate::ast::{
    Expr, ExprKind, Function, MatchPattern, Program, RecordMatchFieldPattern, Statement,
    TypeDeclarationKind,
};
use crate::parser::Parser;

use super::each_child;

impl Parser {
    pub(super) fn ignored_names(&mut self, program: &mut Program) {
        for function in &mut program.functions {
            self.ignored_in(function);
        }
        for declaration in &mut program.types {
            if let TypeDeclarationKind::Class { methods, .. } = &mut declaration.kind {
                for method in methods {
                    self.ignored_in(method);
                }
            }
        }
    }

    fn ignored_in(&mut self, function: &mut Function) {
        // A `_` that is read stays what it is.
        let mut read = false;
        function.body.visit_all_nodes(&mut |value| {
            read |= matches!(&value.kind, ExprKind::Var(name) if name == "_");
        });
        if !read {
            let held = function.params.iter().any(|param| param.name == "_");
            self.ignored(&mut function.body, held);
        }
    }

    /// `held`: whether a `_` is in scope.
    fn ignored(&mut self, value: &mut Expr, mut held: bool) {
        match &mut value.kind {
            ExprKind::Block { statements, tail } => {
                for statement in statements {
                    self.ignored_statement(statement, &mut held);
                }
                self.ignored(tail, held);
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.ignored(scrutinee, held);
                for arm in arms {
                    let mut held = held;
                    match &mut arm.pattern {
                        MatchPattern::Variant { fields, .. } => {
                            for field in fields {
                                self.own_name(&mut field.binding, &mut held);
                            }
                        }
                        MatchPattern::Record { fields, .. } => {
                            for field in fields {
                                if let RecordMatchFieldPattern::Binding { name, .. } =
                                    &mut field.pattern
                                {
                                    self.own_name(name, &mut held);
                                }
                            }
                        }
                        _ => {}
                    }
                    if let Some(guard) = &mut arm.guard {
                        self.ignored(guard, held);
                    }
                    self.ignored(&mut arm.value, held);
                }
            }
            _ => each_child(value, &mut |child| self.ignored(child, held)),
        }
    }

    fn ignored_statement(&mut self, statement: &mut Statement, held: &mut bool) {
        match statement {
            Statement::Let { name, value, .. } => {
                self.ignored(value, *held);
                self.own_name(name, held);
            }
            Statement::Assign { value, .. } => self.ignored(value, *held),
            Statement::Unsafe { body, .. } => self.ignored(body, *held),
            Statement::While {
                condition, body, ..
            } => {
                self.ignored(condition, *held);
                self.ignored(body, *held);
            }
            Statement::For {
                item, values, body, ..
            }
            | Statement::ForOwn {
                item, values, body, ..
            } => {
                self.ignored(values, *held);
                let mut held = *held;
                self.own_name(item, &mut held);
                self.ignored(body, held);
            }
            Statement::ForBorrow {
                item,
                index,
                values,
                body,
                ..
            } => {
                self.ignored(values, *held);
                let mut held = *held;
                self.own_name(item, &mut held);
                if let Some(index) = index {
                    self.own_name(&mut index.name, &mut held);
                }
                self.ignored(body, held);
            }
        }
    }

    fn own_name(&mut self, name: &mut String, held: &mut bool) {
        if name == "_" && std::mem::replace(held, true) {
            *name = self.discard_name();
        }
    }
}
