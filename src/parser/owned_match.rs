//! A plain `match` or `if let` over an owned `Option` or `Result`.
//!
//! ```text
//! match load(n) { Ok(v) => v, Err(e) => 0, }
//! if let Ok(v) = load(n) { v } else { 0 }
//! ```
//!
//! Both consume the value, so they are parse-level spellings of `match own`,
//! and canonical text prints that form. `match own` has one arm for each case:
//! a final `_` becomes the pattern of the one case that is left.
//!
//! Only a type that this file declares decides. A plain `match` over a value
//! that owns something is an error in every other place, so nothing that was
//! accepted before changes, and what stays a plain `match` keeps its refusal.

use crate::ast::{
    Expr, ExprKind, MatchArm, MatchMode, MatchPattern, MatchPatternField, Statement, Type,
};

use super::Parser;

/// The cases of a prelude type and the payload field of each.
fn cases(owner: &str) -> [(&'static str, Option<&'static str>); 2] {
    if owner == "Option" {
        [("Some", Some("value")), ("None", None)]
    } else {
        [("Ok", Some("value")), ("Err", Some("error"))]
    }
}

/// Whether a value of `ty` certainly owns storage.
fn owns(ty: &Type) -> bool {
    match ty {
        Type::String | Type::Bytes | Type::StringMap => true,
        Type::Named { name, .. } => matches!(name.as_str(), "Vec" | "Map"),
        _ => false,
    }
}

/// The prelude type of an owned `Option` or `Result`.
fn owned_prelude(ty: &Type) -> Option<&'static str> {
    let Type::Named { name, arguments } = ty else {
        return None;
    };
    let owner = match name.as_str() {
        "Option" => "Option",
        "Result" => "Result",
        _ => return None,
    };
    arguments.iter().any(owns).then_some(owner)
}

impl Parser {
    /// The owned `Option` or `Result` that a call of a function of this file
    /// returns.
    pub(super) fn prelude_result(&mut self, value: &Expr) -> Option<Type> {
        self.outcome_result(value)
            .filter(|ty| owned_prelude(ty).is_some())
    }

    /// Any `Option` or `Result` that such a call returns.
    pub(super) fn outcome_result(&mut self, value: &Expr) -> Option<Type> {
        let ExprKind::Call {
            name,
            type_arguments,
            ..
        } = &value.kind
        else {
            return None;
        };
        if !type_arguments.is_empty() {
            return None;
        }
        let at = ["Option", "Result"]
            .iter()
            .find_map(|owner| self.strings.returns(&self.tokens, name, owner))?;
        let cursor = std::mem::replace(&mut self.cursor, at);
        let ty = self.ty();
        self.cursor = cursor;
        ty.ok()
    }

    /// The prelude type of a scrutinee that this body owns: a call result, a
    /// local, or an `own` parameter.
    fn consumed_prelude(&mut self, scrutinee: &Expr) -> Option<&'static str> {
        // A contract cannot consume a value.
        if !self.in_function_body {
            return None;
        }
        if let ExprKind::Var(name) = &scrutinee.kind {
            return owned_prelude(self.strings.owned(name, self.cursor)?);
        }
        // `match account.withdraw(n) { … }`: a method that changes its receiver
        // is written out as a block, which names its value with a type.
        if let ExprKind::Block { statements, tail } = &scrutinee.kind {
            let (ExprKind::Var(read), Some(Statement::Let { name, declared, .. })) =
                (&tail.kind, statements.last())
            else {
                return None;
            };
            return owned_prelude(declared.as_ref().filter(|_| name == read)?);
        }
        // `match text.ok_or("…") { … }`.
        if let Some(ty) = super::method_calls::ok_or::built(scrutinee) {
            return owned_prelude(ty);
        }
        owned_prelude(&self.prelude_result(scrutinee)?)
    }

    /// The mode of a `match`, with a final `_` spelled out when the mode
    /// becomes `own`.
    pub(super) fn settle_match_mode(
        &mut self,
        mode: MatchMode,
        scrutinee: &Expr,
        arms: &mut [MatchArm],
    ) -> MatchMode {
        if mode != MatchMode::Value || arms.iter().any(|arm| arm.guard.is_some()) {
            return mode;
        }
        let Some(owner) = self.consumed_prelude(scrutinee) else {
            return mode;
        };
        let Some((last, others)) = arms.split_last_mut() else {
            return mode;
        };
        let case = |arm: &MatchArm| match &arm.pattern {
            MatchPattern::Variant {
                type_name,
                case_name,
                ..
            } if type_name == owner => Some(case_name.clone()),
            _ => None,
        };
        let Some(named) = others.iter().map(case).collect::<Option<Vec<_>>>() else {
            return mode;
        };
        let MatchPattern::Wildcard { span } = last.pattern else {
            return match case(&*last) {
                Some(_) => MatchMode::Own,
                None => mode,
            };
        };
        let mut left = cases(owner)
            .into_iter()
            .filter(|(case, _)| !named.iter().any(|name| name == case));
        let (Some((case_name, field)), None) = (left.next(), left.next()) else {
            return mode;
        };
        let fields = field
            .map(|field| MatchPatternField {
                name: field.to_owned(),
                name_span: span,
                binding: self.discard_name(),
                binding_span: span,
                span,
            })
            .into_iter()
            .collect();
        last.pattern = MatchPattern::Variant {
            type_name: owner.to_owned(),
            type_span: span,
            case_name: case_name.to_owned(),
            case_span: span,
            fields,
            span,
        };
        MatchMode::Own
    }
}
