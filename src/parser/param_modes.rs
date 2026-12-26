//! A parameter mode that is not written is chosen from the body (#3052).
//!
//! A parameter whose type owns data is `own` where the body gives the value or
//! a part of it away, and `borrow` otherwise; `str` and `Slice<u8>` are always
//! `borrow`. The choice is written into the tokens of the file, which are then
//! parsed again, so the program is exactly that of the explicit spelling and
//! canonical text prints the mode. A `match` without a mode on such a parameter
//! gets the mode that admits its arms the same way.
//!
//! A written mode is untouched, and so are types that own nothing, a bare
//! `Bytes`, types that mention a type parameter and signatures without a body. A choice can only
//! be refused, never silent: a move or a borrow that does not fit is one of
//! the ordinary ownership errors of the chosen mode (`SPX-O101`, `SPX-O102`,
//! `SPX-O104`).

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    Expr, ExprKind, Function, MatchArm, MatchMode, MatchPattern, ParamMode, Program, Span,
    Statement, Type, TypeDeclaration, TypeDeclarationKind,
};
use crate::lexer::{Token, TokenKind};

use super::casts::is_scalar;
use super::inferred::owner_arms::holds_text;
use super::project_records::Imported;

/// One word to write into the file: after the `:` of the parameter at
/// `at`, or after the `match` there.
pub(super) struct Edit {
    at: usize,
    parameter: bool,
    word: &'static str,
}

/// Whether a declared type refers to itself; its values are then immutable
/// nodes that are copied.
pub(super) fn recursive(declaration: &TypeDeclaration) -> bool {
    fn names(ty: &Type, name: &str) -> bool {
        matches!(ty, Type::Named { name: named, arguments }
            if named == name || arguments.iter().any(|argument| names(argument, name)))
    }
    match &declaration.kind {
        TypeDeclarationKind::Variant { cases } => cases
            .iter()
            .flat_map(|case| &case.fields)
            .any(|field| names(&field.ty, &declaration.name)),
        _ => false,
    }
}

#[derive(Clone, Copy)]
struct Types<'a> {
    declared: &'a [TypeDeclaration],
    imported: Option<&'a Imported>,
}

impl Types<'_> {
    /// Whether a value of `ty` owns data, so that a parameter has a mode. A
    /// `string` has none: it is copied where it is used again.
    fn owns(&self, ty: &Type, seen: &mut BTreeSet<String>) -> bool {
        let (name, arguments) = match ty {
            Type::Bytes | Type::StringMap => return true,
            Type::Named { name, arguments } => (name.as_str(), arguments),
            _ => return false,
        };
        let held = |types: &Self, ty: &Type, seen: &mut BTreeSet<String>| {
            *ty == Type::String || types.owns(ty, seen)
        };
        if let Some(declaration) = self.declared.iter().find(|item| item.name == name) {
            if recursive(declaration) || !seen.insert(name.to_owned()) {
                return false;
            }
            let found = match &declaration.kind {
                TypeDeclarationKind::Record { fields }
                | TypeDeclarationKind::Class { fields, .. } => {
                    fields.iter().any(|field| held(self, &field.ty, seen))
                }
                TypeDeclarationKind::Variant { cases } => cases
                    .iter()
                    .flat_map(|case| &case.fields)
                    .any(|field| held(self, &field.ty, seen)),
                TypeDeclarationKind::Resource { .. } => false,
            };
            seen.remove(name);
            return found;
        }
        match name {
            "Vec" | "Map" | "Set" | "Box" => !arguments.is_empty(),
            "Option" | "Result" => arguments.iter().any(|ty| held(self, ty, seen)),
            _ => self.imported.is_some_and(|imported| imported.owns(name)),
        }
    }

    fn owning(&self, ty: &Type) -> bool {
        self.owns(ty, &mut BTreeSet::new())
    }

    fn field(&self, ty: &Type, field: &str) -> Option<Type> {
        let Type::Named { name, .. } = ty else {
            return None;
        };
        if let Some(declaration) = self.declared.iter().find(|item| &item.name == name) {
            let (TypeDeclarationKind::Record { fields }
            | TypeDeclarationKind::Class { fields, .. }) = &declaration.kind
            else {
                return None;
            };
            let found = fields.iter().find(|known| known.name == field);
            return found.map(|known| known.ty.clone());
        }
        let imported = self.imported?;
        if let Some(list) = imported.list(name, field) {
            return Some(list.clone());
        }
        let mut words = imported.words(name);
        let (_, word) = words.find(|(known, _)| *known == field)?;
        Some(super::string_plus::word_type(word))
    }

    /// The type of the payload `field` of `case` of a matched `ty`.
    fn payload(&self, ty: &Type, case: &str, field: &str) -> Option<Type> {
        let Type::Named { name, arguments } = ty else {
            return None;
        };
        if let Some(declaration) = self.declared.iter().find(|item| &item.name == name) {
            let TypeDeclarationKind::Variant { cases } = &declaration.kind else {
                return None;
            };
            let case = cases.iter().find(|known| known.name == case)?;
            let found = case.fields.iter().find(|known| known.name == field);
            return found.map(|known| known.ty.clone());
        }
        match (name.as_str(), case) {
            ("Option" | "Result", "Some" | "Ok") => arguments.first().cloned(),
            ("Result", "Err") => arguments.get(1).cloned(),
            _ => None,
        }
    }
}

