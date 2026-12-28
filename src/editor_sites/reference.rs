//! What the name under a cursor refers to, read from a parsed module.
//!
//! The walk follows the lexical scopes of the syntax tree, so it also answers
//! while the module has type errors. It names a referent and never guesses: a
//! field, or a method whose receiver type only the checker knows, is reported
//! without an owner, and the caller decides whether that name is unique.

use crate::ast::{
    Expr, ExprKind, FieldInitializer, Function, MatchPattern, Program, RecordMatchFieldPattern,
    RecordMatchPatternField, Span, Statement, Type, TypeDeclarationKind,
};
use crate::format::write_type;
use crate::lexer::{Token, TokenKind};

/// The referent of one source token.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reference {
    /// The literal of `@id("...")`.
    Identity(String),
    /// A parameter or local binding: its name token and its declared form.
    Local {
        start: usize,
        end: usize,
        text: String,
    },
    /// A function, type, interface import or `use` alias of the module.
    Name(String),
    /// A case of the variant type spelled `owner`.
    Case { owner: String, name: String },
    /// A field; `owner` is the spelled type and optional case when written.
    Field {
        owner: Option<(String, Option<String>)>,
        name: String,
    },
    /// A method. `receiver` is the class whose declared name is the type of
    /// the receiver, or `None` when only the checker knows that type.
    Method {
        receiver: Option<String>,
        name: String,
    },
}

/// A referent with the byte range of the token that selected it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    pub reference: Reference,
    pub start: usize,
    pub end: usize,
}

/// Find the referent of the token at `offset`, or of the token that ends
/// there. `tokens` must be the tokens of the source `program` was parsed from.
pub fn reference(program: &Program, tokens: &[Token], offset: usize) -> Option<Selection> {
    let after = tokens.partition_point(|token| token.span.start <= offset);
    let index = [after.checked_sub(1), after.checked_sub(2)]
        .into_iter()
        .flatten()
        .find(|&index| {
            tokens[index].span.end >= offset
                && matches!(
                    tokens[index].kind,
                    TokenKind::Ident(_) | TokenKind::String(_)
                )
        })?;
    let span = tokens[index].span;
    let before = |back: usize| Some(&tokens.get(index.checked_sub(back)?)?.kind);
    let selected = |reference| {
        Some(Selection {
            reference,
            start: span.start,
            end: span.end,
        })
    };
    let name = match &tokens[index].kind {
        TokenKind::String(id) => {
            let attribute = matches!(before(1), Some(TokenKind::LParen))
                && matches!(before(2), Some(TokenKind::Ident(word)) if word == "id")
                && matches!(before(3), Some(TokenKind::At));
            return attribute.then(|| selected(Reference::Identity(id.clone())))?;
        }
        TokenKind::Ident(name) => name,
        _ => return None,
    };
    if let Some(found) = walk(program, tokens, span.start, name, false) {
        return selected(found);
    }
    // Types in signatures, annotations and type arguments carry no spans.
    if matches!(before(1), Some(TokenKind::Dot | TokenKind::ColonColon)) {
        return None;
    }
    selected(Reference::Name(name.clone()))
}

/// One place where a parameter or local binding is named.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalSite {
    pub start: usize,
    pub end: usize,
    /// `{ name }` that names a field too.
    pub shorthand: bool,
}

/// Every place of the parameter or local binding at `offset`, in source order.
/// The first one declares it. `None` for any other name.
pub fn local_sites(program: &Program, tokens: &[Token], offset: usize) -> Option<Vec<LocalSite>> {
    let selected = reference(program, tokens, offset)?;
    let Reference::Local { start, .. } = selected.reference else {
        return None;
    };
    let declaration = tokens
        .binary_search_by_key(&start, |token| token.span.start)
        .ok()?;
    let TokenKind::Ident(name) = &tokens[declaration].kind else {
        return None;
    };
    let mut sites = Vec::new();
    for token in &tokens[declaration..] {
        if !matches!(&token.kind, TokenKind::Ident(word) if word == name) {
            continue;
        }
        let at = token.span.start;
        // The scope of a binding ends with the function that it is in.
        let Some(found) = walk(program, tokens, at, name, true) else {
            continue;
        };
        if !matches!(found, Reference::Local { start: other, .. } if other == start) {
            continue;
        }
        let whole = walk(program, tokens, at, name, false);
        sites.push(LocalSite {
            start: at,
            end: token.span.end,
            shorthand: matches!(whole, Some(Reference::Field { .. })),
        });
    }
    Some(sites)
}

