//! The refusals of a vector that a record holds, each with a form that runs
//! (`docs/LIST-SYNTAX-V1.md`, a vector in a field).
//!
//! `with`, a field assignment and a changing method do not reach such a field:
//! the vector gets a name, changes there, and the record is built again. The
//! rows named an update that is refused as well, or a missing `@id` in the
//! words of the storage it stands for.
//!
//! One refusal is added. A function that borrows a vector of Copy scalars is
//! called in a loop with a vector that a name holds; the replay of the loop
//! refused a field there as a fault of the compiler (`SPX-H006`), with no form
//! to write.

use std::collections::BTreeSet;

use crate::ast::program_source::ProgramSource;
use crate::ast::{Expr, ExprKind, ParamMode, Span, Statement, Type, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;

use super::forms::at;

/// A record that the program declares.
struct Record {
    name: String,
    /// The `@id` that the source writes.
    id: Option<String>,
    fields: Vec<Field>,
}

struct Field {
    name: String,
    ty: Type,
    identified: bool,
}

fn is_vector(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments } if name == "Vec" && arguments.len() == 1)
}

fn records(program: &dyn ProgramSource) -> Vec<Record> {
    let mut found = Vec::new();
    for ty in program.types().iter() {
        let TypeDeclarationKind::Record { fields } = &ty.kind else {
            continue;
        };
        if !ty.type_parameters.is_empty() {
            continue;
        }
        let fields = fields.iter().map(|field| Field {
            name: field.name.clone(),
            ty: field.ty.clone(),
            identified: field.explicit_id,
        });
        found.push(Record {
            name: ty.name.clone(),
            id: ty.explicit_id.then(|| ty.stable_id.clone()),
            fields: fields.collect(),
        });
    }
    found
}

impl Record {
    fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.name == name)
    }

    /// Whether the record holds a vector, itself or in a record it holds.
    fn holds_vector<'a>(&'a self, all: &'a [Record], seen: &mut BTreeSet<&'a str>) -> bool {
        seen.insert(self.name.as_str())
            && self.fields.iter().any(|field| {
                is_vector(&field.ty)
                    || matches!(&field.ty, Type::Named { name, .. }
                        if named(all, name).is_some_and(|inner| inner.holds_vector(all, seen)))
            })
    }

    /// `let next = Team { name: t.name, scores: … };`
    fn rebuilt(&self, owner: &str, changed: &[(&str, &str)]) -> String {
        let fields: Vec<String> = (self.fields.iter())
            .map(|field| {
                let new = changed.iter().find(|(name, _)| *name == field.name);
                match new {
                    Some((name, value)) => format!("{name}: {value}"),
                    None => format!("{0}: {owner}.{0}", field.name),
                }
            })
            .collect();
        format!("`let next = {} {{ {} }};`", self.name, fields.join(", "))
    }

    /// The identities to write, where the record or a field has none.
    fn identities(&self) -> Option<String> {
        let missing = (self.fields.iter()).find(|field| !field.identified);
        let (without, id) = match (&self.id, missing) {
            (Some(_), None) => return None,
            (Some(id), Some(field)) => (format!("{}.{}", self.name, field.name), id.clone()),
            (None, _) => (
                self.name.clone(),
                format!("app.{}", self.name.to_ascii_lowercase()),
            ),
        };
        let fields: Vec<String> = (self.fields.iter())
            .map(|field| format!("@id(\"{id}.{0}\") {0}: {1}", field.name, field.ty))
            .collect();
        Some(format!(
            "a record that holds a vector has an `@id`, and so does each of its fields; `{without}` \
             has none: `@id(\"{id}\") record {} {{ {} }}`, where an `@id` that is there stays",
            self.name,
            fields.join(", ")
        ))
    }
}

fn named<'a>(all: &'a [Record], name: &str) -> Option<&'a Record> {
    all.iter().find(|record| record.name == name)
}

/// `t.scores` or `b.team.scores`.
fn path(value: &Expr) -> Option<String> {
    match &value.kind {
        ExprKind::Var(name) => Some(name.clone()),
        ExprKind::Project { base, field, .. } => Some(format!("{}.{field}", path(base)?)),
        _ => None,
    }
}

/// The record that `owner` holds at `span`: the one its binding states, or
/// the only one with a field of this name.
fn record_of<'a>(
    program: &dyn ProgramSource,
    all: &'a [Record],
    span: Span,
    owner: &Expr,
    field: &str,
) -> Option<&'a Record> {
    if let ExprKind::Var(name) = &owner.kind {
        let bindings = crate::typed_holes::locate(program, span.start, span.end)
            .map(|(function, around)| {
                crate::typed_holes::lexical_bindings(program, function, around)
            })
            .unwrap_or_default();
        let bound = (bindings.iter().rev())
            .find(|(bound, _, _)| bound == name)
            .and_then(|(_, ty, _)| ty.as_deref());
        if let Some(ty) = bound {
            return named(all, ty).filter(|record| record.field(field).is_some());
        }
    }
    let mut having = all.iter().filter(|record| record.field(field).is_some());
    having.next().filter(|_| having.next().is_none())
}

