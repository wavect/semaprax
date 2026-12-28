//! Typed holes: `?name` and bare `?` in expression position.
//!
//! A hole is parsed as a variable whose spelling starts with `?`, a spelling no
//! identifier can have. It therefore never resolves: the source verifier
//! reports it as `SPX-T235` with the type its position expects and the
//! bindings and functions that fit, and every route that resolves, runs or
//! emits a program stops at that error. [`refuse_resolved`] is the independent
//! check of the HIR validator. `docs/TYPED-HOLES-V1.md` owns the contract.
//!
//! The report travels in the diagnostic's `help` text, one item a line, so
//! that every output that prints a diagnostic shows it. [`json_member`] reads
//! the same lines back for the additive `hole` member of a JSON row.

use std::fmt::Write as _;

use crate::ast::program_source::ProgramSource;
use crate::ast::{
    BinaryOp, Expr, ExprKind, Function, LexicalExitKind, ParamMode, Statement, Type,
    TypeDeclarationKind, UnaryOp,
};
use crate::diagnostic::{quote_json, Diagnostic};
use crate::hir::{ResolvedExprKind, ResolvedFunction, ResolvedProgram, ResolvedStatement};

/// The stable code of a hole report.
pub const CODE: &str = "SPX-T235";
/// Bindings of the expected type, and functions returning it, that one report lists.
pub const MAX_CANDIDATES: usize = 8;
/// Bindings one report lists when the position determines no type.
pub const MAX_SCOPE: usize = 16;

const UNDETERMINED: &str = "not determined by this position";
const NONE_FIT: &str = "no binding or function of this type is in scope";

/// Compiler-owned functions a report may offer, by result type. A curated
/// subset with one fixed signature each, in name order.
const BUILTINS: &[(&str, &str, &str)] = &[
    ("f64_from_i64", "(value: i64)", "f64"),
    ("i64_from_i32", "(value: i32)", "i64"),
    ("i64_from_u8", "(value: u8)", "i64"),
    ("i64_from_usize", "(value: usize)", "i64"),
    ("str_contains", "(s: borrow str, other: borrow str)", "bool"),
    ("str_is_empty", "(s: borrow str)", "bool"),
    ("str_len_bytes", "(s: borrow str)", "i64"),
    (
        "str_starts_with",
        "(s: borrow str, other: borrow str)",
        "bool",
    ),
    ("string_byte_at", "(s: string, index: i64)", "i64"),
    ("string_compare", "(a: string, b: string)", "i64"),
    ("string_concat", "(a: string, b: string)", "string"),
    ("string_contains", "(s: string, other: string)", "bool"),
    (
        "string_find",
        "(s: string, needle: string, from: i64)",
        "i64",
    ),
    ("string_from_char", "(c: char)", "string"),
    ("string_from_i64", "(value: i64)", "string"),
    ("string_from_usize", "(value: usize)", "string"),
    ("string_is_empty", "(s: string)", "bool"),
    ("string_len", "(s: string)", "i64"),
    ("string_len_chars", "(s: string)", "i64"),
    (
        "string_slice",
        "(s: string, start: i64, end: i64)",
        "string",
    ),
    ("string_starts_with", "(s: string, other: string)", "bool"),
    ("string_trim", "(s: string)", "string"),
];

/// Whether `name` is the spelling of a hole.
pub fn is_hole_name(name: &str) -> bool {
    name.starts_with('?')
}

/// Whether `expression` is a hole.
pub fn is_hole(expression: &Expr) -> bool {
    matches!(&expression.kind, ExprKind::Var(name) if is_hole_name(name))
}

/// One binding of a report.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HoleBinding {
    pub name: String,
    pub ty: String,
    /// `value`, `own`, `borrow` or `shared`, as the verifier holds the binding.
    pub mode: String,
}

/// One function of a report.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HoleFunction {
    pub name: String,
    /// `name(parameters) -> result`.
    pub signature: String,
    pub builtin: bool,
}

/// What `check` reports for one hole.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HoleReport {
    /// The name after `?`; empty for a bare `?`.
    pub name: String,
    /// `None` when the position does not determine a type.
    pub expected_type: Option<String>,
    /// Name order. Of the expected type, or the scope when there is none.
    pub bindings: Vec<HoleBinding>,
    /// Declared functions in name order, then compiler-owned ones in name order.
    pub functions: Vec<HoleFunction>,
    pub omitted_bindings: usize,
    pub omitted_functions: usize,
}

