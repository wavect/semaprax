//! Repeated writes of a program that prints: parse-level choice of the
//! cumulative `stdout_append` / `stderr_append` over `stdout_write` /
//! `stderr_write` (`docs/PRINTLN-V1.md`).
//!
//! `stdout_write` cannot fail because one path executes it once. When a
//! program whose `main` prints writes twice on a path, inside a loop or in a
//! function that calls itself, its writes become the existing status-bearing
//! appends, which share one runtime budget. Every program this rewrites was refused with `SPX-T269` before, so
//! no accepted program changes. A loop needs a named byte view; the rewrite
//! names it.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    Expr, ExprKind, Function, LetSyntax, Program, Statement, Type, TypeDeclaration,
    TypeDeclarationKind,
};
use crate::command_io_ops::{
    STDERR_APPEND_NAME, STDERR_WRITE_EFFECT, STDERR_WRITE_NAME, STDOUT_APPEND_NAME,
    STDOUT_WRITE_EFFECT,
};
use crate::host_io_ops::STDOUT_WRITE_NAME;

use super::Parser;

/// The most writes one path of a body executes, per channel.
#[derive(Clone, Copy, Default)]
struct Writes {
    stdout: usize,
    stderr: usize,
    /// A write in a loop body, or in a function called from one or on a call
    /// cycle.
    looped: bool,
}

impl Writes {
    fn then(self, next: Self) -> Self {
        Self {
            stdout: self.stdout.saturating_add(next.stdout),
            stderr: self.stderr.saturating_add(next.stderr),
            looped: self.looped || next.looped,
        }
    }

    fn or(self, other: Self) -> Self {
        Self {
            stdout: self.stdout.max(other.stdout),
            stderr: self.stderr.max(other.stderr),
            looped: self.looped || other.looped,
        }
    }

    fn any(self) -> bool {
        self.stdout + self.stderr != 0
    }

    fn repeated(self) -> bool {
        self.looped || self.stdout > 1 || self.stderr > 1
    }

    /// Both channels on one path. Two lines of `println` and `eprintln` have
    /// no static bound for the budget the channels share, so they were
    /// `SPX-T269` too.
    fn mixed(self) -> bool {
        self.stdout != 0 && self.stderr != 0
    }
}

/// The class that declares a method, `None` for a function, and the name.
type Callee<'a> = (Option<&'a str>, &'a str);

/// Which functions a function calls. Every callee has an entry too.
type Calls<'a> = BTreeMap<Callee<'a>, BTreeSet<Callee<'a>>>;

struct Census<'a> {
    functions: BTreeMap<Callee<'a>, &'a Function>,
    types: BTreeMap<&'a str, &'a TypeDeclaration>,
    /// The function whose body is being read.
    current: Callee<'a>,
    /// Names in scope with the record or class that they hold, where it is
    /// certain. No name shadows another one, so a name found here is this one.
    scope: Vec<(&'a str, &'a str)>,
    /// `None` while a function is being counted, so a call cycle ends.
    known: BTreeMap<Callee<'a>, Option<Writes>>,
    /// The calls whose callee is certain.
    edges: Calls<'a>,
    /// Functions on a call cycle, or between two. The first function counted of
    /// a call cycle holds the writes of the whole cycle.
    cycles: BTreeSet<Callee<'a>>,
    /// Open calls, bounded by [`MAX_CALLS`].
    calls: usize,
}

/// A run stops at 256 nested calls, so no deeper call chain is followed.
const MAX_CALLS: usize = 256;

/// The calls without the functions that reach no cycle, each turned around.
/// Done twice, it leaves the cycles and what lies between two of them.
fn turned<'a>(calls: &Calls<'a>) -> Calls<'a> {
    let mut callers = Calls::new();
    let mut open = BTreeMap::new();
    let mut ready = Vec::new();
    for (caller, callees) in calls {
        callers.entry(*caller).or_default();
        for callee in callees {
            callers.entry(*callee).or_default().insert(*caller);
        }
        open.insert(*caller, callees.len());
        if callees.is_empty() {
            ready.push(*caller);
        }
    }
    while let Some(done) = ready.pop() {
        for caller in callers.remove(&done).unwrap_or_default() {
            if let Some(left) = open.get_mut(&caller) {
                *left -= 1;
                if *left == 0 {
                    ready.push(caller);
                }
            }
        }
    }
    callers
}

fn type_name(ty: &Type) -> Option<&str> {
    match ty {
        Type::Named { name, .. } => Some(name),
        _ => None,
    }
}

