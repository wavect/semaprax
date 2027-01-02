//! Spellings a whole module decides, once every signature of the file is known.
//! Each rewrite applies only to source that the checker would otherwise refuse,
//! and yields ordinary source that `fmt` prints
//! (`docs/SOURCE-SPELLINGS-V1.md`):
//!
//! ```text
//! first([1, 2])            { let _o: Vec<i64> = vec_of<i64>(1, 2); first(_o) }
//! i < 3          (usize i) i < 3usize
//! low            (in i64)  i64_from_usize(low)
//! make().len()             { let _o: Vec<i64> = make(); vec_len<i64>(_o) }
//! width(s)       (a string) width(string_as_str(s))
//! v[i] = v[j];             let _v = v[j]; v = vec_set<i64>(v, i, _v);
//! fn f(n: i64) { n += 1; } let mut _n = n; _n = _n + 1;
//! let s: string = v[0];    let s: string = string_from_str(vec_str_at(v, 0usize));
//! f(Some(4))               f(Option<i64>::Some { value: 4 })
//! v[i - 1]       (i64 i)   vec_get<i64>(v, usize_from_i64(i - 1))
//! ```
//!
//! A `usize` is widened around a name, field or call only, so the arithmetic,
//! range and overflow checks of the program are the ones its source shows. An
//! index computed in `i64` is converted as a whole.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    BinaryOp, Expr, ExprKind, Function, LetSyntax, LexicalExitKind, Param, ParamMode, Program,
    Span, Statement, Type, TypeDeclarationKind, UnaryOp,
};
use crate::diagnostic::Diagnostic;

use super::{casts::is_scalar, lazy_run, list_syntax::vec_element, Parser};

// The parent names this file by a path, so its modules need one too.
#[path = "inferred/callees.rs"]
mod callees;
#[path = "inferred/cases.rs"]
mod cases;
#[path = "inferred/choices.rs"]
mod choices;
#[path = "inferred/conditional_repair.rs"]
mod conditional_repair;
#[path = "inferred/discard_order.rs"]
mod discard_order;
#[path = "inferred/ignored.rs"]
mod ignored;
#[path = "inferred/indexes.rs"]
mod indexes;
#[path = "inferred/outcomes.rs"]
mod outcomes;
#[path = "inferred/owner_arms.rs"]
pub(super) mod owner_arms;
#[path = "inferred/record_arms.rs"]
mod record_arms;
#[path = "inferred/record_outcomes.rs"]
pub(super) mod record_outcomes;
#[path = "inferred/text_copies.rs"]
mod text_copies;
#[path = "inferred/updates.rs"]
mod updates;

pub(super) fn binders(pattern: &crate::ast::MatchPattern) -> Vec<&str> {
    cases::binders(pattern)
}

/// Host reads whose one argument is the `str` of a path.
const HOST_PATHS: [&str; 2] = ["file_read_text", "file_status"];

/// Calls whose result borrows an argument, so an owner for that argument has to
/// enclose the call around them.
const VIEWS: [&str; 5] = [
    "string_as_str",
    "str_as_bytes",
    "vec_str_at",
    "vec_field",
    "bytes_as_slice",
];

/// Compiler functions with a `usize` result.
const SIZES: [&str; 11] = [
    "vec_len",
    "byte_len",
    "map_len",
    "args_len",
    "vec_capacity",
    "vec_row_len",
    "set_len",
    "stdout_write",
    "stderr_write",
    "stdout_append",
    "stderr_append",
];

struct Signature {
    bound_receiver: Option<usize>,
    type_parameters: Vec<String>,
    params: Vec<(ParamMode, Type)>,
    result: Type,
}

#[derive(Default)]
struct Scope {
    names: Vec<(String, Option<Type>)>,
    result: Option<Type>,
    /// The parameters that the function borrows.
    borrowed: BTreeSet<String>,
    /// The parameters that no `own` gives to the function.
    unmoved: BTreeSet<String>,
    /// The body, not a contract clause, is being read.
    body: bool,
}

impl Scope {
    fn get(&self, name: &str) -> Option<Option<&Type>> {
        let mut names = self.names.iter().rev();
        names
            .find(|(known, _)| known == name)
            .map(|(_, ty)| ty.as_ref())
    }
}

struct Pass<'a> {
    parser: &'a mut Parser,
    /// The functions of this file that one declaration describes; `None` for
    /// a name declared more than once.
    functions: BTreeMap<String, Option<Signature>>,
    option_hints: super::protocol_bounds::OptionHints,
    classes: callees::Classes,
    payloads: choices::Payloads,
    texts: text_copies::TextFields,
    stored: text_copies::StoredFields,
    outcomes: text_copies::StoredFields,
    cases: cases::Cases,
    owners: owner_arms::Owners,
    owning: BTreeSet<String>,
    generic_updates: BTreeMap<String, updates::FlatRecord>,
    /// The value that is read next is discarded.
    discarded: bool,
    scope: Scope,
}