impl HoleReport {
    /// The `help` text of the diagnostic: the expected type, then one
    /// indented line for each candidate.
    pub fn help(&self) -> String {
        let mut text = format!(
            "expected type: {}",
            self.expected_type.as_deref().unwrap_or(UNDETERMINED)
        );
        for binding in &self.bindings {
            let _ = write!(
                text,
                "\n    binding {}: {} ({})",
                binding.name, binding.ty, binding.mode
            );
        }
        for function in &self.functions {
            let kind = if function.builtin {
                "built-in"
            } else {
                "function"
            };
            let _ = write!(text, "\n    {kind} {}", function.signature);
        }
        if self.omitted_bindings != 0 || self.omitted_functions != 0 {
            let _ = write!(
                text,
                "\n    omitted: {} bindings, {} functions",
                self.omitted_bindings, self.omitted_functions
            );
        }
        if self.bindings.is_empty() && self.functions.is_empty() && self.expected_type.is_some() {
            let _ = write!(text, "\n    {NONE_FIT}");
        }
        text
    }

    /// Read a report back from the message and help of its diagnostic.
    pub fn from_diagnostic(diagnostic: &Diagnostic) -> Option<Self> {
        if diagnostic.code != CODE {
            return None;
        }
        let name = diagnostic
            .message
            .strip_prefix("hole `?")?
            .split_once('`')?
            .0
            .to_owned();
        let mut report = Self {
            name,
            ..Self::default()
        };
        let mut lines = diagnostic.help.as_deref()?.lines();
        let expected = lines.next()?.strip_prefix("expected type: ")?;
        report.expected_type = (expected != UNDETERMINED).then(|| expected.to_owned());
        for line in lines {
            let line = line.trim_start();
            if let Some(binding) = line.strip_prefix("binding ") {
                let (binding, mode) = binding.strip_suffix(')')?.rsplit_once(" (")?;
                let (name, ty) = binding.split_once(": ")?;
                report.bindings.push(HoleBinding {
                    name: name.to_owned(),
                    ty: ty.to_owned(),
                    mode: mode.to_owned(),
                });
            } else if let Some(omitted) = line.strip_prefix("omitted: ") {
                let (bindings, functions) = omitted.split_once(" bindings, ")?;
                report.omitted_bindings = bindings.parse().ok()?;
                report.omitted_functions = functions.strip_suffix(" functions")?.parse().ok()?;
            } else {
                let (builtin, signature) = match line.strip_prefix("built-in ") {
                    Some(signature) => (true, signature),
                    None => match line.strip_prefix("function ") {
                        Some(signature) => (false, signature),
                        None => continue,
                    },
                };
                report.functions.push(HoleFunction {
                    name: signature.split_once('(')?.0.to_owned(),
                    signature: signature.to_owned(),
                    builtin,
                });
            }
        }
        Some(report)
    }

    /// The value of the `hole` member of a JSON diagnostic row.
    pub fn json(&self) -> String {
        let mut text = format!("{{\"name\":{},\"expected_type\":", quote_json(&self.name));
        match &self.expected_type {
            Some(expected) => text.push_str(&quote_json(expected)),
            None => text.push_str("null"),
        }
        text.push_str(",\"bindings\":[");
        for (index, binding) in self.bindings.iter().enumerate() {
            let _ = write!(
                text,
                "{}{{\"name\":{},\"type\":{},\"mode\":{}}}",
                if index == 0 { "" } else { "," },
                quote_json(&binding.name),
                quote_json(&binding.ty),
                quote_json(&binding.mode)
            );
        }
        text.push_str("],\"functions\":[");
        for (index, function) in self.functions.iter().enumerate() {
            let _ = write!(
                text,
                "{}{{\"name\":{},\"signature\":{},\"builtin\":{}}}",
                if index == 0 { "" } else { "," },
                quote_json(&function.name),
                quote_json(&function.signature),
                function.builtin
            );
        }
        let _ = write!(
            text,
            "],\"omitted_bindings\":{},\"omitted_functions\":{}}}",
            self.omitted_bindings, self.omitted_functions
        );
        text
    }
}