/// A field that a refused row is about.
struct Place {
    path: String,
    owner: Expr,
    field: String,
}

fn place(value: &Expr) -> Option<Place> {
    let ExprKind::Project { base, field, .. } = &value.kind else {
        return None;
    };
    Some(Place {
        path: path(value)?,
        owner: (**base).clone(),
        field: field.clone(),
    })
}

/// The help of a method that changes the vector in a field.
fn changing_help(
    program: &dyn ProgramSource,
    all: &[Record],
    span: Span,
    method: &str,
) -> Option<String> {
    let call = match method {
        "push" | "append" | "add" | "push_back" => "items.push(x);",
        "pop" | "pop_back" => "items.pop();",
        "clear" => "items.clear();",
        "sort" => "items.sort();",
        "sort_by" => "items.sort_by(\"field:asc\");",
        _ => return None,
    };
    let place = at(program, span, |value| match &value.kind {
        ExprKind::MethodCall { receiver, .. } => place(receiver),
        _ => None,
    })?;
    let record = record_of(program, all, span, &place.owner, &place.field)?;
    let ty = &record.field(&place.field)?.ty;
    let owner = path(&place.owner)?;
    Some(format!(
        "a vector changes under a name of its own: `let mut items: {ty} = {};`, then `{call}`, \
         and then the record is built again: {}. This takes the fields out of `{owner}`, which \
         must be owned, not borrowed",
        place.path,
        record.rebuilt(&owner, &[(place.field.as_str(), "items")])
    ))
}

/// The help of `name.field = value` on a record that holds a vector.
fn assigned_help(program: &dyn ProgramSource, all: &[Record], span: Span) -> Option<String> {
    let mut found: Option<(String, String, Span)> = None;
    for function in program.functions().iter() {
        if function.span.start > span.start || function.span.end < span.end {
            continue;
        }
        function.body.visit_all_nodes(&mut |node| {
            let ExprKind::Block { statements, .. } = &node.kind else {
                return;
            };
            for statement in statements {
                if let Statement::Assign {
                    name,
                    field: Some(field),
                    value,
                    ..
                } = statement
                {
                    if field.span == span {
                        found = Some((name.clone(), field.name.clone(), value.span));
                    }
                }
            }
        });
    }
    let (owner, field, value) = found?;
    let name = Expr {
        kind: ExprKind::Var(owner.clone()),
        span,
    };
    let record = record_of(program, all, value, &name, &field)?;
    record.holds_vector(all, &mut BTreeSet::new()).then(|| {
        format!(
            "a record that holds a vector is built again: {}",
            record.rebuilt(&owner, &[(field.as_str(), "…")])
        )
    })
}

/// The help of `t with { … }` on a record that holds a vector.
fn update_help(program: &dyn ProgramSource, all: &[Record], span: Span) -> Option<String> {
    let (owner, fields) = at(program, span, |value| match &value.kind {
        ExprKind::UpdateRecord { base, fields } => {
            let names: Vec<String> = fields.iter().map(|field| field.name.clone()).collect();
            Some(((**base).clone(), names))
        }
        _ => None,
    })?;
    let record = record_of(program, all, span, &owner, fields.first()?)?;
    let changed: Vec<(&str, &str)> = (fields.iter()).map(|name| (name.as_str(), "…")).collect();
    let form = match path(&owner) {
        Some(owner) => record.rebuilt(&owner, &changed),
        None => format!("{} after `let t = …;`", record.rebuilt("t", &changed)),
    };
    Some(format!(
        "`with` does not copy a vector; build the record again: {form}"
    ))
}

/// The help of a `for` over the vector in a field.
fn traversal_help(program: &dyn ProgramSource, all: &[Record], span: Span) -> Option<String> {
    let place = at(program, span, place)?;
    let record = record_of(program, all, span, &place.owner, &place.field)?;
    let ty = &record.field(&place.field)?.ty;
    if !is_vector(ty) {
        return None;
    }
    let path = place.path;
    Some(format!(
        "read the vector in a field by its positions, `for i in 0..{path}.len() {{ … {path}[i] … \
         }}`, a row by its fields, `{path}[i].name`; or pass it on: `fn each(items: borrow {ty})` \
         holds `for item in items {{ … }}` and is called as `each({path})`"
    ))
}