impl<'a> Census<'a> {
    /// What `find` gives for the class `name` or its nearest ancestor.
    fn inherited<T>(
        &self,
        name: &'a str,
        find: impl Fn(&'a TypeDeclaration) -> Option<T>,
    ) -> Option<T> {
        let mut name = name;
        // A chain is no longer than the types; an inheritance cycle ends here.
        for _ in 0..self.types.len() {
            let declaration = *self.types.get(name)?;
            if let Some(found) = find(declaration) {
                return Some(found);
            }
            name = type_name(declaration.extends.as_ref()?)?;
        }
        None
    }

    fn declaring(&self, class: &'a str, method: &'a str) -> Option<Callee<'a>> {
        self.inherited(class, |declaration| {
            let callee = (Some(declaration.name.as_str()), method);
            self.functions.contains_key(&callee).then_some(callee)
        })
    }

    /// The record or class that `value` certainly is.
    fn class(&self, value: &'a Expr) -> Option<&'a str> {
        match &value.kind {
            ExprKind::Var(name) => {
                let bound = self.scope.iter().rev().find(|(known, _)| known == name);
                bound.map(|(_, class)| *class)
            }
            ExprKind::ConstructRecord { type_name, .. } => Some(type_name),
            ExprKind::Project { base, field, .. } => {
                self.inherited(self.class(base)?, |declaration| match &declaration.kind {
                    TypeDeclarationKind::Record { fields, .. }
                    | TypeDeclarationKind::Class { fields, .. } => fields
                        .iter()
                        .find(|known| known.name == *field)
                        .and_then(|known| type_name(&known.ty)),
                    _ => None,
                })
            }
            ExprKind::Call { name, .. } => {
                let callee: Callee<'a> = (None, name);
                type_name(&self.functions.get(&callee)?.return_type)
            }
            ExprKind::MethodCall {
                receiver, method, ..
            } => {
                let callee = self.declaring(self.class(receiver)?, method)?;
                type_name(&self.functions.get(&callee)?.return_type)
            }
            _ => None,
        }
    }

    /// The call of a method. Where the class of the receiver is not certain,
    /// the methods of this name count as the largest and make no cycle.
    fn method(&mut self, class: Option<&'a str>, method: &'a str, in_loop: bool) -> Writes {
        if let Some(callee) = class.and_then(|class| self.declaring(class, method)) {
            return self.call(callee, in_loop);
        }
        let named: Vec<_> = self
            .functions
            .keys()
            .filter(|(owner, name)| owner.is_some() && *name == method)
            .copied()
            .collect();
        if let [callee] = named[..] {
            return self.call(callee, in_loop);
        }
        let mut writes = Writes::default();
        for callee in named {
            writes = writes.or(self.function(callee));
        }
        writes.looped |= in_loop && writes.any();
        writes
    }

    fn call(&mut self, callee: Callee<'a>, in_loop: bool) -> Writes {
        if self.functions.contains_key(&callee) {
            self.edges.entry(self.current).or_default().insert(callee);
            self.edges.entry(callee).or_default();
        }
        let mut writes = self.function(callee);
        writes.looped |= in_loop && writes.any();
        writes
    }

    fn function(&mut self, name: Callee<'a>) -> Writes {
        let Some(function) = self.functions.get(&name).copied() else {
            return Writes::default();
        };
        if let Some(known) = self.known.get(&name) {
            return known.unwrap_or_default();
        }
        if self.calls == MAX_CALLS {
            return Writes::default();
        }
        self.calls += 1;
        self.known.insert(name, None);
        let params = function
            .params
            .iter()
            .filter_map(|param| Some((param.name.as_str(), type_name(&param.ty)?)))
            .collect();
        let scope = std::mem::replace(&mut self.scope, params);
        let current = std::mem::replace(&mut self.current, name);
        let mut writes = self.expression(&function.body, false);
        self.current = current;
        self.scope = scope;
        self.calls -= 1;
        writes.looped |= writes.any() && self.cycles.contains(&name);
        self.known.insert(name, Some(writes));
        writes
    }

    fn expression(&mut self, value: &'a Expr, in_loop: bool) -> Writes {
        let mut writes = Writes::default();
        match &value.kind {
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let taken = self.expression(then_branch, in_loop);
                let other = self.expression(else_branch, in_loop);
                return self.expression(condition, in_loop).then(taken.or(other));
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                for arm in arms {
                    writes = writes.or(self.expression(&arm.value, in_loop));
                }
                return self.expression(scrutinee, in_loop).then(writes);
            }
            ExprKind::Block { statements, tail } => {
                let outer = self.scope.len();
                for statement in statements {
                    let first = statement
                        .child(0)
                        .map(|child| self.expression(child, in_loop));
                    writes = writes.then(first.unwrap_or_default());
                    if let Some(body) = statement.child(1) {
                        writes = writes.then(self.expression(body, true));
                    }
                    if let Statement::Let {
                        name,
                        declared,
                        value,
                        ..
                    } = statement
                    {
                        let class = match declared {
                            Some(declared) => type_name(declared),
                            None => self.class(value),
                        };
                        self.scope.extend(class.map(|class| (name.as_str(), class)));
                    }
                }
                writes = writes.then(self.expression(tail, in_loop));
                self.scope.truncate(outer);
                return writes;
            }
            ExprKind::Call { name, .. } => {
                let write = match name.as_str() {
                    STDOUT_WRITE_NAME => Writes {
                        stdout: 1,
                        stderr: 0,
                        looped: in_loop,
                    },
                    STDERR_WRITE_NAME => Writes {
                        stdout: 0,
                        stderr: 1,
                        looped: in_loop,
                    },
                    name => self.call((None, name), in_loop),
                };
                writes = writes.then(write);
            }
            ExprKind::MethodCall {
                receiver, method, ..
            } => {
                let class = self.class(receiver);
                writes = writes.then(self.method(class, method, in_loop));
            }
            ExprKind::SuperMethod { method, .. } => {
                let class = self.current.0.and_then(|class| self.types.get(class));
                let parent = class.and_then(|class| type_name(class.extends.as_ref()?));
                writes = writes.then(self.method(parent, method, in_loop));
            }
            _ => {}
        }
        let mut index = 0;
        while let Some(child) = value.child(index) {
            writes = writes.then(self.expression(child, in_loop));
            index += 1;
        }
        writes
    }
}