/// The `hole` member a JSON row of `diagnostic` carries, if it reports a hole.
pub fn json_member(diagnostic: &Diagnostic) -> Option<String> {
    HoleReport::from_diagnostic(diagnostic).map(|report| report.json())
}

/// One binding the verifier holds where a hole is read.
pub(crate) struct ScopeBinding {
    pub(crate) name: String,
    pub(crate) ty: Type,
    pub(crate) mode: ParamMode,
}

/// The report of `hole`, read in `function` with `scope` visible. `body` and
/// `return_type` locate the expected type; without a body there is none.
pub(crate) fn diagnostic(
    program: &dyn ProgramSource,
    function: &str,
    body: Option<&Expr>,
    return_type: Option<&Type>,
    mut scope: Vec<ScopeBinding>,
    hole: &Expr,
) -> Diagnostic {
    let spelling = match &hole.kind {
        ExprKind::Var(name) => name.as_str(),
        _ => "?",
    };
    order_scope(&mut scope);
    if let Some(body) = body {
        // After a refused initializer the verifier holds the type of the
        // value. The report shows the type the binding was declared with.
        let mut declared_types: Vec<(String, Option<Type>)> = Vec::new();
        preceding_lets(body, hole, &mut |name, declared, _| {
            declared_types.retain(|held| held.0 != name);
            declared_types.push((name.to_owned(), declared.cloned()));
        });
        for (name, declared) in declared_types {
            if let (Some(ty), Some(binding)) = (
                declared,
                scope.iter_mut().find(|binding| binding.name == name),
            ) {
                binding.ty = ty;
            }
        }
    }
    let expected = body
        .and_then(|body| expected_type(program, body, return_type, &scope, hole))
        .filter(|ty| *ty != Type::Never);
    let mut report = candidates(program, expected.as_ref(), &scope);
    report.name = spelling.trim_start_matches('?').to_owned();
    let refusal = match &report.expected_type {
        Some(expected) => Diagnostic::error(
            "SPX-T235",
            format!("hole `{spelling}` in `{function}` expects `{expected}`"),
            hole.span,
        ),
        None => Diagnostic::error(
            "SPX-T235",
            format!("hole `{spelling}` in `{function}` has no expected type at this position"),
            hole.span,
        ),
    };
    refusal.at_path(program.path()).with_help(report.help())
}

/// Keep the bindings a program can name, in name order.
pub(crate) fn order_scope(scope: &mut Vec<ScopeBinding>) {
    scope.retain(|binding| {
        let mut characters = binding.name.chars();
        characters
            .next()
            .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
            && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
    });
    scope.sort_by(|left, right| left.name.cmp(&right.name));
}

/// What fits a position that expects `expected`: the bindings of `scope` of
/// that type and the functions returning it, or the scope when there is none.
pub(crate) fn candidates(
    program: &dyn ProgramSource,
    expected: Option<&Type>,
    scope: &[ScopeBinding],
) -> HoleReport {
    let mut report = HoleReport {
        expected_type: expected.map(ToString::to_string),
        ..HoleReport::default()
    };
    let limit = if expected.is_some() {
        MAX_CANDIDATES
    } else {
        MAX_SCOPE
    };
    for binding in scope
        .iter()
        .filter(|binding| expected.is_none_or(|ty| *ty == binding.ty))
    {
        if report.bindings.len() == limit {
            report.omitted_bindings += 1;
            continue;
        }
        report.bindings.push(HoleBinding {
            name: binding.name.clone(),
            ty: binding.ty.to_string(),
            mode: binding.mode.text().to_owned(),
        });
    }
    if let Some(expected) = expected {
        let mut declared = program
            .functions()
            .iter()
            .filter(|candidate| {
                candidate.type_parameters.is_empty()
                    && candidate.return_type == *expected
                    && candidate.name != "main"
            })
            .map(|candidate| (candidate.name.clone(), signature(candidate), false))
            .collect::<Vec<_>>();
        declared.sort();
        let text = expected.to_string();
        let builtins = BUILTINS
            .iter()
            .filter(|(_, _, result)| *result == text)
            .map(|(name, parameters, result)| {
                (
                    (*name).to_owned(),
                    format!("{name}{parameters} -> {result}"),
                    true,
                )
            });
        for (name, signature, builtin) in declared.into_iter().chain(builtins) {
            if report.functions.len() == MAX_CANDIDATES {
                report.omitted_functions += 1;
                continue;
            }
            report.functions.push(HoleFunction {
                name,
                signature,
                builtin,
            });
        }
    }
    report
}

