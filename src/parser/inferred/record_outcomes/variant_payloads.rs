//! A variant of scalars in an `Option` or a `Result`:
//!
//! ```text
//! variant Bank { NoFunds { need: i64 }, NoAccount }
//! -> Result<i64, Bank>      variant ResultOfI64OrBank { Ok { value: i64 },
//!                               Err { case: i64, no_funds_need: i64 } }
//! Err(Bank::NoAccount)      ResultOfI64OrBank::Err { case: 1, no_funds_need: 0 }
//! Err(e) => why(e)          Err { case: _if1, no_funds_need: _if2 } => {
//!                               let e = if _if1 == 0 { Bank::NoFunds { need: _if2 } }
//!                                       else { Bank::NoAccount {} }; why(e) }
//! ```
//!
//! The fields of the cases that a value does not have are zero.

use std::collections::BTreeMap;

use crate::ast::{
    BinaryOp, Expr, ExprKind, FieldInitializer, MatchArm, MatchMode, MatchPattern, Program, Span,
    Type, TypeDeclarationKind,
};

use super::{
    before, binding, field, is_scalar, pattern_field, take, uses, variable, Lowering, MOST_FIELDS,
};

/// The cases of a variant, each with its fields.
pub(super) type Cases = Vec<(String, Vec<(String, Type)>)>;

/// The variants of the file that a case can hold flat.
pub(super) fn flat_variants(program: &Program) -> BTreeMap<String, Cases> {
    let mut found = BTreeMap::new();
    for declaration in &program.types {
        let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
            continue;
        };
        let fields = || cases.iter().flat_map(|case| &case.fields);
        if !declaration.type_parameters.is_empty()
            || cases.is_empty()
            || fields().count() >= MOST_FIELDS
            || !fields().all(|field| is_scalar(&field.ty))
        {
            continue;
        }
        let cases: Cases = cases
            .iter()
            .map(|case| {
                let fields = case.fields.iter();
                let fields = fields.map(|field| (field.name.clone(), field.ty.clone()));
                (case.name.clone(), fields.collect())
            })
            .collect();
        let mut names: Vec<String> = self::fields(&cases)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let count = names.len();
        names.sort();
        names.dedup();
        if names.len() == count {
            found.insert(declaration.name.clone(), cases);
        }
    }
    found
}

/// `NoFunds` and `need` as `no_funds_need`.
fn flat_name(case: &str, name: &str) -> String {
    let mut flat = String::new();
    for (index, letter) in case.chars().enumerate() {
        if letter.is_uppercase() && index > 0 {
            flat.push('_');
        }
        flat.extend(letter.to_lowercase());
    }
    format!("{flat}_{name}")
}

/// The number of the case, then the fields of every case.
pub(super) fn fields(cases: &Cases) -> Vec<(String, Type)> {
    let number = std::iter::once(("case".to_owned(), Type::I64));
    let held = cases.iter().flat_map(|(case, fields)| {
        fields
            .iter()
            .map(move |(name, ty)| (flat_name(case, name), ty.clone()))
    });
    number.chain(held).collect()
}

fn number(value: usize, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Int(i64::try_from(value).unwrap_or(i64::MAX)),
        span,
    }
}

fn zero(ty: &Type, span: Span) -> Expr {
    crate::parser::owned_arms::unused(ty, span).unwrap_or(Expr {
        kind: ExprKind::Float32(0),
        span,
    })
}

fn block(tail: Expr) -> Expr {
    Expr {
        span: tail.span,
        kind: ExprKind::Block {
            statements: Vec::new(),
            tail: Box::new(tail),
        },
    }
}

/// The variant from the number of its case and the names of all fields.
fn rebuilt(name: &str, cases: &Cases, names: &[String], span: Span) -> Expr {
    let mut at = 1;
    let mut built = Vec::with_capacity(cases.len());
    for (case, fields) in cases {
        let fields: Vec<FieldInitializer> = fields
            .iter()
            .zip(&names[at..])
            .map(|((part, _), held)| field(part, variable(held, span)))
            .collect();
        at += fields.len();
        built.push(Expr {
            kind: ExprKind::ConstructVariant {
                type_name: name.to_owned(),
                type_span: span,
                type_arguments: Vec::new(),
                case_name: case.clone(),
                case_span: span,
                fields,
            },
            span,
        });
    }
    let mut chain = built.pop().expect("a variant has a case");
    while let Some(value) = built.pop() {
        let condition = Expr {
            kind: ExprKind::Binary {
                op: BinaryOp::Eq,
                left: Box::new(variable(&names[0], span)),
                right: Box::new(number(built.len(), span)),
            },
            span,
        };
        chain = Expr {
            kind: ExprKind::If {
                condition: Box::new(condition),
                then_branch: Box::new(block(value)),
                else_branch: Box::new(block(chain)),
            },
            span,
        };
    }
    chain
}