/// What the functions of a file take by `own`.
#[derive(Default)]
struct Signatures {
    /// `None` for a name declared more than once.
    functions: BTreeMap<String, Option<(Vec<bool>, Type)>>,
    /// By method name, over all classes, with `self` first.
    methods: BTreeMap<String, Vec<bool>>,
}

fn bodies(program: &Program) -> impl Iterator<Item = (bool, &Function)> {
    let free = program.functions.iter().map(|function| (false, function));
    let methods = program
        .types
        .iter()
        .flat_map(|declaration| match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        });
    free.chain(methods.map(|function| (true, function)))
}

fn signatures(program: &Program) -> Signatures {
    let mut found = Signatures::default();
    for (method, function) in bodies(program) {
        let own = function
            .params
            .iter()
            .map(|param| param.mode == ParamMode::Own)
            .collect::<Vec<_>>();
        if method {
            let known = found.methods.entry(function.name.clone()).or_default();
            known.resize(known.len().max(own.len()), false);
            for (known, own) in known.iter_mut().zip(own) {
                *known |= own;
            }
        } else {
            found
                .functions
                .entry(function.name.clone())
                .and_modify(|known| *known = None)
                .or_insert(Some((own, function.return_type.clone())));
        }
    }
    found
}

/// Whether a compiler operation takes argument `index` by value.
fn consumed(name: &str, index: usize) -> bool {
    use crate::hir::OwnershipMode;
    if let Some(op) = crate::vec_ops::by_name(name) {
        let params = crate::vec_ops::ast_params_with_owned_element(op, &Type::Bytes, true);
        return params
            .get(index)
            .is_some_and(|param| param.mode == ParamMode::Own);
    }
    if let Some(op) = crate::map_ops::by_name(name) {
        let arguments = if op.is_set() {
            vec![Type::I64]
        } else {
            vec![Type::String, Type::I64]
        };
        return op.ast_signature(&arguments).is_some_and(|(params, _)| {
            params
                .get(index)
                .is_some_and(|param| param.mode == ParamMode::Own)
        });
    }
    if let Some(op) = crate::string_ops::by_name(name) {
        let params = crate::string_ops::ast_params(op);
        return params
            .get(index)
            .is_some_and(|param| param.mode == ParamMode::Own);
    }
    if let Some(op) = crate::byte_ops::by_name(name) {
        return op.param_ownership(index) == OwnershipMode::Own;
    }
    if crate::box_ops::by_name(name).is_some() {
        return matches!(name, "box_new" | "box_into_inner");
    }
    index == 0 && crate::iterator_ops::by_name(name).is_some()
}