impl Parser {
    pub(super) fn inferred_spellings(&mut self, program: &mut Program) -> Result<(), Diagnostic> {
        self.record_outcomes(program)?;
        let mut functions: BTreeMap<String, Option<Signature>> = BTreeMap::new();
        for function in &program.functions {
            let signature = Signature {
                bound_receiver: super::protocol_bounds::receiver(function),
                type_parameters: function
                    .type_parameters
                    .iter()
                    .map(|parameter| parameter.name.clone())
                    .collect(),
                params: function
                    .params
                    .iter()
                    .map(|param| (param.mode, param.ty.clone()))
                    .collect(),
                result: function.return_type.clone(),
            };
            functions
                .entry(function.name.clone())
                .and_modify(|known| *known = None)
                .or_insert(Some(signature));
        }
        conditional_repair::expand(program, &functions);
        let mut pass = Pass {
            parser: self,
            functions,
            option_hints: super::protocol_bounds::OptionHints::new(program),
            classes: callees::classes(program),
            payloads: choices::payloads(program),
            texts: text_copies::text_fields(program),
            stored: text_copies::stored_fields(program),
            outcomes: outcomes::outcome_fields(program),
            cases: cases::cases(program),
            owners: owner_arms::owners(program),
            owning: updates::owning_records(program),
            generic_updates: updates::flat_records(program),
            discarded: false,
            scope: Scope::default(),
        };
        for function in &mut program.functions {
            pass.function(function);
        }
        for declaration in &mut program.types {
            if let TypeDeclarationKind::Class { methods, .. } = &mut declaration.kind {
                for method in methods {
                    pass.function(method);
                }
            }
        }
        drop(pass);
        self.ignored_names(program);
        discard_order::settle(program);
        Ok(())
    }
}

/// Whether a body may assign `param`: the types whose name takes a whole new
/// value after `let mut`.
fn assignable(param: &Param) -> bool {
    match param.mode {
        ParamMode::Value => param.ty == Type::String || is_scalar(&param.ty),
        ParamMode::Own => {
            matches!(&param.ty, Type::Named { name, arguments }
            if !arguments.is_empty() && ["Vec", "Map", "Set"].contains(&name.as_str()))
                || param.ty == Type::StringMap
        }
        _ => false,
    }
}

/// A non-negative literal without a suffix.
fn plain(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Int(number) if number >= 0)
}

fn literal_only(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Int(_) => true,
        ExprKind::Unary { value, .. } => literal_only(value),
        ExprKind::Binary { left, right, .. } => literal_only(left) && literal_only(right),
        _ => false,
    }
}

pub(super) fn count(value: &mut Expr) {
    if let ExprKind::Int(number) = value.kind {
        if let Ok(number) = u64::try_from(number) {
            value.kind = ExprKind::Usize(number);
        }
    }
}

pub(super) fn take(value: &mut Expr) -> Expr {
    Expr {
        span: value.span,
        kind: std::mem::replace(&mut value.kind, ExprKind::Bool(false)),
    }
}

fn call(name: &str, argument: Expr) -> Expr {
    Expr {
        span: argument.span,
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments: Vec::new(),
            args: vec![argument],
        },
    }
}

/// `value as i64` around a `usize` name, field or call.
fn widen(value: &mut Expr) {
    // A block that named an owner around the call.
    if let ExprKind::Block { tail, .. } = &mut value.kind {
        return widen(tail);
    }
    if matches!(
        value.kind,
        ExprKind::Var(_) | ExprKind::Call { .. } | ExprKind::Project { .. } | ExprKind::If { .. }
    ) {
        *value = call("i64_from_usize", take(value));
    }
}

pub(super) fn binding(
    name: String,
    mutable: bool,
    declared: Option<Type>,
    value: Expr,
) -> Statement {
    let span = value.span;
    Statement::Let {
        syntax: LetSyntax::Authored,
        name,
        name_span: span,
        mutable,
        declared,
        value,
        span,
    }
}

pub(super) fn variable(name: &str, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Var(name.to_owned()),
        span,
    }
}

/// Whether `value` computes a new owner rather than naming a place.
fn fresh(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Call { name, .. } => !VIEWS.contains(&name.as_str()),
        ExprKind::VecConstructor { .. }
        | ExprKind::ConstructRecord { .. }
        | ExprKind::ConstructVariant { .. } => true,
        ExprKind::Try { operand } => fresh(operand),
        ExprKind::Block { statements, tail } => match (&tail.kind, statements.last()) {
            // `{"a": 1}`: the map leaves the block that builds it.
            (ExprKind::Var(built), _) => statements.iter().any(|statement| {
                matches!(statement, Statement::Let { name, value, .. } if name == built
                    && matches!(&value.kind, ExprKind::Call { name, .. } if name == "map_new"))
            }),
            // `teams[i].scores`: the vector leaves the copied row.
            (ExprKind::Project { base, .. }, Some(Statement::Let { name, .. })) => {
                matches!(&base.kind, ExprKind::Var(base) if base == name)
            }
            _ => fresh(tail),
        },
        _ => false,
    }
}

