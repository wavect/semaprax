//! Where a refused place was transferred before its refused use (#3986).
//!
//! The verifier has already decided that the use is an error. This pass only
//! explains the decision: it never adds, removes or reorders a diagnostic. It
//! names a transfer when the source alone proves one, and stays silent when it
//! cannot, so a location is never a guess. `docs/MOVE-DIAGNOSTIC-LOCATIONS-V1.md`
//! lists the recognized transfers.

use crate::ast::{
    has_no_normal_completion, Expr, ExprKind, Function, MatchMode, MatchPattern, Param, ParamMode,
    Program, RecordMatchFieldPattern, Span, Statement, Type, TypeDeclaration, TypeDeclarationKind,
};
use crate::diagnostic::Diagnostic;

pub(super) struct Transfer {
    pub(super) span: Span,
    pub(super) label: String,
}

/// The place that an ownership refusal names, and whether only some paths
/// move it.
struct Refused {
    root: String,
    path: Vec<String>,
    /// The refusal is about the root as a whole, not about a moved field.
    whole: bool,
    conditional: bool,
    span: Span,
}

impl Refused {
    fn of(item: &Diagnostic) -> Option<Self> {
        let (prefix, suffix, conditional) = match item.code {
            "SPX-O101" => ("use of resource `", "` after ownership was moved", false),
            "SPX-O107" => (
                "resource `",
                "` may have been moved on another control-flow path",
                true,
            ),
            "SPX-O109" => ("use of partially moved place `", "`", false),
            "SPX-O110" => (
                "place `",
                "` may have been moved on another control-flow path",
                true,
            ),
            _ => return None,
        };
        let place = item.message.strip_prefix(prefix)?.strip_suffix(suffix)?;
        let mut parts = place.split('.').map(str::to_owned);
        Some(Self {
            root: parts.next()?,
            path: parts.collect(),
            whole: matches!(item.code, "SPX-O101" | "SPX-O107"),
            conditional,
            span: item.span?,
        })
    }
}

/// One alternative of an `if` or `match`, or the body of a loop.
struct Arm {
    parent: Option<usize>,
    node: usize,
    index: usize,
    /// Control never continues after this arm.
    leaves: bool,
    loop_body: bool,
}

struct Site {
    span: Span,
    path: Vec<String>,
    arm: Option<usize>,
}

struct Binder<'a> {
    start: usize,
    ty: Option<Type>,
    /// The initializer of an immutable `let` without an annotation.
    from: Option<&'a Expr>,
}

/// How many bound names one walk keeps. At the limit no type is inferred.
const MAX_NAMES: usize = 4096;