/// The signature of a compiler-owned function of the curated list.
pub(crate) fn builtin_signature(name: &str) -> Option<String> {
    BUILTINS
        .iter()
        .find(|(builtin, _, _)| *builtin == name)
        .map(|(name, parameters, result)| format!("{name}{parameters} -> {result}"))
}

/// `name(parameters) -> result`, as a report shows a declared function.
pub(crate) fn signature(function: &Function) -> String {
    signature_as(&function.name, function)
}

/// The signature of `function` under the name `shown`, which an import may
/// have chosen. Type parameters follow the name.
pub(crate) fn signature_as(shown: &str, function: &Function) -> String {
    let mut text = shown.to_owned();
    for (index, parameter) in function.type_parameters.iter().enumerate() {
        text.push_str(if index == 0 { "<" } else { ", " });
        text.push_str(&parameter.name);
    }
    if !function.type_parameters.is_empty() {
        text.push('>');
    }
    text.push('(');
    for (index, parameter) in function.params.iter().enumerate() {
        let _ = write!(
            text,
            "{}{}: {}{}",
            if index == 0 { "" } else { ", " },
            parameter.name,
            parameter.mode.source_prefix(),
            parameter.ty
        );
    }
    let _ = write!(text, ") -> {}", function.return_type);
    text
}

enum Step {
    Type(Type),
    /// The hole stands for the value of this enclosing expression.
    Parent(*const Expr),
    Unknown,
}

/// The type the position of `hole` in `body` expects, from syntax alone: a
/// declared `let`, a `return` or the body's value, an argument of a declared
/// monomorphic function, a condition, an assignment, a record field, or the
/// other operand of an operator.
fn expected_type(
    program: &dyn ProgramSource,
    body: &Expr,
    return_type: Option<&Type>,
    scope: &[ScopeBinding],
    hole: &Expr,
) -> Option<Type> {
    let mut target: *const Expr = hole;
    // Each round moves to an enclosing expression, so nesting bounds the loop.
    for _ in 0..64 {
        if std::ptr::eq(target, body) {
            return return_type.cloned();
        }
        let mut found = None;
        body.visit_all_nodes(&mut |node| {
            if found.is_none() {
                found = step(program, return_type, scope, node, target);
            }
        });
        match found? {
            Step::Type(ty) => return Some(ty),
            Step::Parent(parent) => target = parent,
            Step::Unknown => return None,
        }
    }
    None
}

/// Every step from `target` outwards that decides what its position expects,
/// innermost first, and the type they arrive at. The steps are the ones
/// [`expected_type`] takes.
pub(crate) fn expectation_chain(
    program: &dyn ProgramSource,
    function: &Function,
    scope: &[ScopeBinding],
    target: &Expr,
) -> (Vec<String>, Option<Type>) {
    let body = &function.body;
    let return_type = Some(&function.return_type);
    let mut steps = Vec::new();
    let mut target: *const Expr = target;
    for _ in 0..64 {
        if std::ptr::eq(target, body) {
            steps.push(format!(
                "the value of `{}`, declared `-> {}` at {}:{}",
                function.name,
                function.return_type,
                function.name_span.line,
                function.name_span.column
            ));
            let result = Some(function.return_type.clone()).filter(|ty| *ty != Type::Never);
            return (steps, result);
        }
        let mut found = None;
        body.visit_all_nodes(&mut |node| {
            if found.is_none() {
                found = step(program, return_type, scope, node, target)
                    .map(|taken| (taken, relation(program, function, node, target)));
            }
        });
        let Some((taken, text)) = found else {
            return (steps, None);
        };
        match taken {
            Step::Type(ty) => {
                steps.push(format!("{text}: expects `{ty}`"));
                return (steps, Some(ty).filter(|ty| *ty != Type::Never));
            }
            Step::Parent(parent) => {
                steps.push(text);
                target = parent;
            }
            Step::Unknown => {
                steps.push(format!("{text}: decides no type"));
                return (steps, None);
            }
        }
    }
    (steps, None)
}