/// Whether reading `value` later cannot be observed.
fn settled(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Var(_)
        | ExprKind::Int(_)
        | ExprKind::Int32(_)
        | ExprKind::Uint32(_)
        | ExprKind::Uint8(_)
        | ExprKind::Usize(_)
        | ExprKind::Bool(_)
        | ExprKind::Char(_)
        | ExprKind::Float32(_)
        | ExprKind::Float64(_)
        | ExprKind::String(_)
        | ExprKind::BorrowedUtf8Literal(_) => true,
        ExprKind::Project { base, .. } => settled(base),
        ExprKind::Call { name, args, .. } => {
            matches!(name.as_str(), "string_as_str" | "str_as_bytes") && args.iter().all(settled)
        }
        _ => false,
    }
}

fn assigns(value: &Expr) -> bool {
    let mut found = false;
    value.visit_all_nodes(&mut |node| {
        if let ExprKind::Block { statements, .. } = &node.kind {
            found |= statements
                .iter()
                .any(|statement| matches!(statement, Statement::Assign { .. }));
        }
    });
    found
}

/// Whether `value` assigns a name that it does not bind itself, as the block of
/// `string_to_lower(text)` binds its result.
fn assigns_outside(value: &Expr) -> bool {
    let mut own = BTreeSet::new();
    let mut assigned = BTreeSet::new();
    value.visit_all_nodes(&mut |node| {
        if let ExprKind::Block { statements, .. } = &node.kind {
            for statement in statements {
                match statement {
                    Statement::Let { name, .. } => own.insert(name.clone()),
                    Statement::Assign { name, .. } => assigned.insert(name.clone()),
                    _ => false,
                };
            }
        }
    });
    assigned.iter().any(|name| !own.contains(name))
}

/// The computed owner of `string_as_str(owner)`, also inside `str_as_bytes`.
fn viewed(value: &mut Expr) -> Option<&mut Expr> {
    let ExprKind::Call { name, args, .. } = &mut value.kind else {
        return None;
    };
    match (name.as_str(), args.as_mut_slice()) {
        ("str_as_bytes", [view]) => viewed(view),
        ("string_as_str", [owner])
            if !matches!(owner.kind, ExprKind::Var(_) | ExprKind::Project { .. }) =>
        {
            Some(owner)
        }
        _ => None,
    }
}

/// Whether `value` reads the binding `name`.
fn reads(value: &Expr, name: &str) -> bool {
    let mut found = false;
    value.visit_all_nodes(&mut |node| {
        found |= matches!(&node.kind, ExprKind::Var(read) if read == name);
    });
    found
}

fn vector(element: Type) -> Type {
    Type::Named {
        name: "Vec".to_owned(),
        arguments: vec![element],
    }
}

/// How an argument gets the named owner its parameter needs.
enum Owner {
    /// `let _o: T = value;` and `_o`.
    Named(Type),
    /// `let _o = value;` and `string_as_str(_o)`.
    Text,
    /// `let _o = owner;` for the `owner` of an authored view.
    Viewed,
}