struct Walk<'a> {
    program: &'a Program,
    params: &'a [Param],
    refused: &'a Refused,
    pending: Vec<(&'a Expr, Option<usize>, bool)>,
    arms: Vec<Arm>,
    sites: Vec<Site>,
    /// End and arm of each assignment that gives the root a new value.
    renewed: Vec<(usize, Option<usize>)>,
    /// The binders of the refused root.
    binders: Vec<Binder<'a>>,
    /// Name and start of every binder in the body, up to `MAX_NAMES`.
    names: Vec<(&'a str, usize)>,
    refused_arm: Option<Option<usize>>,
}

/// The first transfer that reaches the refused use and, where the alternatives
/// of one branch move the place separately, the first one of another
/// alternative. In source order.
pub(super) fn before(program: &Program, function: &Function, item: &Diagnostic) -> Vec<Transfer> {
    let Some(refused) = Refused::of(item) else {
        return Vec::new();
    };
    let mut walk = Walk {
        program,
        params: &function.params,
        refused: &refused,
        pending: vec![(&function.body, None, true)],
        arms: Vec::new(),
        sites: Vec::new(),
        renewed: Vec::new(),
        binders: function
            .params
            .iter()
            .filter(|param| param.name == refused.root)
            .map(|param| Binder {
                start: param.span.start,
                ty: Some(param.ty.clone()),
                from: None,
            })
            .collect(),
        names: Vec::new(),
        refused_arm: None,
    };
    let mut budget = 4096usize;
    while let Some((expression, arm, moved)) = walk.pending.pop() {
        if budget == 0 || walk.pending.len() > 4096 || walk.arms.len() > 256 {
            return Vec::new();
        }
        budget -= 1;
        walk.enter(expression, arm, moved);
    }
    walk.reaching()
}

impl<'a> Walk<'a> {
    fn enter(&mut self, expression: &'a Expr, arm: Option<usize>, moved: bool) {
        if let Some((root, path)) = place(expression) {
            if root == self.refused.root {
                if (expression.span.start, expression.span.end)
                    == (self.refused.span.start, self.refused.span.end)
                {
                    self.refused_arm = Some(arm);
                }
                if moved {
                    self.sites.push(Site {
                        span: expression.span,
                        path,
                        arm,
                    });
                }
            }
        }
        match &expression.kind {
            ExprKind::Block { statements, tail } => {
                for statement in statements {
                    self.statement(statement, arm);
                }
                self.pending.push((tail, arm, moved));
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.pending.push((condition, arm, false));
                let node = self.arms.len();
                for (index, branch) in [then_branch, else_branch].into_iter().enumerate() {
                    let inner = self.arm(arm, node, index, has_no_normal_completion(branch), false);
                    self.pending.push((branch, inner, moved));
                }
            }
            ExprKind::Match {
                mode,
                scrutinee,
                arms,
            } => {
                self.pending.push((scrutinee, arm, *mode == MatchMode::Own));
                let node = self.arms.len();
                for (index, alternative) in arms.iter().enumerate() {
                    self.bind_pattern(&alternative.pattern, alternative.span.start);
                    // A failed guard falls through, so later arms follow it.
                    if let Some(guard) = &alternative.guard {
                        self.pending.push((guard, arm, false));
                    }
                    let leaves = has_no_normal_completion(&alternative.value);
                    let inner = self.arm(arm, node, index, leaves, false);
                    self.pending.push((&alternative.value, inner, moved));
                }
            }
            // A closure body is not executed when its value is constructed. Its
            // parameters and locals are not in scope outside it, so they cannot
            // shadow a name that this walk resolves.
            ExprKind::Closure { .. } => {}
            ExprKind::Call { name, args, .. } => {
                let callee = (self.program.functions.iter()).find(|item| item.name == *name);
                for (index, argument) in args.iter().enumerate() {
                    let owns = callee
                        .and_then(|callee| callee.params.get(index))
                        .is_some_and(|param| param.mode == ParamMode::Own);
                    self.pending.push((argument, arm, owns));
                }
            }
            ExprKind::ConstructRecord { .. }
            | ExprKind::ConstructVariant { .. }
            | ExprKind::UpdateRecord { .. }
            | ExprKind::LexicalExit { .. }
            | ExprKind::Try { .. }
            | ExprKind::Yield { .. } => self.children(expression, arm, true),
            _ => self.children(expression, arm, false),
        }
    }

    fn children(&mut self, expression: &'a Expr, arm: Option<usize>, moved: bool) {
        let pending = &mut self.pending;
        expression.for_each_child(|child| pending.push((child, arm, moved)));
    }

    fn bind(&mut self, name: &'a str, start: usize, ty: Option<Type>, from: Option<&'a Expr>) {
        if name == self.refused.root {
            self.binders.push(Binder { start, ty, from });
        }
        if self.names.len() < MAX_NAMES {
            self.names.push((name, start));
        }
    }

    fn bind_pattern(&mut self, pattern: &'a MatchPattern, start: usize) {
        let mut patterns = vec![pattern];
        let mut records = Vec::new();
        while let Some(pattern) = patterns.pop() {
            match pattern {
                MatchPattern::Binding { name, .. } => self.bind(name, start, None, None),
                MatchPattern::Variant { fields, .. } => {
                    for field in fields {
                        self.bind(&field.binding, start, None, None);
                    }
                }
                MatchPattern::Record { fields, .. } => records.push(fields),
                MatchPattern::Or { alternatives, .. } => patterns.extend(alternatives),
                MatchPattern::Wildcard { .. } | MatchPattern::Literal { .. } => {}
            }
        }
        while let Some(fields) = records.pop() {
            for field in fields {
                match &field.pattern {
                    RecordMatchFieldPattern::Binding { name, .. } => {
                        self.bind(name, start, None, None);
                    }
                    RecordMatchFieldPattern::Record { fields, .. } => records.push(fields),
                    RecordMatchFieldPattern::Wildcard { .. } => {}
                }
            }
        }
    }

    fn statement(&mut self, statement: &'a Statement, arm: Option<usize>) {
        let refused = self.refused;
        let root = &refused.root;
        match statement {
            Statement::Let {
                name,
                name_span,
                mutable,
                declared,
                value,
                ..
            } => {
                // Only the refused root needs a type. Searching the functions
                // for every binding would make the walk quadratic.
                let ty = if name == root {
                    declared
                        .clone()
                        .or_else(|| constructed_type(self.program, value))
                } else {
                    None
                };
                let from = (!*mutable && declared.is_none()).then_some(value);
                self.bind(name, name_span.start, ty, from);
                self.pending.push((value, arm, true));
            }
            Statement::Assign {
                name,
                field,
                value,
                span,
                ..
            } => {
                if name == root && field.is_none() {
                    self.renewed.push((span.end, arm));
                }
                self.pending.push((value, arm, true));
            }
            Statement::Unsafe { body, .. } => self.pending.push((body, arm, false)),
            Statement::While {
                condition, body, ..
            } => {
                self.pending.push((condition, arm, false));
                let inner = self.arm(arm, self.arms.len(), 0, false, true);
                self.pending.push((body, inner, false));
            }
            Statement::For {
                item,
                item_span,
                values,
                body,
                ..
            }
            | Statement::ForBorrow {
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
            } => {
                self.bind(item, item_span.start, None, None);
                if let Statement::ForBorrow {
                    index: Some(index), ..
                } = statement
                {
                    self.bind(&index.name, index.span.start, None, None);
                }
                let consumes = matches!(statement, Statement::ForOwn { .. });
                self.pending.push((values, arm, consumes));
                let inner = self.arm(arm, self.arms.len(), 0, false, true);
                self.pending.push((body, inner, false));
            }
        }
    }

    fn arm(
        &mut self,
        parent: Option<usize>,
        node: usize,
        index: usize,
        leaves: bool,
        loop_body: bool,
    ) -> Option<usize> {
        self.arms.push(Arm {
            parent,
            node,
            index,
            leaves,
            loop_body,
        });
        Some(self.arms.len() - 1)
    }

    /// `arm` and the arms around it, innermost first.
    fn around(&self, arm: Option<usize>) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(arm, move |inner| self.arms[*inner].parent)
    }

    fn encloses(&self, outer: Option<usize>, inner: Option<usize>) -> bool {
        outer.is_none_or(|outer| self.around(inner).any(|arm| arm == outer))
    }

    /// Whether the two arms are alternatives of one branch.
    fn exclusive(&self, left: Option<usize>, right: Option<usize>) -> bool {
        self.around(left).any(|left| {
            let left = &self.arms[left];
            self.around(right).any(|right| {
                let right = &self.arms[right];
                left.node == right.node && left.parent == right.parent && left.index != right.index
            })
        })
    }

    fn reaching(mut self) -> Vec<Transfer> {
        let use_start = self.refused.span.start;
        let Some(use_arm) = self.refused_arm else {
            return Vec::new();
        };
        let Some(binder) = (self.binders.iter())
            .filter(|binder| binder.start < use_start)
            .max_by_key(|binder| binder.start)
        else {
            return Vec::new();
        };
        // Without lexical scope identities, shadowing cannot be attributed safely.
        if self
            .binders
            .iter()
            .filter(|other| other.start < use_start)
            .count()
            != 1
        {
            return Vec::new();
        }
        if self.sites.len().saturating_mul(self.renewed.len().max(1)) > 16384 {
            return Vec::new();
        }
        let mut sites = std::mem::take(&mut self.sites);
        let ty = binder.ty.clone().or_else(|| self.inferred(binder));
        sites.sort_by_key(|site| site.span.start);
        sites.retain(|site| {
            let start = site.span.start;
            let renewed = self.renewed.iter().any(|(end, arm)| {
                start < *end && *end <= use_start && self.encloses(*arm, use_arm)
            });
            let left = (self.around(site.arm))
                .any(|arm| self.arms[arm].leaves && !self.encloses(Some(arm), use_arm));
            binder.start < start
                && start < use_start
                && !renewed
                && !left
                && !self.around(site.arm).any(|arm| self.arms[arm].loop_body)
                && !self.exclusive(site.arm, use_arm)
                && self.takes(&site.path, ty.as_ref())
        });
        let Some(first) = sites.first() else {
            return Vec::new();
        };
        let other = (sites.iter()).find(|site| self.exclusive(first.arm, site.arm));
        std::iter::once(first)
            .chain(other)
            .map(|site| self.transfer(site))
            .collect()
    }

    /// The type of a binder whose initializer is an `own` parameter or a field
    /// of one. Silent where an earlier binder has the name of the parameter,
    /// even if its scope has ended.
    fn inferred(&self, binder: &Binder<'_>) -> Option<Type> {
        let (root, path) = place(binder.from?)?;
        let mut params = self.params.iter().filter(|param| param.name == root);
        let param = params.next()?;
        let ambiguous = params.next().is_some()
            || self.names.len() >= MAX_NAMES
            || (self.names.iter()).any(|(name, start)| *name == root && *start < binder.start);
        if ambiguous || param.mode != ParamMode::Own {
            return None;
        }
        let mut ty = param.ty.clone();
        for field in &path {
            ty = field_type(self.program, &ty, field)?;
        }
        Some(ty)
    }

    /// Whether moving `path` explains the refusal. A whole-value refusal needs a
    /// whole-value move. A partial one needs an overlapping field that owns
    /// something, since reading a Copy field moves nothing.
    fn takes(&self, path: &[String], root: Option<&Type>) -> bool {
        if self.refused.whole {
            return path.is_empty();
        }
        if path.is_empty() || !path.iter().zip(&self.refused.path).all(|(a, b)| a == b) {
            return false;
        }
        let mut ty = root.cloned();
        for field in path {
            ty = ty.and_then(|ty| field_type(self.program, &ty, field));
        }
        ty.is_some_and(|ty| owns(self.program, ty))
    }

    fn transfer(&self, site: &Site) -> Transfer {
        let mut place = self.refused.root.clone();
        for field in &site.path {
            place.push('.');
            place.push_str(field);
        }
        let label = if self.refused.conditional {
            format!("`{place}` is moved here on one path")
        } else {
            format!("`{place}` was moved here")
        };
        Transfer {
            span: site.span,
            label,
        }
    }
}