/// How `target` stands in `node`, with the position of what decides.
fn relation(
    program: &dyn ProgramSource,
    function: &Function,
    node: &Expr,
    target: *const Expr,
) -> String {
    let is = |expression: &Expr| std::ptr::eq(expression, target);
    let at = format!("{}:{}", node.span.line, node.span.column);
    match &node.kind {
        ExprKind::LexicalExit { .. } => format!(
            "the value of `return` at {at}, in `{}` declared `-> {}` at {}:{}",
            function.name, function.return_type, function.name_span.line, function.name_span.column
        ),
        ExprKind::Call { name, args, .. } => {
            let index = args.iter().position(&is).unwrap_or(0);
            match declared_function(program, name).and_then(|callee| {
                let parameter = callee.params.get(index)?;
                // An imported function has no position in this source.
                let declared = match parameter.span.line {
                    0 => format!("of `@id(\"{}\")`", callee.stable_id),
                    line => format!("declared at {line}:{}", parameter.span.column),
                };
                Some(format!(
                    "argument {} of `{name}` at {at}, parameter `{}: {}{}` {declared}",
                    index + 1,
                    parameter.name,
                    parameter.mode.source_prefix(),
                    parameter.ty,
                ))
            }) {
                Some(text) => text,
                None => format!("argument {} of `{name}` at {at}", index + 1),
            }
        }
        ExprKind::Unary { .. } => format!("operand of the unary operator at {at}"),
        ExprKind::Binary { op, left, .. } => format!(
            "{} operand of `{}` at {at}",
            if is(left) { "left" } else { "right" },
            op.text()
        ),
        ExprKind::If { condition, .. } => {
            if is(condition) {
                format!("condition of `if` at {at}")
            } else {
                format!("value of a branch of `if` at {at}")
            }
        }
        ExprKind::Block { statements, tail } => {
            if is(tail) {
                return format!("value of the block at {at}");
            }
            statements
                .iter()
                .find_map(|statement| match statement {
                    Statement::Let {
                        name,
                        name_span,
                        declared,
                        value,
                        ..
                    } if is(value) => Some(match declared {
                        Some(ty) => format!(
                            "initializer of `let {name}: {ty}` at {}:{}",
                            name_span.line, name_span.column
                        ),
                        None => format!(
                            "initializer of `let {name}` without a declared type at {}:{}",
                            name_span.line, name_span.column
                        ),
                    }),
                    Statement::Assign {
                        name,
                        name_span,
                        value,
                        ..
                    } if is(value) => Some(format!(
                        "value assigned to `{name}` at {}:{}",
                        name_span.line, name_span.column
                    )),
                    Statement::While { condition, .. } if is(condition) => {
                        Some(format!("condition of `while` at {at}"))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| format!("part of a statement of the block at {at}"))
        }
        ExprKind::Match { arms, .. } => {
            if arms.iter().any(|arm| is(&arm.value)) {
                format!("value of an arm of `match` at {at}")
            } else if arms.iter().any(|arm| arm.guard.as_deref().is_some_and(is)) {
                format!("guard of an arm of `match` at {at}")
            } else {
                format!("scrutinee of `match` at {at}")
            }
        }
        ExprKind::ConstructRecord {
            type_name, fields, ..
        } => match fields.iter().find(|field| is(&field.value)) {
            Some(field) => format!("field `{}` of `{type_name}` at {at}", field.name),
            None => format!("part of `{type_name}` at {at}"),
        },
        _ => format!("part of the expression at {at}"),
    }
}

/// The codes, after `SPX-`, of a type mismatch whose position is the
/// expression of the wrong type, or the body of the function whose value is.
pub const DETAILED_CODES: &[&str] = &["T103", "T205", "T210", "T211", "T232"];

/// The first line of the text [`explain_types`] adds to a help.
pub const CHAIN_HEADING: &str = "expectation chain:";

/// The detailed type-diagnostic mode. Under each type mismatch of `program`
/// it writes every step that set the expected type, innermost first, then the
/// type and what of it is in reach, in the lines of a hole report. A row it
/// cannot place in a function body is left as it is.
pub fn explain_types(program: &crate::ast::Program, diagnostics: &mut [Diagnostic]) {
    for diagnostic in diagnostics.iter_mut() {
        let detailed = diagnostic
            .code
            .strip_prefix("SPX-")
            .is_some_and(|code| DETAILED_CODES.contains(&code));
        if !detailed {
            continue;
        }
        let Some(span) = diagnostic.span else {
            continue;
        };
        let Some((function, target)) = locate(program, span.start, span.end) else {
            continue;
        };
        let mut scope = lexical_scope(function, target);
        order_scope(&mut scope);
        let (steps, expected) = expectation_chain(program, function, &scope, target);
        if steps.is_empty() {
            continue;
        }
        let mut text = match diagnostic.help.take() {
            Some(help) => format!("{help}\n{CHAIN_HEADING}"),
            None => CHAIN_HEADING.to_owned(),
        };
        for (index, step) in steps.iter().enumerate() {
            let _ = write!(text, "\n    {}. {step}", index + 1);
        }
        let mut value = target;
        while let ExprKind::Block { tail, .. } = &value.kind {
            value = &**tail;
        }
        if !std::ptr::eq(value, target) {
            let _ = write!(
                text,
                "\n    value: the last expression of the block, at {}:{}",
                value.span.line, value.span.column
            );
        }
        text.push('\n');
        text.push_str(&candidates(program, expected.as_ref(), &scope).help());
        diagnostic.help = Some(text);
    }
}

/// The function whose body holds an expression of exactly these bytes, and
/// that expression; the body itself for the bytes of the whole function.
pub(crate) fn locate(
    program: &dyn ProgramSource,
    start: usize,
    end: usize,
) -> Option<(&Function, &Expr)> {
    let methods = program
        .types()
        .iter()
        .filter_map(|declaration| match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => Some(methods.iter()),
            _ => None,
        })
        .flatten();
    for function in program.functions().iter().chain(methods) {
        if function.span.start == start && function.span.end == end {
            return Some((function, &function.body));
        }
        if function.body.span.start > start || function.body.span.end < end {
            continue;
        }
        let mut pending = vec![&function.body];
        while let Some(node) = pending.pop() {
            if node.span.start == start && node.span.end == end {
                return Some((function, node));
            }
            pending.extend(node.children());
        }
    }
    None
}

/// Each `let` that a block around `target` holds before it, with its declared
/// type and its value, outermost block first. Only authored `let`s count.
fn preceding_lets(body: &Expr, target: &Expr, visit: &mut dyn FnMut(&str, Option<&Type>, &Expr)) {
    body.visit_all_nodes(&mut |node| {
        let ExprKind::Block { statements, .. } = &node.kind else {
            return;
        };
        if node.span.start > target.span.start || node.span.end < target.span.end {
            return;
        }
        for statement in statements {
            if let Statement::Let {
                syntax,
                name,
                declared,
                value,
                span,
                ..
            } = statement
            {
                if span.end <= target.span.start
                    && matches!(syntax, crate::ast::LetSyntax::Authored)
                {
                    visit(name, declared.as_ref(), value);
                }
            }
        }
    });
}

/// The parameters of `function` and the `let` bindings with a declared type
/// that a block around `target` holds before it. A later binding of a name
/// replaces an earlier one.
fn lexical_scope(function: &Function, target: &Expr) -> Vec<ScopeBinding> {
    let mut scope = function
        .params
        .iter()
        .map(|parameter| ScopeBinding {
            name: parameter.name.clone(),
            ty: parameter.ty.clone(),
            mode: parameter.mode,
        })
        .collect::<Vec<_>>();
    preceding_lets(&function.body, target, &mut |name, declared, _| {
        scope.retain(|binding| binding.name != name);
        if let Some(ty) = declared {
            scope.push(ScopeBinding {
                name: name.to_owned(),
                ty: ty.clone(),
                mode: ParamMode::Value,
            });
        }
    });
    scope
}

/// Every name the syntax binds before `target`: the parameters of `function`
/// and the `let` bindings of the blocks around `target`, each with its type as
/// text when it is declared or its value is a literal or a declared call, and
/// with its mode. A later binding of a name replaces an earlier one.
pub(crate) fn lexical_bindings(
    program: &dyn ProgramSource,
    function: &Function,
    target: &Expr,
) -> Vec<(String, Option<String>, &'static str)> {
    let mut found = function
        .params
        .iter()
        .map(|parameter| {
            (
                parameter.name.clone(),
                Some(parameter.ty.to_string()),
                parameter.mode.text(),
            )
        })
        .collect::<Vec<_>>();
    preceding_lets(&function.body, target, &mut |name, declared, value| {
        let ty = declared
            .cloned()
            .or_else(|| simple_type(program, &[], value));
        found.retain(|held| held.0 != name);
        found.push((
            name.to_owned(),
            ty.map(|ty| ty.to_string()),
            ParamMode::Value.text(),
        ));
    });
    found
}

fn step(
    program: &dyn ProgramSource,
    return_type: Option<&Type>,
    scope: &[ScopeBinding],
    node: &Expr,
    target: *const Expr,
) -> Option<Step> {
    let is = |expression: &Expr| std::ptr::eq(expression, target);
    let known = |ty: Option<Type>| ty.map_or(Step::Unknown, Step::Type);
    let found = match &node.kind {
        ExprKind::LexicalExit {
            kind: LexicalExitKind::Return,
            value: Some(value),
        } if is(value) => Some(known(return_type.cloned())),
        ExprKind::Call { name, args, .. } => args
            .iter()
            .position(&is)
            .map(|index| known(parameter_type(program, name, index))),
        ExprKind::Unary { op, value } if is(value) => Some(match op {
            UnaryOp::Not => Step::Type(Type::Bool),
            UnaryOp::Neg => Step::Parent(node),
        }),
        ExprKind::Binary { op, left, right } if is(left) || is(right) => {
            let other = if is(left) { right } else { left };
            let other = simple_type(program, scope, other);
            Some(match op {
                BinaryOp::And | BinaryOp::Or => Step::Type(Type::Bool),
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => {
                    other.map_or(Step::Parent(node), Step::Type)
                }
                BinaryOp::Eq
                | BinaryOp::Ne
                | BinaryOp::Lt
                | BinaryOp::Le
                | BinaryOp::Gt
                | BinaryOp::Ge => known(other),
            })
        }
        ExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            if is(condition) {
                Some(Step::Type(Type::Bool))
            } else if is(then_branch) || is(else_branch) {
                Some(Step::Parent(node))
            } else {
                None
            }
        }
        ExprKind::Block { statements, tail } => {
            if is(tail) {
                Some(Step::Parent(node))
            } else {
                statements.iter().find_map(|statement| match statement {
                    Statement::Let {
                        declared, value, ..
                    } if is(value) => Some(known(declared.clone())),
                    Statement::Assign {
                        name,
                        field: None,
                        value,
                        ..
                    } if is(value) => Some(known(binding_type(scope, name))),
                    Statement::While { condition, .. } if is(condition) => {
                        Some(Step::Type(Type::Bool))
                    }
                    _ => None,
                })
            }
        }
        ExprKind::Match { arms, .. } => arms.iter().find_map(|arm| {
            if is(&arm.value) {
                Some(Step::Parent(node))
            } else if arm.guard.as_deref().is_some_and(is) {
                Some(Step::Type(Type::Bool))
            } else {
                None
            }
        }),
        ExprKind::ConstructRecord {
            type_name,
            type_arguments,
            fields,
            ..
        } if type_arguments.is_empty() => fields
            .iter()
            .find(|field| is(&field.value))
            .map(|field| known(field_type(program, type_name, &field.name))),
        _ => None,
    };
    found.or_else(|| node.children().any(is).then_some(Step::Unknown))
}