/// A place rooted at a parameter, or at a name for one.
struct Place {
    /// The index into `Walk::given`.
    root: usize,
    whole: bool,
    ty: Option<Type>,
    /// A field written here, not a name for one: reading a text copies it.
    field: bool,
}

struct Walk<'a> {
    types: Types<'a>,
    signatures: &'a Signatures,
    result: &'a Type,
    /// Names for a parameter or a part of one; `None` hides an outer name.
    names: Vec<(String, Option<(usize, bool, Option<Type>)>)>,
    /// Where each root is first given away, and how.
    given: Vec<Option<(Span, String)>>,
    /// The `match`es without a mode that need one.
    matches: Vec<(Span, &'static str)>,
}

/// The value `why` takes is the result of the function.
const RETURNS: &str = "returns it";

impl Walk<'_> {
    fn place(&self, value: &Expr) -> Option<Place> {
        match &value.kind {
            ExprKind::Var(name) => {
                let mut names = self.names.iter().rev();
                let (root, whole, ty) = names.find(|(known, _)| known == name)?.1.clone()?;
                Some(Place {
                    root,
                    whole,
                    ty,
                    field: false,
                })
            }
            ExprKind::Project { base, field, .. } => {
                let base = self.place(base)?;
                let ty = base.ty.as_ref().and_then(|ty| self.types.field(ty, field));
                Some(Place {
                    root: base.root,
                    whole: false,
                    ty,
                    field: true,
                })
            }
            _ => None,
        }
    }

    fn give(&mut self, place: &Place, span: Span, why: &str) {
        let moves = place.whole
            || match &place.ty {
                Some(Type::String) => !place.field,
                Some(ty) => self.types.owning(ty),
                None => false,
            };
        if moves && self.given[place.root].is_none() {
            self.given[place.root] = Some((span, why.to_owned()));
        }
    }

    /// Read `value`; with `why`, its value is taken.
    fn walk(&mut self, value: &Expr, why: Option<&str>) {
        match &value.kind {
            ExprKind::Var(_) | ExprKind::Project { .. } => {
                if let Some(place) = self.place(value) {
                    if let Some(why) = why {
                        self.give(&place, value.span, why);
                    }
                } else if let ExprKind::Project { base, .. } = &value.kind {
                    self.walk(base, None);
                }
            }
            ExprKind::Block { statements, tail } => {
                let outer = self.names.len();
                for statement in statements {
                    self.statement(statement);
                }
                self.walk(tail, why);
                self.names.truncate(outer);
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.walk(condition, None);
                self.walk(then_branch, why);
                self.walk(else_branch, why);
            }
            ExprKind::Match {
                mode,
                scrutinee,
                arms,
            } => self.matched(value.span, *mode, scrutinee, arms, why),
            ExprKind::LexicalExit { value, .. } => {
                if let Some(value) = value {
                    self.walk(value, Some(RETURNS));
                }
            }
            ExprKind::Call { name, args, .. } => {
                for (index, arg) in args.iter().enumerate() {
                    let owns = match self.signatures.functions.get(name) {
                        Some(Some((own, _))) => own.get(index) == Some(&true),
                        Some(None) => false,
                        None => consumed(name, index),
                    };
                    let why = owns.then(|| format!("passes it to `{name}`"));
                    self.walk(arg, why.as_deref());
                }
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
                ..
            } => {
                self.walk(receiver, None);
                for (index, arg) in args.iter().enumerate() {
                    let own = self.signatures.methods.get(method);
                    let owns = own.and_then(|own| own.get(index + 1)) == Some(&true);
                    let why = owns.then(|| format!("passes it to `{method}`"));
                    self.walk(arg, why.as_deref());
                }
            }
            ExprKind::SuperMethod { args, .. } => {
                args.iter().for_each(|arg| self.walk(arg, None));
            }
            ExprKind::ConstructRecord { fields, .. }
            | ExprKind::ConstructVariant { fields, .. } => {
                for field in fields {
                    self.walk(&field.value, Some("stores it"));
                }
            }
            ExprKind::UpdateRecord { base, fields } => {
                self.walk(base, Some("updates it"));
                for field in fields {
                    self.walk(&field.value, Some("stores it"));
                }
            }
            ExprKind::Try { operand } => self.walk(operand, Some("takes it apart with `?`")),
            ExprKind::Yield { request } => self.walk(request, Some("yields it")),
            ExprKind::VecConstructor { value, .. } => self.walk(value, why),
            ExprKind::Closure { body, .. } => self.walk(body, None),
            ExprKind::Unary { value, .. } => self.walk(value, None),
            ExprKind::Binary { left, right, .. } => {
                self.walk(left, None);
                self.walk(right, None);
            }
            _ => {}
        }
    }

    fn statement(&mut self, statement: &Statement) {
        match statement {
            Statement::Let { name, value, .. } => {
                let place = self.place(value);
                match &place {
                    // A name the parser made only stands for the place.
                    Some(place)
                        if place.whole
                            && !name.starts_with('_')
                            && value.span.start < value.span.end =>
                    {
                        self.give(place, value.span, &format!("binds it to `{name}`"));
                    }
                    Some(_) => {}
                    None => self.walk(value, Some("binds it")),
                }
                let alias = place.map(|place| (place.root, place.whole, place.ty));
                self.names.push((name.clone(), alias));
            }
            Statement::Assign {
                name, value, span, ..
            } => {
                let mut names = self.names.iter().rev();
                let target = names
                    .find(|(known, _)| known == name)
                    .and_then(|(_, alias)| alias.as_ref())
                    .map(|(root, ..)| *root);
                if let Some(root) = target {
                    self.given[root].get_or_insert((*span, "changes it".to_owned()));
                }
                self.walk(value, Some("assigns it"));
            }
            Statement::Unsafe { body, .. } => self.walk(body, None),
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
            } => {
                self.walk(head, None);
                self.walk(body, None);
            }
            Statement::ForOwn {
                values: head, body, ..
            } => {
                self.walk(head, Some("consumes it with `for`"));
                self.walk(body, None);
            }
        }
    }

    /// Bind the payloads of `pattern` as parts of `root`.
    fn bind(&mut self, pattern: &MatchPattern, matched: Option<&Type>, root: usize) {
        match pattern {
            MatchPattern::Variant {
                case_name, fields, ..
            } => {
                for field in fields {
                    let ty = matched.and_then(|ty| self.types.payload(ty, case_name, &field.name));
                    self.names
                        .push((field.binding.clone(), Some((root, false, ty))));
                }
            }
            MatchPattern::Binding { name, .. } => {
                let alias = (root, true, matched.cloned());
                self.names.push((name.clone(), Some(alias)));
            }
            _ => {}
        }
    }

    fn arms(
        &mut self,
        arms: &[MatchArm],
        scrutinee: Option<&Place>,
        root: usize,
        why: Option<&str>,
    ) {
        for arm in arms {
            let outer = self.names.len();
            if let Some(place) = scrutinee {
                self.bind(&arm.pattern, place.ty.as_ref(), root);
            }
            if let Some(guard) = &arm.guard {
                self.walk(guard, None);
            }
            self.walk(&arm.value, why);
            self.names.truncate(outer);
        }
    }

    /// Whether an arm of a borrowed `match` can yield `value`: only a scalar.
    fn scalar(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::String(_)
            | ExprKind::ConstructRecord { .. }
            | ExprKind::ConstructVariant { .. } => false,
            ExprKind::Var(_) | ExprKind::Project { .. } => self
                .place(value)
                .is_none_or(|place| place.ty.as_ref().is_none_or(is_scalar)),
            ExprKind::Call { name, .. } => match self.signatures.functions.get(name) {
                Some(Some((_, result))) => is_scalar(result),
                _ => !matches!(
                    name.as_str(),
                    "string_concat"
                        | "string_from_str"
                        | "string_from_i64"
                        | "string_from_char"
                        | "string_format"
                        | "string_take"
                        | "vec_new"
                        | "vec_of"
                ),
            },
            ExprKind::Block { tail, .. } => self.scalar(tail),
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => self.scalar(then_branch) && self.scalar(else_branch),
            _ => true,
        }
    }

    fn matched(
        &mut self,
        span: Span,
        mode: MatchMode,
        scrutinee: &Expr,
        arms: &[MatchArm],
        why: Option<&str>,
    ) {
        let Some(place) = self.place(scrutinee) else {
            self.walk(scrutinee, None);
            self.arms(arms, None, 0, why);
            return;
        };
        let root = place.root;
        let value = mode == MatchMode::Value && place.whole;
        if !value || place.ty.as_ref().is_none_or(|ty| !self.types.owning(ty)) {
            if mode == MatchMode::Own {
                self.give(&place, scrutinee.span, "matches it with `match own`");
            }
            self.arms(arms, Some(&place), root, why);
            return;
        }
        // The last `_` of a `match` on a variant that holds texts, and what its
        // arms yield, are settled with the mode (`owner_arms`).
        let settled = matches!(&place.ty, Some(Type::Named { name, .. })
            if self.types.declared.iter().any(|item| item.name == *name && holds_text(item)));
        let variants = arms.iter().enumerate().all(|(index, arm)| {
            let rest = matches!(arm.pattern, MatchPattern::Wildcard { .. });
            arm.guard.is_none()
                && (matches!(arm.pattern, MatchPattern::Variant { .. })
                    || settled && rest && index + 1 == arms.len())
        });
        // The arms give their payloads to a root of their own first.
        let payloads = self.given.len();
        self.given.push(None);
        self.arms(arms, Some(&place), payloads, why);
        let taken = self.given[payloads].take();
        self.given.truncate(payloads);
        // Under `match borrow` an arm yields a scalar.
        let mut scalar = settled || why != Some(RETURNS) || is_scalar(self.result);
        for arm in arms {
            let before = self.names.len();
            self.bind(&arm.pattern, place.ty.as_ref(), root);
            scalar &= settled || self.scalar(&arm.value);
            self.names.truncate(before);
        }
        if variants && scalar && taken.is_none() {
            self.matches.push((span, "borrow"));
            return;
        }
        let why = match &taken {
            Some(_) => "takes a payload out of it".to_owned(),
            None => "matches it by value".to_owned(),
        };
        self.give(&place, scrutinee.span, &why);
        let prelude = matches!(&place.ty, Some(Type::Named { name, .. })
            if matches!(name.as_str(), "Option" | "Result"));
        if variants && !prelude {
            self.matches.push((span, "own"));
        }
    }
}