/// The root name and the fields of `name.field.field`.
fn place(expression: &Expr) -> Option<(&str, Vec<String>)> {
    let mut current = expression;
    let mut path = Vec::new();
    while let ExprKind::Project { base, field, .. } = &current.kind {
        path.push(field.clone());
        current = base;
    }
    let ExprKind::Var(root) = &current.kind else {
        return None;
    };
    path.reverse();
    Some((root, path))
}

/// The type of an initializer that states it: a record literal or a call of a
/// function without type parameters.
fn constructed_type(program: &Program, value: &Expr) -> Option<Type> {
    match &value.kind {
        ExprKind::ConstructRecord {
            type_name,
            type_arguments,
            ..
        } => Some(Type::Named {
            name: type_name.clone(),
            arguments: type_arguments.clone(),
        }),
        ExprKind::Call { name, .. } => (program.functions.iter())
            .find(|item| item.name == *name && item.type_parameters.is_empty())
            .map(|item| item.return_type.clone()),
        _ => None,
    }
}

fn declaration<'a>(program: &'a Program, name: &str) -> Option<&'a TypeDeclaration> {
    program.types.iter().find(|item| item.name == name)
}

/// `ty`, or the argument that stands for it where it is a type parameter.
fn applied(declared: &TypeDeclaration, arguments: &[Type], ty: &Type) -> Option<Type> {
    if let Type::Named { name, .. } = ty {
        let index = (declared.type_parameters.iter()).position(|item| item.name == *name);
        if let Some(index) = index {
            return arguments.get(index).cloned();
        }
    }
    Some(ty.clone())
}