/// `f(t.scores)` in a loop, where `f` borrows a vector of Copy scalars.
fn refuse_lent_fields(program: &dyn ProgramSource, diagnostics: &mut Vec<Diagnostic>) {
    let mut seen = BTreeSet::new();
    let mut lent: Vec<(String, String, Type, Span)> = Vec::new();
    let mut calls = |node: &Expr| {
        let ExprKind::Call { name, args, .. } = &node.kind else {
            return;
        };
        for (index, argument) in args.iter().enumerate() {
            if !matches!(argument.kind, ExprKind::Project { .. }) {
                continue;
            }
            let functions = program.functions();
            let declared = functions.iter().find(|function| function.name == *name);
            let Some(param) = declared.and_then(|function| function.params.get(index)) else {
                continue;
            };
            let Some(path) = path(argument) else { continue };
            if param.mode == ParamMode::Borrow
                && crate::vec_ops::ast_copy_vec(&param.ty)
                && seen.insert(argument.span.start)
            {
                lent.push((name.clone(), path, param.ty.clone(), argument.span));
            }
        }
    };
    for function in program.functions().iter() {
        function.body.visit_all_nodes(&mut |node| {
            let ExprKind::Block { statements, .. } = &node.kind else {
                return;
            };
            for statement in statements {
                match statement {
                    Statement::While {
                        condition, body, ..
                    } => {
                        condition.visit_all_nodes(&mut calls);
                        body.visit_all_nodes(&mut calls);
                    }
                    Statement::For { body, .. }
                    | Statement::ForBorrow { body, .. }
                    | Statement::ForOwn { body, .. } => body.visit_all_nodes(&mut calls),
                    _ => {}
                }
            }
        });
    }
    for (name, path, ty, span) in lent {
        let refused = (diagnostics.iter()).any(|row| {
            row.severity.is_error()
                && (row.span).is_some_and(|at| at.start <= span.start && span.end <= at.end)
        });
        if refused {
            continue;
        }
        diagnostics.push(
            Diagnostic::error(
                "SPX-T252",
                format!("call `{name}` in a loop does not borrow the vector in the field `{path}`"),
                span,
            )
            .at_path(program.path())
            .with_help(format!(
                "call it once before the loop, `let value = {name}(…);`, if the vector stays the \
                 same; or give the vector a name before the loop, `let items: {ty} = {path};`, and \
                 pass `items`; or read it in the loop with `{path}[i]` and `{path}.len()`"
            )),
        );
    }
}

pub(super) fn settle(program: &dyn ProgramSource, diagnostics: &mut Vec<Diagnostic>) {
    refuse_lent_fields(program, diagnostics);
    let about = |row: &Diagnostic| match row.code {
        "SPX-U109" => row
            .message
            .ends_with("a record that owns a value is updated as a whole"),
        "SPX-T203" => row.message.contains("` on generic class `Vec`"),
        "SPX-T223" => row
            .message
            .contains("` has a generic instance outside bounded"),
        "SPX-T268" => row.message.starts_with("Vec-bearing record update"),
        "SPX-T281" => row.message.starts_with("declaration-only text collection"),
        "SPX-T284" => true,
        _ => false,
    };
    if !diagnostics.iter().any(about) {
        return;
    }
    let all = records(program);
    let unidentified = |record: &&Record| {
        record.holds_vector(&all, &mut BTreeSet::new()) && record.identities().is_some()
    };
    let mut without: BTreeSet<&str> = BTreeSet::new();
    for row in diagnostics.iter_mut().filter(|row| about(&**row)) {
        let Some(span) = row.span else { continue };
        let help = match row.code {
            "SPX-U109" => assigned_help(program, &all, span),
            "SPX-T203" => (row.message.strip_prefix("method `"))
                .and_then(|rest| rest.split_once('`'))
                .and_then(|(method, _)| changing_help(program, &all, span, method)),
            "SPX-T268" => update_help(program, &all, span),
            "SPX-T284" => traversal_help(program, &all, span),
            _ => {
                let record = if row.code == "SPX-T223" {
                    (row.message.strip_prefix("record field `"))
                        .and_then(|rest| rest.split_once('.'))
                        .and_then(|(name, _)| named(&all, name))
                        .filter(unidentified)
                } else {
                    all.iter().find(unidentified)
                };
                without.extend(record.map(|record| record.name.as_str()));
                record.and_then(Record::identities)
            }
        };
        if help.is_some() {
            row.help = help;
        }
    }
    // Without its identities the record is no owner of a text either; the one
    // edit is the `@id`.
    diagnostics.retain(|row| {
        let carrier = (row.message.strip_prefix("record `"))
            .filter(|_| row.code == "SPX-T309")
            .and_then(|rest| rest.split_once('`'));
        !carrier.is_some_and(|(name, _)| without.contains(name))
    });
}