fn methods(program: &Program) -> impl Iterator<Item = &Function> {
    program
        .types
        .iter()
        .flat_map(|declaration| match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        })
}

/// Whether `main` prints and some function writes repeatedly, or, in a
/// program that spells `println` or `eprintln`, to both channels on one path.
pub(super) fn repeats(program: &Program, appended: bool, printed: bool) -> bool {
    let mut functions = BTreeMap::<Callee, &Function>::new();
    for function in &program.functions {
        functions.insert((None, function.name.as_str()), function);
    }
    for declaration in &program.types {
        if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
            for method in methods {
                let class = Some(declaration.name.as_str());
                functions.insert((class, method.name.as_str()), method);
            }
        }
    }
    let names: Vec<_> = functions.keys().copied().collect();
    let types = program.types.iter();
    let mut census = Census {
        functions,
        types: types.map(|item| (item.name.as_str(), item)).collect(),
        current: (None, "main"),
        scope: Vec::new(),
        known: BTreeMap::new(),
        edges: Calls::new(),
        cycles: BTreeSet::new(),
        calls: 0,
    };
    // The first count finds the calls, the second one knows the cycles.
    for name in &names {
        census.function(*name);
    }
    census.cycles = turned(&turned(&census.edges)).into_keys().collect();
    census.known.clear();
    if !census.function((None, "main")).any() {
        return false;
    }
    appended
        || names.into_iter().any(|name| {
            let writes = census.function(name);
            writes.repeated() || (printed && writes.mixed())
        })
}

impl Parser {
    /// Rewrite the writes of a printing program that repeats them.
    pub(super) fn repeated_writes(&mut self, program: &mut Program) {
        let output = [STDOUT_WRITE_EFFECT, STDERR_WRITE_EFFECT];
        let permits = &program.permits;
        if !permits.iter().any(|name| output.contains(&name.as_str()))
            || !permits.iter().all(|name| {
                crate::source_command::admits_single_file(name)
                    || crate::source_verify::provider_mode::restricted(name).is_some()
                    || crate::source_grants::needs_flag(name)
            })
        {
            return;
        }
        // `println` beside an authored append, as canonical text prints it.
        let mut appended = false;
        if !self.strings.printed.is_empty() {
            for function in program.functions.iter().chain(methods(program)) {
                function.body.visit_calls(&mut |name, _| {
                    appended |= matches!(name, STDOUT_APPEND_NAME | STDERR_APPEND_NAME);
                });
            }
        }
        if !repeats(program, appended, !self.strings.printed.is_empty()) {
            return;
        }
        for function in &mut program.functions {
            self.append_writes(&mut function.body, false);
        }
        for declaration in &mut program.types {
            if let TypeDeclarationKind::Class { methods, .. } = &mut declaration.kind {
                for method in methods {
                    self.append_writes(&mut method.body, false);
                }
            }
        }
    }