impl Lowering<'_> {
    /// `Err(e) => …` with the parts of `e`, and `e` built where it is read.
    pub(super) fn variant_arm(&mut self, record: &str, cases: &Cases, arm: &mut MatchArm) {
        let MatchPattern::Variant { fields, .. } = &mut arm.pattern else {
            return;
        };
        let [whole] = fields.as_slice() else {
            return;
        };
        let (name, span) = (whole.binding.clone(), whole.span);
        let parts = self::fields(cases);
        let names: Vec<String> = parts.iter().map(|_| self.parser.discard_name()).collect();
        *fields = (parts.iter().zip(&names))
            .map(|((part, _), bound)| pattern_field(part, bound.clone(), span))
            .collect();
        for value in (arm.guard.as_deref_mut())
            .into_iter()
            .chain([&mut arm.value])
        {
            if uses(value, &name) == 0 {
                continue;
            }
            let built = rebuilt(record, cases, &names, span);
            if matches!(&value.kind, ExprKind::Var(read) if *read == name) {
                *value = built;
            } else {
                *value = before(binding(name.clone(), false, None, built), take(value));
            }
        }
    }

    /// `Err { error: value }` with the parts of the variant `value`.
    pub(super) fn variant_constructor(&mut self, record: &str, cases: &Cases, value: &mut Expr) {
        let span = value.span;
        let ExprKind::ConstructVariant { fields, .. } = &mut value.kind else {
            return;
        };
        let [whole] = fields.as_mut_slice() else {
            return;
        };
        let payload = take(&mut whole.value);
        let at = payload.span;
        if let ExprKind::ConstructVariant {
            type_name,
            case_name,
            fields: given,
            ..
        } = &payload.kind
        {
            let index = cases.iter().position(|(case, _)| case == case_name);
            let whole = index.filter(|index| {
                let declared = &cases[*index].1;
                type_name == record
                    && given.len() == declared.len()
                    && (declared.iter()).all(|(name, _)| given.iter().any(|one| one.name == *name))
            });
            if let Some(index) = whole {
                let mut built = vec![field("case", number(index, at))];
                // The fields that are written keep their order of evaluation.
                built.extend(given.iter().map(|one| FieldInitializer {
                    name: flat_name(case_name, &one.name),
                    ..one.clone()
                }));
                for (part, ty) in self::fields(cases).into_iter().skip(1) {
                    if !built.iter().any(|one| one.name == part) {
                        built.push(field(&part, zero(&ty, at)));
                    }
                }
                *fields = built;
                return;
            }
        }
        let (name, first) = match payload.kind {
            ExprKind::Var(ref name) => (name.clone(), None),
            _ => {
                let name = self.parser.discard_name();
                let ty = Type::Named {
                    name: record.to_owned(),
                    arguments: Vec::new(),
                };
                (name.clone(), Some(binding(name, false, Some(ty), payload)))
            }
        };
        let choice = |arms: Vec<(MatchPattern, Expr)>| Expr {
            kind: ExprKind::Match {
                mode: MatchMode::Value,
                scrutinee: Box::new(variable(&name, at)),
                arms: (arms.into_iter())
                    .map(|(pattern, value)| MatchArm {
                        pattern,
                        guard: None,
                        value,
                        span: at,
                    })
                    .collect(),
            },
            span: at,
        };
        let mut numbers = Vec::with_capacity(cases.len());
        for (index, case) in cases.iter().enumerate() {
            numbers.push((self.case_pattern(record, case, None, at), number(index, at)));
        }
        let mut built = vec![field("case", choice(numbers))];
        for case in cases {
            for (part, ty) in &case.1 {
                let held = self.parser.discard_name();
                let mut arms = vec![(
                    self.case_pattern(record, case, Some((part.as_str(), held.as_str())), at),
                    variable(&held, at),
                )];
                if cases.len() > 1 {
                    arms.push((MatchPattern::Wildcard { span: at }, zero(ty, at)));
                }
                built.push(field(&flat_name(&case.0, part), choice(arms)));
            }
        }
        *fields = built;
        if let Some(first) = first {
            *value = before(first, take(value));
            value.span = span;
        }
    }

    /// The pattern of one case, no field named but the one of `held`.
    fn case_pattern(
        &mut self,
        record: &str,
        (case, fields): &(String, Vec<(String, Type)>),
        held: Option<(&str, &str)>,
        span: Span,
    ) -> MatchPattern {
        let mut unnamed = 0;
        let mut bound = Vec::with_capacity(fields.len());
        for (part, _) in fields {
            let name = match held {
                Some((field, name)) if field == part => name.to_owned(),
                _ => {
                    // A pattern has one `_`.
                    unnamed += 1;
                    if unnamed == 1 {
                        "_".to_owned()
                    } else {
                        self.parser.discard_name()
                    }
                }
            };
            bound.push(pattern_field(part, name, span));
        }
        MatchPattern::Variant {
            type_name: record.to_owned(),
            type_span: span,
            case_name: case.clone(),
            case_span: span,
            fields: bound,
            span,
        }
    }
}