impl Pass<'_> {
    fn function(&mut self, function: &mut Function) {
        let copies = self.parameter_copies(function);
        self.scope = Scope::default();
        for param in &function.params {
            self.scope
                .names
                .push((param.name.clone(), Some(param.ty.clone())));
            if param.mode == ParamMode::Borrow {
                self.scope.borrowed.insert(param.name.clone());
            }
            if param.mode != ParamMode::Own {
                self.scope.unmoved.insert(param.name.clone());
            }
        }
        self.scope.result = Some(function.return_type.clone());
        for clause in &mut function.requires {
            self.value(clause, Some(&Type::Bool));
        }
        let outer = self.scope.names.len();
        self.scope
            .names
            .push(("result".to_owned(), Some(function.return_type.clone())));
        for clause in &mut function.ensures {
            self.value(clause, Some(&Type::Bool));
        }
        self.scope.names.truncate(outer);
        let result = function.return_type.clone();
        self.scope.body = true;
        self.value(&mut function.body, Some(&result));
        // A read that a rewrite made since is one of the copy, not of the
        // argument.
        for (param, copy) in copies {
            rename(&mut function.body, &param, &copy);
            let ExprKind::Block { statements, .. } = &mut function.body.kind else {
                continue;
            };
            let taken = statements.iter_mut().find_map(|statement| match statement {
                Statement::Let { name, value, .. } if *name == copy => Some(value),
                _ => None,
            });
            if let Some(value) = taken {
                rename(value, &copy, &param);
            }
        }
    }

    /// `let mut _n = n;` for each parameter the body assigns that is a scalar, a
    /// `string` or an `own` vector, map or set, which the copy takes. Contracts
    /// keep reading the parameter, which holds the argument. The names of each
    /// parameter and its copy.
    fn parameter_copies(&mut self, function: &mut Function) -> Vec<(String, String)> {
        let mut assigned = BTreeSet::new();
        function.body.visit_all_nodes(&mut |node| {
            if let ExprKind::Block { statements, .. } = &node.kind {
                for statement in statements {
                    if let Statement::Assign {
                        name, field: None, ..
                    } = statement
                    {
                        assigned.insert(name.clone());
                    }
                }
            }
        });
        let mut copies = Vec::new();
        let mut names = Vec::new();
        for param in &function.params {
            if !assigned.contains(&param.name)
                || !assignable(param)
                || !matches!(function.body.kind, ExprKind::Block { .. })
            {
                continue;
            }
            let copy = self.parser.discard_name();
            rename(&mut function.body, &param.name, &copy);
            let value = variable(&param.name, param.span);
            names.push((param.name.clone(), copy.clone()));
            copies.push(binding(copy, true, None, value));
        }
        if let ExprKind::Block { statements, .. } = &mut function.body.kind {
            statements.splice(0..0, copies);
        }
        names
    }

    /// The function `name` of this file, if it has no type parameters.
    fn signature(&self, name: &str) -> Option<&Signature> {
        match self.scope.get(name) {
            Some(_) => None,
            None => self
                .functions
                .get(name)?
                .as_ref()
                .filter(|known| known.type_parameters.is_empty()),
        }
    }

    /// Whether `name` is the compiler's, not this file's.
    fn builtin(&self, name: &str) -> bool {
        !self.functions.contains_key(name) && self.scope.get(name).is_none()
    }

    fn result_of(&self, name: &str, types: &[Type]) -> Option<Type> {
        if !self.builtin(name) {
            return self.signature(name).map(|known| known.result.clone());
        }
        if SIZES.contains(&name) || name.starts_with("usize_from_") {
            return Some(Type::Usize);
        }
        if name == "vec_get" {
            return types.first().cloned();
        }
        if name == "vec_cell" {
            return vec_element(types.first()?).cloned();
        }
        if Self::returns_view(name) {
            return Some(Type::Str);
        }
        if matches!(
            name,
            "vec_of"
                | "vec_new"
                | "vec_with_capacity"
                | "vec_push"
                | "vec_set"
                | "vec_pop"
                | "vec_sort_by"
                | "vec_update_field"
        ) {
            return types.first().cloned().map(vector);
        }
        if let Some(op) = crate::string_ops::by_name(name) {
            return Some(op.ast_return_type());
        }
        name.starts_with("i64_from_").then_some(Type::I64)
    }

    /// The parameter types of a call, as far as they are declared.
    fn expected(&self, name: &str, types: &[Type]) -> Vec<Option<Type>> {
        if let Some(params) = self.parameters(name, types) {
            return params;
        }
        if !self.builtin(name) {
            return Vec::new();
        }
        let element = types.first().cloned();
        match name {
            "vec_get" | "vec_str_at" | "vec_field" | "byte_get" => vec![None, Some(Type::Usize)],
            "vec_set" => vec![None, Some(Type::Usize), element],
            "vec_cell" => vec![None, Some(Type::Usize), Some(Type::Usize)],
            "vec_push" => vec![None, element],
            "vec_with_capacity" | "map_new" => vec![Some(Type::Usize)],
            // Without type arguments the map holds `i64` under texts.
            "map_set" | "map_get_or" | "map_has" | "map_remove" if types.len() == 2 => {
                let held = types.iter().map(|ty| Some(ty).filter(|ty| is_scalar(ty)));
                std::iter::once(None)
                    .chain(held.map(Option::<&Type>::cloned))
                    .collect()
            }
            _ => crate::string_ops::by_name(name).map_or_else(
                || callees::sizes(name, types),
                |op| {
                    let params = op.param_types().iter();
                    params
                        .map(|ty| match ty {
                            crate::hir::ResolvedType::I64 => Some(Type::I64),
                            crate::hir::ResolvedType::Usize => Some(Type::Usize),
                            _ => None,
                        })
                        .collect()
                },
            ),
        }
    }

    /// The borrowed owner types of a call's parameters.
    fn lent(&self, name: &str, types: &[Type], args: &[Expr]) -> Vec<Option<Type>> {
        if let Some(known) = self.signature(name) {
            let params = known.params.iter();
            return params
                .map(|(mode, ty)| {
                    let owner = matches!(ty, Type::Named { .. } | Type::Bytes | Type::StringMap);
                    (*mode == ParamMode::Borrow && owner).then(|| ty.clone())
                })
                .collect();
        }
        if let Some(lent) = self.lent_generic(name, types, args) {
            return lent;
        }
        let owner = |name: &str| {
            Some(Type::Named {
                name: name.to_owned(),
                arguments: types.to_vec(),
            })
        };
        if !self.builtin(name) {
            return Vec::new();
        }
        match (name, types.len()) {
            ("vec_len" | "vec_get", 1) => vec![owner("Vec")],
            ("map_len" | "map_get_or" | "map_has", 2) => vec![owner("Map")],
            _ => Vec::new(),
        }
    }

    /// Name the arguments that are only borrowed, in a block around the call.
    /// Every earlier argument that could be observed is named too, so
    /// evaluation stays left to right.
    fn owners(&mut self, value: &mut Expr) {
        let ExprKind::Call {
            name,
            type_arguments,
            args,
        } = &mut value.kind
        else {
            return;
        };
        if VIEWS.contains(&name.as_str()) {
            return;
        }
        let lent = self.lent(name, type_arguments, args);
        let mut params: Vec<_> = self
            .signature(name)
            .map_or_else(Vec::new, |known| known.params.clone());
        // The path of a host read is a view as well, where no function of
        // the file has that name: `file_read_text("data.txt")`.
        if HOST_PATHS.contains(&name.as_str()) && !self.functions.contains_key(name.as_str()) {
            params = vec![(ParamMode::Borrow, Type::Str)];
        }
        // Another file of the Project declares it (`project_records::views`).
        if params.is_empty() && self.builtin(name) {
            let views = self.parser.strings.imported.views(name);
            // The parameters that are no text have a type that asks for nothing.
            let known = |text: &bool| if *text { Type::Str } else { Type::SliceU8 };
            params = views
                .iter()
                .map(|text| (ParamMode::Borrow, known(text)))
                .collect();
        }
        let owners: Vec<Option<Owner>> = args
            .iter_mut()
            .enumerate()
            .map(|(index, argument)| {
                if let Some(Some(ty)) = lent.get(index) {
                    return fresh(argument).then(|| Owner::Named(ty.clone()));
                }
                if viewed(argument).is_some() {
                    return Some(Owner::Viewed);
                }
                // A name needs no owner of its own.
                let text = matches!(params.get(index), Some((_, Type::Str)))
                    && !matches!(argument.kind, ExprKind::String(_) | ExprKind::Var(_))
                    && self.certain(argument) == Some(Type::String);
                text.then_some(Owner::Text)
            })
            .collect();
        for (argument, (_, ty)) in args.iter_mut().zip(&params) {
            self.lend_text(argument, ty);
        }
        let Some(last) = owners.iter().rposition(Option::is_some) else {
            return;
        };
        let moved = args[..=last].iter().any(assigns_outside);
        if moved {
            return;
        }
        let mut statements = Vec::new();
        for (index, (argument, owner)) in args.iter_mut().zip(owners).take(last + 1).enumerate() {
            let span = argument.span;
            match owner {
                Some(Owner::Viewed) => {
                    if let Some(owner) = viewed(argument) {
                        let name = self.parser.discard_name();
                        let value = take(owner);
                        *owner = variable(&name, span);
                        statements.push(binding(name, false, None, value));
                    }
                }
                Some(Owner::Named(ty)) => {
                    let name = self.parser.discard_name();
                    let value = std::mem::replace(argument, variable(&name, span));
                    statements.push(binding(name, false, Some(ty), value));
                }
                Some(Owner::Text) => {
                    let name = self.parser.discard_name();
                    let view = call("string_as_str", variable(&name, span));
                    let value = std::mem::replace(argument, view);
                    statements.push(binding(name, false, None, value));
                }
                None if settled(argument) => {}
                None => {
                    let declared = params
                        .get(index)
                        .filter(|(mode, ty)| *mode != ParamMode::Borrow && *ty != Type::Str)
                        .map(|(_, ty)| ty.clone())
                        .filter(|ty| !matches!(ty, Type::SliceU8));
                    let name = self.parser.discard_name();
                    let value = std::mem::replace(argument, variable(&name, span));
                    statements.push(binding(name, false, declared, value));
                }
            }
        }
        if statements.is_empty() {
            return;
        }
        let span = value.span;
        *value = Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(take(value)),
            },
            span,
        };
    }

    /// `receiver.len()` and `.is_empty()` of a computed vector. A name whose
    /// vector type is spelled is rewritten while parsing.
    fn computed_length(&mut self, value: &mut Expr) {
        let span = value.span;
        let ExprKind::MethodCall {
            receiver,
            method,
            args,
            ..
        } = &mut value.kind
        else {
            return;
        };
        let empty = match method.as_str() {
            "len" => false,
            "is_empty" => true,
            _ => return,
        };
        if !args.is_empty() || matches!(receiver.kind, ExprKind::Var(_)) {
            return;
        }
        let Some(ty) = self.certain(receiver) else {
            return;
        };
        let Some(element) = vec_element(&ty).cloned() else {
            return;
        };
        let mut statements = Vec::new();
        let mut vector = take(receiver);
        if fresh(&vector) {
            let name = self.parser.discard_name();
            let owned = std::mem::replace(&mut vector, variable(&name, span));
            statements.push(binding(name, false, Some(ty), owned));
        }
        let mut length = call(crate::vec_ops::LEN_NAME, vector);
        if let ExprKind::Call { type_arguments, .. } = &mut length.kind {
            type_arguments.push(element);
        }
        length.span = span;
        if empty {
            let zero = Expr {
                kind: ExprKind::Usize(0),
                span,
            };
            length = lazy_run::pair(length, BinaryOp::Eq, zero);
        }
        *value = if statements.is_empty() {
            length
        } else {
            Expr {
                kind: ExprKind::Block {
                    statements,
                    tail: Box::new(length),
                },
                span,
            }
        };
    }

    /// The statements that `v = vec_set<T>(v, index, element)` needs first when
    /// `index` or `element` reads `v`, which the call has already taken. They
    /// keep the order of the call: the index, then the element, then the write.
    fn element_write(&mut self, statement: &mut Statement) -> Vec<Statement> {
        let mut first = Vec::new();
        let Statement::Assign {
            name,
            field: None,
            value,
            ..
        } = statement
        else {
            return first;
        };
        let ExprKind::Call {
            name: callee,
            type_arguments,
            args,
        } = &mut value.kind
        else {
            return first;
        };
        let ([element], [vector, index, written]) = (type_arguments.as_slice(), &mut args[..])
        else {
            return first;
        };
        if callee != "vec_set"
            || !self.builtin("vec_set")
            || !matches!(&vector.kind, ExprKind::Var(taken) if taken == name)
            || !(is_scalar(element)
                || matches!(element, Type::Named { arguments, .. } if arguments.is_empty()))
        {
            return first;
        }
        let late = reads(written, name);
        if !late && !reads(index, name) {
            return first;
        }
        let mut bind = |parser: &mut Parser, value: &mut Expr, declared| {
            let copy = parser.discard_name();
            let value_span = value.span;
            let value = std::mem::replace(value, variable(&copy, value_span));
            first.push(binding(copy, false, declared, value));
        };
        if !settled(index) || assigns(written) {
            bind(self.parser, index, None);
        }
        if late {
            bind(self.parser, written, Some(element.clone()));
        }
        first
    }

    /// `v = vec_push<T>(v, w.pop());` takes `v` first, and a call that holds a
    /// vector cannot run the assignment to another one inside: every argument
    /// up to the last such one is computed before the call.
    fn taken_first(&mut self, statement: &mut Statement, first: &mut Vec<Statement>) {
        let Statement::Assign {
            name,
            field: None,
            value,
            ..
        } = statement
        else {
            return;
        };
        let ExprKind::Call { args, .. } = &mut value.kind else {
            return;
        };
        if !matches!(args.first(), Some(Expr { kind: ExprKind::Var(held), .. }) if held == name) {
            return;
        }
        let takes = super::method_calls::taken::takes;
        let Some(last) = args.iter().rposition(takes) else {
            return;
        };
        for argument in &mut args[1..=last] {
            let fixed = !matches!(argument.kind, ExprKind::Var(_)) && settled(argument);
            if !fixed {
                let copy = self.parser.discard_name();
                let place = variable(&copy, argument.span);
                let value = std::mem::replace(argument, place);
                first.push(binding(copy, false, None, value));
            }
        }
    }

    /// The type `value` certainly has from the declarations in scope.
    fn certain(&self, value: &Expr) -> Option<Type> {
        Some(match &value.kind {
            ExprKind::Int(_) => Type::I64,
            ExprKind::Int32(_) => Type::I32,
            ExprKind::Uint32(_) => Type::U32,
            ExprKind::Uint8(_) => Type::U8,
            ExprKind::Usize(_) => Type::Usize,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Char(_) => Type::Char,
            ExprKind::Float32(_) => Type::F32,
            ExprKind::Float64(_) => Type::F64,
            ExprKind::String(_) => Type::String,
            ExprKind::BorrowedUtf8Literal(_) => Type::Str,
            ExprKind::Var(name) => return self.scope.get(name)?.cloned(),
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } => {
                if let Some(ty) = self.parser.row_field_type(value) {
                    return Some(ty);
                }
                return match crate::map_ops::by_name(name).filter(|_| self.builtin(name)) {
                    Some(op) => Self::map_result(op, type_arguments),
                    None => self.result_of(name, type_arguments),
                };
            }
            ExprKind::Unary {
                op: UnaryOp::Neg,
                value,
            } => return self.certain(value),
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => {
                    return self.certain(left).or_else(|| self.certain(right))
                }
                _ => Type::Bool,
            },
            ExprKind::Block { statements, tail } => {
                return match super::method_calls::taken::taken(value) {
                    Some((_, element)) => Some(element.clone()),
                    None => owner_arms::made_type(statements, tail)
                        .cloned()
                        .or_else(|| self.certain(tail)),
                }
            }
            // `m[key]` is a test for the key around the read.
            ExprKind::If { .. } => return super::map_syntax::read_type(value).cloned(),
            ExprKind::VecConstructor { element, .. } => vector(element.clone()),
            ExprKind::ConstructRecord {
                type_name,
                type_arguments,
                ..
            } => Type::Named {
                name: type_name.clone(),
                arguments: type_arguments.clone(),
            },
            ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                ..
            } => return self.constructed_case(type_name, type_arguments),
            ExprKind::Project { base, field, .. } => {
                return self
                    .lent_field(base, field)
                    .or_else(|| self.stored_scalar(base, field))
            }
            _ => return None,
        })
    }

    /// Rewrite `value` where source declares it to be `expected`.
    fn value(&mut self, value: &mut Expr, expected: Option<&Type>) {
        let discarded = std::mem::take(&mut self.discarded);
        self.bare_case(value);
        self.short_outcome(value, expected);
        self.record_arms(value);
        self.flag_branches(value);
        self.children(value, expected);
        self.updated_reads(value);
        if discarded {
            self.owner_statement(value);
        } else {
            self.owner_value(value, expected);
        }
        self.computed_length(value);
        match expected {
            Some(Type::Usize) => count(value),
            Some(Type::I64) if self.certain(value) == Some(Type::Usize) => widen(value),
            Some(Type::String) => self.copy_text(value),
            _ => {}
        }
    }

    fn operands(
        &mut self,
        op: BinaryOp,
        left: &mut Expr,
        right: &mut Expr,
        expected: Option<&Type>,
    ) {
        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            self.value(left, Some(&Type::Bool));
            self.value(right, Some(&Type::Bool));
            return;
        }
        self.value(left, None);
        self.value(right, None);
        let arithmetic = matches!(
            op,
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem
        );
        if arithmetic
            && expected == Some(&Type::Usize)
            && !self.counts_in_i64(left)
            && !self.counts_in_i64(right)
        {
            count(left);
            count(right);
        }
        let types = (self.certain(left), self.certain(right));
        match types {
            (Some(Type::Usize), _) if plain(right) => count(right),
            (_, Some(Type::Usize)) if plain(left) => count(left),
            (Some(Type::Usize), Some(Type::I64)) if !literal_only(right) => widen(left),
            (Some(Type::I64), Some(Type::Usize)) if !literal_only(left) => widen(right),
            (Some(Type::Str), _) if super::text_operands::compares(op) => self.lend_compared(right),
            (_, Some(Type::Str)) if super::text_operands::compares(op) => self.lend_compared(left),
            _ => {}
        }
    }

    fn children(&mut self, value: &mut Expr, expected: Option<&Type>) {
        let result = self.scope.result.clone();
        match &mut value.kind {
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } => {
                // Make a bound call explicit only when the lexical argument
                // already determines the type. Verification checks every argument.
                if type_arguments.is_empty() && self.scope.get(name).is_none() {
                    let receiver = self
                        .functions
                        .get(name)
                        .and_then(Option::as_ref)
                        .and_then(|signature| signature.bound_receiver);
                    if let Some(ty) = receiver
                        .and_then(|index| args.get(index))
                        .and_then(|argument| self.certain(argument))
                    {
                        type_arguments.push(ty);
                    }
                }
                if let [input, Expr {
                    kind: ExprKind::Var(target),
                    ..
                }] = args.as_mut_slice()
                {
                    if let Some(ty) = self.option_hints.expected(name, target) {
                        if self.scope.get(name).is_none() && self.scope.get(target).is_none() {
                            self.short_outcome(input, Some(&ty));
                        }
                    }
                }
                let params = self.expected(name, type_arguments);
                let format = *name == crate::literal_format::NAME && self.builtin(name);
                let joins = *name == super::string_plus::CONCAT && self.builtin(name);
                for (index, argument) in args.iter_mut().enumerate() {
                    // A field of a template takes a text of its own, also as
                    // the value of each branch, and so does a join.
                    let declared = if joins || format && index > 0 {
                        Some(&Type::String)
                    } else {
                        params.get(index).and_then(Option::as_ref)
                    };
                    self.value(argument, declared);
                }
                self.indexes(name, args);
                self.own_copy(value);
                self.owners(value);
            }
            ExprKind::Binary { op, left, right } => self.operands(*op, left, right, expected),
            ExprKind::Block { statements, tail } => {
                let outer = self.scope.names.len();
                let mut next = 0;
                while next < statements.len() {
                    self.statement(&mut statements[next]);
                    let mut first = self.element_write(&mut statements[next]);
                    if let Statement::Let { value, .. } | Statement::Assign { value, .. } =
                        &mut statements[next]
                    {
                        first.extend(Self::lifted(value));
                    }
                    self.taken_first(&mut statements[next], &mut first);
                    let added = first.len();
                    statements.splice(next..next, first);
                    next += added + 1;
                }
                self.value(tail, expected);
                statements.extend(Self::lifted(tail));
                self.scope.names.truncate(outer);
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.value(condition, Some(&Type::Bool));
                self.value(then_branch, expected);
                self.value(else_branch, expected);
            }
            ExprKind::Match {
                mode,
                scrutinee,
                arms,
            } => {
                self.value(scrutinee, None);
                let matched = self.certain(scrutinee);
                self.bare_arms(matched.as_ref(), arms);
                self.owner_cases(mode, scrutinee, arms);
                for arm in arms {
                    let outer = self.scope.names.len();
                    let every = cases::binders(&arm.pattern).into_iter();
                    let every = every.map(|name| (name.to_owned(), None));
                    self.scope.names.extend(every);
                    let bound = self.bound(*mode, matched.as_ref(), &arm.pattern);
                    let texts = text_copies::shared(&bound);
                    self.scope.names.extend(bound);
                    self.scope.names.extend(texts);
                    let lent = self.lent_texts(*mode, &arm.pattern);
                    self.scope.names.extend(lent);
                    if let Some(guard) = &mut arm.guard {
                        self.value(guard, Some(&Type::Bool));
                    }
                    self.value(&mut arm.value, expected);
                    self.scope.names.truncate(outer);
                }
            }
            ExprKind::LexicalExit { kind, value } => {
                if let Some(value) = value {
                    let returned = matches!(kind, LexicalExitKind::Return);
                    self.value(value, result.as_ref().filter(|_| returned));
                }
            }
            ExprKind::Closure {
                params,
                return_type,
                body,
                ..
            } => {
                let outer = self.scope.names.len();
                for param in params.iter() {
                    self.scope
                        .names
                        .push((param.name.clone(), Some(param.ty.clone())));
                }
                self.scope.result = Some(return_type.clone());
                self.value(body, Some(return_type));
                self.scope.result = result;
                self.scope.names.truncate(outer);
            }
            ExprKind::Unary { op, value } => {
                let passed = expected.filter(|_| *op == UnaryOp::Neg);
                // A negated literal keeps its type.
                if !plain(value) {
                    self.value(value, passed);
                }
            }
            ExprKind::VecConstructor { .. } => self.listed(value),
            ExprKind::MethodCall { .. } => self.method_call(value),
            ExprKind::ConstructRecord { .. }
            | ExprKind::ConstructVariant { .. }
            | ExprKind::UpdateRecord { .. } => self.constructed(value),
            _ => each_child(value, &mut |child| self.value(child, None)),
        }
    }

    fn statement(&mut self, statement: &mut Statement) {
        let lent = matches!(statement, Statement::ForBorrow { .. });
        match statement {
            Statement::Let {
                syntax,
                name,
                declared,
                value,
                ..
            } => {
                self.discarded = *syntax == LetSyntax::ExpressionStatement;
                // A text of a node that a branch gives is copied, as another
                // branch gives a text of its own.
                let copied = declared.is_none() && self.gives_node_text(value);
                let owned = copied.then_some(Type::String);
                self.value(value, declared.as_ref().or(owned.as_ref()));
                let ty = declared.clone().or_else(|| self.chosen(value));
                self.scope.names.push((name.clone(), ty));
            }
            Statement::Assign {
                name, field, value, ..
            } => {
                let ty = match field {
                    None => self.scope.get(name).flatten().cloned(),
                    Some(_) => None,
                };
                self.value(value, ty.as_ref());
                if ty == Some(Type::Usize) {
                    self.counted(value);
                }
            }
            Statement::Unsafe { body, .. } => self.value(body, None),
            Statement::While {
                condition, body, ..
            } => {
                self.value(condition, Some(&Type::Bool));
                self.value(body, None);
            }
            Statement::For {
                item, values, body, ..
            }
            | Statement::ForOwn {
                item, values, body, ..
            }
            | Statement::ForBorrow {
                item, values, body, ..
            } => {
                self.value(values, None);
                let outer = self.scope.names.len();
                let element = self
                    .certain(values)
                    .and_then(|ty| vec_element(&ty).cloned());
                self.scope.names.push((item.clone(), element));
                if lent {
                    self.lend_fields(item);
                }
                self.value(body, None);
                self.scope.names.truncate(outer);
            }
        }
    }
}