/// Walk the body of `function` with each parameter of `roots` as a root.
fn walked<'a>(
    function: &'a Function,
    roots: &[usize],
    types: Types<'a>,
    signatures: &'a Signatures,
) -> Walk<'a> {
    let mut walk = Walk {
        types,
        signatures,
        result: &function.return_type,
        names: Vec::new(),
        given: vec![None; roots.len()],
        matches: Vec::new(),
    };
    for param in &function.params {
        walk.names.push((param.name.clone(), None));
    }
    for (root, &index) in roots.iter().enumerate() {
        walk.names[index].1 = Some((root, true, Some(function.params[index].ty.clone())));
    }
    walk.walk(&function.body, Some(RETURNS));
    walk
}

fn generic(function: &Function, ty: &Type) -> bool {
    match ty {
        Type::Named { name, arguments } => {
            function.type_parameters.iter().any(|it| &it.name == name)
                || arguments.iter().any(|ty| generic(function, ty))
        }
        _ => false,
    }
}

/// The words to write into the file of `program` for the modes it omits.
pub(super) fn choose(program: &Program, imported: &Imported) -> Vec<Edit> {
    let types = Types {
        declared: &program.types,
        imported: Some(imported),
    };
    let mut edits = Vec::new();
    // The parameters of each function whose mode the body decides.
    let mut open = Vec::new();
    for (method, function) in bodies(program) {
        let mut roots = Vec::new();
        for (index, param) in function.params.iter().enumerate() {
            if param.mode != ParamMode::Value || param.name == "self" {
                continue;
            }
            if matches!(param.ty, Type::Str | Type::SliceU8) {
                edits.push(Edit {
                    at: param.span.start,
                    parameter: true,
                    word: "borrow",
                });
            } else if param.ty != Type::Bytes
                && !generic(function, &param.ty)
                && types.owning(&param.ty)
            {
                roots.push(index);
            }
        }
        if !roots.is_empty() {
            open.push((method, function, roots));
        }
    }
    if open.is_empty() {
        return edits;
    }
    // The smallest fixed point: every mode starts as `borrow` and only turns
    // into `own`.
    let mut signatures = signatures(program);
    loop {
        let mut changed = false;
        for (method, function, roots) in &open {
            let walk = walked(function, roots, types, &signatures);
            let given = walk.given;
            for (&index, given) in roots.iter().zip(given) {
                if given.is_none() {
                    continue;
                }
                let own = if *method {
                    signatures.methods.get_mut(&function.name)
                } else {
                    let known = signatures.functions.get_mut(&function.name);
                    known.and_then(Option::as_mut).map(|(own, _)| own)
                };
                if let Some(own) = own.and_then(|own| own.get_mut(index)) {
                    changed |= !std::mem::replace(own, true);
                }
            }
        }
        if !changed {
            break;
        }
    }
    for (_, function, roots) in &open {
        let walk = walked(function, roots, types, &signatures);
        for (&index, given) in roots.iter().zip(&walk.given) {
            edits.push(Edit {
                at: function.params[index].span.start,
                parameter: true,
                word: if given.is_some() { "own" } else { "borrow" },
            });
        }
        edits.extend(walk.matches.iter().map(|(span, word)| Edit {
            at: span.start,
            parameter: false,
            word,
        }));
    }
    edits
}