    fn append_writes(&mut self, value: &mut Expr, in_loop: bool) {
        let span = value.span;
        match &mut value.kind {
            ExprKind::Call { name, args, .. } => {
                for argument in args.iter_mut() {
                    self.append_writes(argument, in_loop);
                }
                let append = match name.as_str() {
                    STDOUT_WRITE_NAME => STDOUT_APPEND_NAME,
                    STDERR_WRITE_NAME => STDERR_APPEND_NAME,
                    _ => return,
                };
                append.clone_into(name);
                if in_loop && args.len() == 1 && !matches!(args[0].kind, ExprKind::Var(_)) {
                    let view = self.named_view(&mut args[0]);
                    let write = std::mem::replace(&mut value.kind, ExprKind::Bool(false));
                    value.kind = ExprKind::Block {
                        statements: vec![view],
                        tail: Box::new(Expr { kind: write, span }),
                    };
                }
            }
            ExprKind::Block { statements, tail } => {
                for statement in statements.iter_mut() {
                    match statement {
                        Statement::Let { value, .. } | Statement::Assign { value, .. } => {
                            self.append_writes(value, in_loop);
                        }
                        Statement::Unsafe { body, .. } => self.append_writes(body, in_loop),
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
                            self.append_writes(head, in_loop);
                            self.append_writes(body, true);
                        }
                    }
                }
                self.append_writes(tail, in_loop);
                // `println` already is a block: keep one block, not two.
                if let ExprKind::Block {
                    statements: view,
                    tail: write,
                } = &mut tail.kind
                {
                    if self.strings.printed.contains(&(span.start, span.end)) && view.len() == 1 {
                        statements.append(view);
                        let write = std::mem::replace(
                            write.as_mut(),
                            Expr {
                                kind: ExprKind::Bool(false),
                                span,
                            },
                        );
                        **tail = write;
                    }
                }
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                for child in [condition, then_branch, else_branch] {
                    self.append_writes(child, in_loop);
                }
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.append_writes(scrutinee, in_loop);
                for arm in arms {
                    if let Some(guard) = &mut arm.guard {
                        self.append_writes(guard, in_loop);
                    }
                    self.append_writes(&mut arm.value, in_loop);
                }
            }
            ExprKind::Binary { left, right, .. } => {
                self.append_writes(left, in_loop);
                self.append_writes(right, in_loop);
            }
            ExprKind::LexicalExit { value, .. } => {
                if let Some(value) = value {
                    self.append_writes(value, in_loop);
                }
            }
            ExprKind::VecConstructor { value: child, .. }
            | ExprKind::Closure { body: child, .. }
            | ExprKind::Unary { value: child, .. }
            | ExprKind::Try { operand: child }
            | ExprKind::Project { base: child, .. }
            | ExprKind::Yield { request: child } => self.append_writes(child, in_loop),
            ExprKind::MethodCall { receiver, args, .. } => {
                self.append_writes(receiver, in_loop);
                for argument in args {
                    self.append_writes(argument, in_loop);
                }
            }
            ExprKind::SuperMethod { args, .. } => {
                for argument in args {
                    self.append_writes(argument, in_loop);
                }
            }
            ExprKind::ConstructRecord { fields, .. }
            | ExprKind::ConstructVariant { fields, .. } => {
                for field in fields {
                    self.append_writes(&mut field.value, in_loop);
                }
            }
            ExprKind::UpdateRecord { base, fields } => {
                self.append_writes(base, in_loop);
                for field in fields {
                    self.append_writes(&mut field.value, in_loop);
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

    /// Move `argument` into a fresh immutable name and leave a use of it.
    fn named_view(&mut self, argument: &mut Expr) -> Statement {
        let name = self.discard_name();
        let span = argument.span;
        let value = std::mem::replace(
            argument,
            Expr {
                kind: ExprKind::Var(name.clone()),
                span,
            },
        );
        Statement::Let {
            syntax: LetSyntax::Authored,
            name,
            name_span: span,
            mutable: false,
            declared: None,
            value,
            span,
        }
    }
}

/// Source ranges of the `println` calls of a file.
pub(super) type Printed = BTreeSet<(usize, usize)>;