/// The referent of the name at `at` inside a function or method. `values` skips
/// the field that a shorthand names beside its local value.
fn walk(
    program: &Program,
    tokens: &[Token],
    at: usize,
    name: &str,
    values: bool,
) -> Option<Reference> {
    let mut walk = Walk {
        tokens,
        at,
        name,
        values,
        functions: &program.functions,
        parent: None,
        scope: Vec::new(),
        found: None,
    };
    let methods = program.types.iter().flat_map(|ty| {
        let methods = match &ty.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        };
        let parent = ty.extends.as_ref().and_then(named);
        methods.iter().map(move |method| (parent, method))
    });
    let functions = program.functions.iter().map(|function| (None, function));
    if let Some((parent, function)) = functions
        .chain(methods)
        .find(|(_, function)| (function.span.start..function.span.end).contains(&at))
    {
        walk.parent = parent;
        walk.function(function);
    }
    walk.found
}

struct Local<'a> {
    name: &'a str,
    site: Option<Span>,
    text: String,
    /// The type name that the source declares for it.
    ty: Option<&'a str>,
}

fn named(ty: &Type) -> Option<&str> {
    match ty {
        Type::Named { name, .. } => Some(name),
        _ => None,
    }
}

struct Walk<'a> {
    tokens: &'a [Token],
    at: usize,
    name: &'a str,
    values: bool,
    functions: &'a [Function],
    /// The parent of the class whose method is walked.
    parent: Option<&'a str>,
    scope: Vec<Local<'a>>,
    found: Option<Reference>,
}

impl<'a> Walk<'a> {
    fn hit(&self, span: Span, name: &str) -> bool {
        span.start == self.at && name == self.name
    }

    fn bind(&mut self, name: &'a str, span: Span, text: String, ty: Option<&'a str>) {
        let first = self
            .tokens
            .partition_point(|token| token.span.start < span.start);
        let site = self.tokens[first..]
            .iter()
            .take_while(|token| token.span.end <= span.end)
            .find(|token| matches!(&token.kind, TokenKind::Ident(word) if word == name))
            .map(|token| token.span);
        self.scope.push(Local {
            name,
            site,
            text,
            ty,
        });
        if self.found.is_none() && site.is_some_and(|site| site.start == self.at) {
            self.use_of(name);
        }
    }