/// Write `edits` into `tokens`, each as a token of no width.
pub(super) fn write(tokens: &mut Vec<Token>, edits: &[Edit]) -> bool {
    let mut written = false;
    for edit in edits {
        let after = tokens.iter().enumerate().position(|(at, token)| {
            token.span.start == edit.at
                && token.span.start < token.span.end
                && if edit.parameter {
                    matches!(tokens.get(at + 1), Some(next) if next.kind == TokenKind::Colon)
                        || matches!(&token.kind, TokenKind::Ident(word) if word == "self")
                } else {
                    matches!(&token.kind, TokenKind::Ident(word) if word == "match")
                }
        });
        let Some(mut after) = after else {
            continue;
        };
        // The `self` of a method has no type to stand before.
        let receiver = matches!(&tokens[after].kind, TokenKind::Ident(word) if word == "self")
            && !matches!(tokens.get(after + 1), Some(next) if next.kind == TokenKind::Colon);
        after += usize::from(edit.parameter && !receiver);
        // A mode the file already writes stays.
        if matches!(tokens.get(after + 1).map(|token| &token.kind),
            Some(TokenKind::Ident(word)) if word == "own" || word == "borrow")
        {
            continue;
        }
        let before = tokens[after].span;
        let span = Span {
            start: before.end,
            end: before.end,
            line: before.line,
            column: before.column + (before.end - before.start),
        };
        let kind = TokenKind::Ident(edit.word.to_owned());
        tokens.insert(after + 1, Token { kind, span });
        written = true;
    }
    written
}

/// Take the written words out of the tokens that a parse returns.
pub(super) fn strip(tokens: &mut Vec<Token>) {
    tokens.retain(|token| {
        token.span.start < token.span.end
            || !matches!(&token.kind, TokenKind::Ident(word) if word == "own" || word == "borrow")
    });
}

/// Where the body of `function` gives away its parameter `index`, and how:
/// the reason a use after passing it names.
pub(crate) fn given_away(program: &Program, name: &str, index: usize) -> Option<(Span, String)> {
    let function = program.functions.iter().find(|item| item.name == name)?;
    let param = function.params.get(index)?;
    if param.mode != ParamMode::Own {
        return None;
    }
    let types = Types {
        declared: &program.types,
        imported: None,
    };
    let signatures = signatures(program);
    let mut walk = walked(function, &[index], types, &signatures);
    walk.given.swap_remove(0)
}