fn binding_type(scope: &[ScopeBinding], name: &str) -> Option<Type> {
    scope
        .iter()
        .find(|binding| binding.name == name)
        .map(|binding| binding.ty.clone())
}

fn declared_function<'a>(program: &'a dyn ProgramSource, name: &str) -> Option<&'a Function> {
    program
        .functions()
        .iter()
        .find(|function| function.name == name && function.type_parameters.is_empty())
}

fn parameter_type(program: &dyn ProgramSource, name: &str, index: usize) -> Option<Type> {
    declared_function(program, name)?
        .params
        .get(index)
        .map(|parameter| parameter.ty.clone())
}

fn field_type(program: &dyn ProgramSource, type_name: &str, field: &str) -> Option<Type> {
    let declaration = program
        .types()
        .iter()
        .find(|declaration| declaration.name == type_name)?;
    if !declaration.type_parameters.is_empty() {
        return None;
    }
    match &declaration.kind {
        TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. } => {
            fields
                .iter()
                .find(|declared| declared.name == field)
                .map(|declared| declared.ty.clone())
        }
        _ => None,
    }
}

/// The type of an operand whose type its own spelling states.
fn simple_type(
    program: &dyn ProgramSource,
    scope: &[ScopeBinding],
    operand: &Expr,
) -> Option<Type> {
    match &operand.kind {
        ExprKind::Var(name) => binding_type(scope, name),
        ExprKind::Int(_) => Some(Type::I64),
        ExprKind::Int32(_) => Some(Type::I32),
        ExprKind::Char(_) => Some(Type::Char),
        ExprKind::Uint8(_) => Some(Type::U8),
        ExprKind::Usize(_) => Some(Type::Usize),
        ExprKind::Float32(_) => Some(Type::F32),
        ExprKind::Float64(_) => Some(Type::F64),
        ExprKind::Bool(_) => Some(Type::Bool),
        ExprKind::String(_) => Some(Type::String),
        ExprKind::Call { name, .. } => {
            declared_function(program, name).map(|function| function.return_type.clone())
        }
        _ => None,
    }
}