    /// The type name of an expression that spells it: a construction, a name
    /// with a declared type or a call of a function in this module.
    fn declared(&self, expr: &'a Expr) -> Option<&'a str> {
        let local = |name: &str| self.scope.iter().rev().find(|local| local.name == name);
        match &expr.kind {
            ExprKind::Var(name) => local(name)?.ty,
            ExprKind::ConstructRecord { type_name, .. } => Some(type_name),
            ExprKind::Call { name, .. } if local(name).is_none() => {
                let mut functions = self.functions.iter();
                named(&functions.find(|f| f.name == *name)?.return_type)
            }
            _ => None,
        }
    }

    fn method(&mut self, receiver: Option<&str>, name: &str) {
        self.found = Some(Reference::Method {
            receiver: receiver.map(str::to_owned),
            name: name.to_owned(),
        });
    }

    fn use_of(&mut self, name: &str) {
        self.found = match self.scope.iter().rev().find(|local| local.name == name) {
            Some(local) => local.site.map(|site| Reference::Local {
                start: site.start,
                end: site.end,
                text: local.text.clone(),
            }),
            None => Some(Reference::Name(name.to_owned())),
        };
    }

    fn function(&mut self, function: &'a Function) {
        for param in &function.params {
            let text = typed(
                &format!("{}: {}", param.name, param.mode.source_prefix()),
                &param.ty,
            );
            self.bind(&param.name, param.span, text, named(&param.ty));
        }
        for clause in function.requires.iter().chain(&function.ensures) {
            self.expr(clause);
        }
        self.expr(&function.body);
    }

    fn initializers(
        &mut self,
        owner: Option<(&str, Option<&str>)>,
        fields: &'a [FieldInitializer],
    ) {
        for field in fields {
            if self.hit(field.name_span, &field.name) {
                self.field(owner, &field.name);
            }
            self.expr(&field.value);
        }
    }

    fn field(&mut self, owner: Option<(&str, Option<&str>)>, name: &str) {
        if self.values {
            return;
        }
        self.found = Some(Reference::Field {
            owner: owner.map(|(ty, case)| (ty.to_owned(), case.map(str::to_owned))),
            name: name.to_owned(),
        });
    }

    fn owner(&mut self, name: &str, span: Span) {
        if self.hit(span, name) {
            self.found = Some(Reference::Name(name.to_owned()));
        }
    }

    fn case(&mut self, owner: &str, name: &str, span: Span) {
        if self.hit(span, name) {
            self.found = Some(Reference::Case {
                owner: owner.to_owned(),
                name: name.to_owned(),
            });
        }
    }

    fn expr(&mut self, expr: &'a Expr) {
        if self.found.is_some() {
            return;
        }
        match &expr.kind {
            ExprKind::Var(name) if self.hit(expr.span, name) => self.use_of(name),
            ExprKind::Call { name, args, .. } => {
                if self.hit(expr.span, name) {
                    self.use_of(name);
                }
                args.iter().for_each(|arg| self.expr(arg));
            }
            ExprKind::MethodCall {
                receiver,
                method,
                method_span,
                args,
                ..
            } => {
                self.expr(receiver);
                if self.hit(*method_span, method) {
                    self.method(self.declared(receiver), method);
                }
                args.iter().for_each(|arg| self.expr(arg));
            }
            ExprKind::SuperMethod {
                method,
                method_span,
                args,
            } => {
                if self.hit(*method_span, method) {
                    self.method(self.parent, method);
                }
                args.iter().for_each(|arg| self.expr(arg));
            }
            ExprKind::Project {
                base,
                field,
                field_span,
            } => {
                self.expr(base);
                if self.hit(*field_span, field) {
                    self.field(None, field);
                }
            }
            ExprKind::ConstructRecord {
                type_name,
                type_span,
                fields,
                ..
            } => {
                self.owner(type_name, *type_span);
                self.initializers(Some((type_name, None)), fields);
            }
            ExprKind::ConstructVariant {
                type_name,
                type_span,
                case_name,
                case_span,
                fields,
                ..
            } => {
                self.owner(type_name, *type_span);
                self.case(type_name, case_name, *case_span);
                self.initializers(Some((type_name, Some(case_name))), fields);
            }
            ExprKind::UpdateRecord { base, fields } => {
                self.expr(base);
                self.initializers(None, fields);
            }
            ExprKind::Closure { params, body, .. } => {
                let mark = self.scope.len();
                for param in params {
                    let text = typed(&format!("{}: ", param.name), &param.ty);
                    self.bind(&param.name, param.span, text, named(&param.ty));
                }
                self.expr(body);
                self.scope.truncate(mark);
            }
            ExprKind::Block { statements, tail } => {
                let mark = self.scope.len();
                for statement in statements {
                    self.statement(statement);
                }
                self.expr(tail);
                self.scope.truncate(mark);
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.expr(scrutinee);
                for arm in arms {
                    let mark = self.scope.len();
                    self.pattern(&arm.pattern);
                    if let Some(guard) = &arm.guard {
                        self.expr(guard);
                    }
                    self.expr(&arm.value);
                    self.scope.truncate(mark);
                }
            }
            _ => expr.children().for_each(|child| self.expr(child)),
        }
    }

    fn statement(&mut self, statement: &'a Statement) {
        match statement {
            Statement::Let {
                name,
                name_span,
                mutable,
                declared,
                value,
                ..
            } => {
                self.expr(value);
                let prefix = if *mutable { "let mut " } else { "let " };
                let text = match declared {
                    Some(ty) => typed(&format!("{prefix}{name}: "), ty),
                    None => format!("{prefix}{name}"),
                };
                let ty = match declared {
                    Some(ty) => named(ty),
                    None => self.declared(value),
                };
                self.bind(name, *name_span, text, ty);
            }
            Statement::Assign {
                name,
                name_span,
                field,
                value,
                ..
            } => {
                if self.found.is_none() && self.hit(*name_span, name) {
                    self.use_of(name);
                }
                if let Some(field) = field {
                    if self.hit(field.span, &field.name) {
                        self.field(None, &field.name);
                    }
                }
                self.expr(value);
            }
            Statement::Unsafe { body, .. } => self.expr(body),
            Statement::While {
                condition, body, ..
            } => {
                self.expr(condition);
                self.expr(body);
            }
            Statement::For {
                item,
                item_span,
                values,
                body,
                ..
            }
            | Statement::ForOwn {
                item,
                item_span,
                values,
                body,
                ..
            } => self.traversal(item, *item_span, None, values, body),
            Statement::ForBorrow {
                item,
                item_span,
                index,
                values,
                body,
                ..
            } => {
                let index = index
                    .as_ref()
                    .map(|index| (index.name.as_str(), index.span));
                self.traversal(item, *item_span, index, values, body);
            }
        }
    }

    fn traversal(
        &mut self,
        item: &'a str,
        span: Span,
        index: Option<(&'a str, Span)>,
        values: &'a Expr,
        body: &'a Expr,
    ) {
        self.expr(values);
        let mark = self.scope.len();
        self.bind(item, span, format!("for {item}"), None);
        if let Some((name, span)) = index {
            self.bind(name, span, format!("{name}: usize"), None);
        }
        self.expr(body);
        self.scope.truncate(mark);
    }

    fn pattern(&mut self, pattern: &'a MatchPattern) {
        match pattern {
            MatchPattern::Variant {
                type_name,
                type_span,
                case_name,
                case_span,
                fields,
                ..
            } => {
                self.owner(type_name, *type_span);
                self.case(type_name, case_name, *case_span);
                for field in fields {
                    if self.hit(field.name_span, &field.name) {
                        self.field(Some((type_name, Some(case_name))), &field.name);
                    }
                    self.bind(
                        &field.binding,
                        field.binding_span,
                        field.binding.clone(),
                        None,
                    );
                }
            }
            MatchPattern::Record {
                type_name,
                type_span,
                fields,
                ..
            } => self.record_pattern(type_name, *type_span, fields),
            MatchPattern::Or { alternatives, .. } => {
                alternatives.iter().for_each(|item| self.pattern(item));
            }
            MatchPattern::Binding { name, span } => self.bind(name, *span, name.clone(), None),
            MatchPattern::Wildcard { .. } | MatchPattern::Literal { .. } => {}
        }
    }

    fn record_pattern(
        &mut self,
        type_name: &'a str,
        type_span: Span,
        fields: &'a [RecordMatchPatternField],
    ) {
        self.owner(type_name, type_span);
        for field in fields {
            if self.hit(field.name_span, &field.name) {
                self.field(Some((type_name, None)), &field.name);
            }
            match &field.pattern {
                RecordMatchFieldPattern::Binding { name, span } => {
                    self.bind(name, *span, name.clone(), None);
                }
                RecordMatchFieldPattern::Record {
                    type_name,
                    type_span,
                    fields,
                    ..
                } => self.record_pattern(type_name, *type_span, fields),
                RecordMatchFieldPattern::Wildcard { .. } => {}
            }
        }
    }
}

fn typed(prefix: &str, ty: &Type) -> String {
    let mut text = prefix.to_owned();
    write_type(&mut text, ty);
    text
}