fn field_type(program: &Program, ty: &Type, field: &str) -> Option<Type> {
    let Type::Named { name, arguments } = ty else {
        return None;
    };
    let declared = declaration(program, name)?;
    let (TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. }) =
        &declared.kind
    else {
        return None;
    };
    let found = fields.iter().find(|item| item.name == field)?;
    applied(declared, arguments, &found.ty)
}

/// Whether a value of `ty` certainly can own something. A type this file does
/// not declare counts only when it is a known owning collection.
fn owns(program: &Program, ty: Type) -> bool {
    const MAX_TYPES: usize = 256;
    let mut pending = vec![ty];
    let mut seen: Vec<Type> = Vec::new();
    while let Some(ty) = pending.pop() {
        if ty.is_uniquely_owned() {
            return true;
        }
        let Type::Named { name, arguments } = &ty else {
            continue;
        };
        if seen.contains(&ty) || seen.len() == MAX_TYPES {
            continue;
        }
        match declaration(program, name) {
            Some(declared) => {
                let add = |fields: &[crate::ast::FieldDeclaration], pending: &mut Vec<Type>| {
                    pending.extend(
                        (fields.iter()).filter_map(|field| applied(declared, arguments, &field.ty)),
                    );
                };
                match &declared.kind {
                    TypeDeclarationKind::Resource { .. } => return true,
                    TypeDeclarationKind::Record { fields }
                    | TypeDeclarationKind::Class { fields, .. } => add(fields, &mut pending),
                    TypeDeclarationKind::Variant { cases } => {
                        for case in cases {
                            add(&case.fields, &mut pending);
                        }
                    }
                }
            }
            None if matches!(name.as_str(), "Vec" | "Box") => return true,
            None if matches!(name.as_str(), "Option" | "Result") => {
                pending.extend(arguments.iter().cloned());
            }
            None => {}
        }
        seen.push(ty);
    }
    false
}