/// Every expression of `statement`, in source order.
pub(super) fn each_statement_child(statement: &mut Statement, visit: &mut dyn FnMut(&mut Expr)) {
    match statement {
        Statement::Let { value, .. } | Statement::Assign { value, .. } => visit(value),
        Statement::Unsafe { body, .. } => visit(body),
        Statement::While {
            condition: head,
            body,
            ..
        }
        | Statement::For {
            values: head, body, ..
        }
        | Statement::ForBorrow {
            values: head, body, ..
        }
        | Statement::ForOwn {
            values: head, body, ..
        } => {
            visit(head);
            visit(body);
        }
    }
}

/// Every child expression of `value`, in source order.
pub(super) fn each_child(value: &mut Expr, visit: &mut dyn FnMut(&mut Expr)) {
    match &mut value.kind {
        ExprKind::Call { args, .. } | ExprKind::SuperMethod { args, .. } => {
            args.iter_mut().for_each(visit);
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            visit(receiver);
            args.iter_mut().for_each(visit);
        }
        ExprKind::Block { statements, tail } => {
            for statement in statements {
                each_statement_child(statement, visit);
            }
            visit(tail);
        }
        ExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            visit(condition);
            visit(then_branch);
            visit(else_branch);
        }
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            visit(scrutinee);
            for arm in arms {
                if let Some(guard) = &mut arm.guard {
                    visit(guard);
                }
                visit(&mut arm.value);
            }
        }
        ExprKind::Binary { left, right, .. } => {
            visit(left);
            visit(right);
        }
        ExprKind::LexicalExit { value, .. } => {
            if let Some(value) = value {
                visit(value);
            }
        }
        ExprKind::VecConstructor { value: child, .. }
        | ExprKind::Closure { body: child, .. }
        | ExprKind::Unary { value: child, .. }
        | ExprKind::Try { operand: child }
        | ExprKind::Project { base: child, .. }
        | ExprKind::Yield { request: child } => visit(child),
        ExprKind::ConstructRecord { fields, .. } | ExprKind::ConstructVariant { fields, .. } => {
            fields.iter_mut().for_each(|field| visit(&mut field.value));
        }
        ExprKind::UpdateRecord { base, fields } => {
            visit(base);
            fields.iter_mut().for_each(|field| visit(&mut field.value));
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

/// Every read and assignment of `from` in `value` becomes one of `to`. A
/// closure that declares `from` again keeps its own.
pub(super) fn rename(value: &mut Expr, from: &str, to: &str) {
    match &mut value.kind {
        ExprKind::Var(name) if name == from => to.clone_into(name),
        ExprKind::Closure { params, .. } if params.iter().any(|param| param.name == from) => return,
        ExprKind::Block { statements, .. } => {
            for statement in statements {
                if let Statement::Assign { name, .. } = statement {
                    if name == from {
                        to.clone_into(name);
                    }
                }
            }
        }
        _ => {}
    }
    each_child(value, &mut |child| rename(child, from, to));
}