/// Close the verifier's report over holes: every hole of `program` has exactly
/// one `SPX-T235`, and no hole is also reported as an unknown value. A hole the
/// expression verifier did not reach gets a report without scope.
pub(crate) fn complete(program: &dyn ProgramSource, diagnostics: &mut Vec<Diagnostic>) {
    let mut holes = Vec::new();
    let mut collect = |owner: &str, root: &Expr| {
        root.visit_all_nodes(&mut |node| {
            if is_hole(node) {
                holes.push((owner.to_owned(), node.clone()));
            }
        });
    };
    let mut roots = |declared: &Function| {
        for root in declared
            .requires
            .iter()
            .chain(std::iter::once(&declared.body))
            .chain(&declared.ensures)
        {
            collect(&declared.name, root);
        }
    };
    for declared in program.functions().iter() {
        roots(declared);
    }
    for declaration in program.types().iter() {
        if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
            for method in methods {
                roots(method);
            }
        }
    }
    for declaration in program.types().iter() {
        for invariant in declaration.invariants() {
            collect(&declaration.name, invariant);
        }
    }
    if holes.is_empty() {
        return;
    }
    let mut reported = Vec::new();
    diagnostics.retain(|diagnostic| {
        if diagnostic.message.starts_with("unknown value `?") {
            return false;
        }
        if diagnostic.code != CODE {
            return true;
        }
        let first = !reported.contains(&diagnostic.span);
        reported.push(diagnostic.span);
        first
    });
    for (owner, hole) in holes {
        if !reported.contains(&Some(hole.span)) {
            reported.push(Some(hole.span));
            diagnostics.push(diagnostic(program, &owner, None, None, Vec::new(), &hole));
        }
    }
}

/// The HIR validator's own refusal: no parameter or local binding of a
/// resolved program is spelled as a hole, whoever built that program.
pub(crate) fn refuse_resolved(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    let refusal = |name: &str, span| {
        Err(Diagnostic::error(
            "SPX-T235",
            format!("resolved program holds the hole `{name}`; a hole is never executable"),
            span,
        ))
    };
    let mut pending: Vec<&crate::hir::ResolvedExpr> = Vec::new();
    for function in program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    ) {
        let function: &ResolvedFunction = function;
        if let Some(parameter) = function
            .params
            .iter()
            .find(|parameter| is_hole_name(&parameter.name))
        {
            return refusal(&parameter.name, parameter.span);
        }
        pending.extend(
            function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures),
        );
        while let Some(expression) = pending.pop() {
            match &expression.kind {
                ResolvedExprKind::Block { statements, .. }
                | ResolvedExprKind::VecConstructor { statements, .. } => {
                    for statement in statements {
                        if let ResolvedStatement::Let { binding, .. }
                        | ResolvedStatement::Assign { binding, .. } = statement
                        {
                            if is_hole_name(&binding.name) {
                                return refusal(&binding.name, binding.span);
                            }
                        }
                    }
                }
                ResolvedExprKind::Closure {
                    parameters, body, ..
                } => {
                    if let Some(parameter) = parameters
                        .iter()
                        .find(|parameter| is_hole_name(&parameter.name))
                    {
                        return refusal(&parameter.name, parameter.span);
                    }
                    // The child walk below visits captures only.
                    pending.push(&**body);
                }
                _ => {}
            }
            crate::hir::push_resolved_expression_children_in_authored_order(
                expression,
                &mut pending,
            );
        }
    }
    Ok(())
}
