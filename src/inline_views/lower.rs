//! Lowers the accepted calls of inline view helpers in one function.
//!
//! An accepted call is the whole initializer of an authored immutable `let`
//! in the function body or an admitted `if` arm: `let part = view_prefix(input);`.
//! Each such initializer is rewritten in the parsed tree to the alias `input`
//! or to `byte_range(input, <start>usize, <end>)`, where the end is a `usize`
//! literal or `byte_len` of the view that the same step reads. A helper with several
//! range steps gets one fresh immutable alias for each step before the last,
//! and each step ranges over the preceding alias. Every other mention of
//! a helper's name in the body or the contracts is refused, and so is every
//! local that takes a helper's name. Nothing is rewritten and no site is
//! recorded unless the whole function is accepted.
//!
//! Each helper gets one fresh immutable alias per argument, in
//! source order, before any range alias and the `let`. The range chain or the
//! initializer then reads only the alias of the input that the result
//! borrows. The other alias keeps its
//! argument in the checked tree, and its borrow ends before the next use.
//!
//! A window helper takes one slice and two `usize` endpoints. Its endpoint
//! aliases are typed `usize` snapshots, and its one range reads those aliases
//! as its start and end, never the authored names.

use std::collections::BTreeMap;

use super::{RangeEnd, Site, Template, ViewOrigin};
use crate::ast::{
    Expr, ExprKind, Function, LetSyntax, MatchPattern, RecordMatchFieldPattern,
    RecordMatchPatternField, Span, Statement, Type,
};
use crate::byte_ops::{LEN_NAME, RANGE_NAME};
use crate::diagnostic::Diagnostic;

const CODE: &str = "SPX-Y108";

/// The slice, the start and the end of a window helper.
const WINDOW_ARITY: usize = 3;

const SHAPE_HELP: &str = "write the call as the whole initializer of an immutable `let` in the \
     function body or an admitted `if` arm, with one named argument per helper parameter: \
     `let part = view_prefix(input);`";
const SHADOW_HELP: &str = "rename the local; inside a function that is projected, a view helper's \
     name may only be called";

/// One accepted call: the statement it initializes and its lowering.
struct Planned {
    /// The range steps in evaluation order, empty for a plain alias.
    ranges: Vec<(RangeEnd, RangeEnd)>,
    site: Site,
}

impl Planned {
    /// Rewrites the accepted initializer. The argument aliases and then the
    /// intermediate ranges go to `lowered`, ahead of the statement that owns
    /// `value`.
    fn apply(self, value: &mut Expr, alias_prefix: &str, lowered: &mut Vec<Statement>) -> Site {
        let Self {
            ranges, mut site, ..
        } = self;
        let span = value.span;
        let ExprKind::Call { name, args, .. } = &mut value.kind else {
            return site;
        };
        // Each actual has to meet the declared type, even if the body
        // selects a different argument or the caller ignores the result.
        // Only a window helper has three inputs, and its last two are offsets.
        let window = args.len() == WINDOW_ARITY;
        for (input, argument) in args.iter_mut().enumerate() {
            let alias = format!("{alias_prefix}_{input}");
            let place = argument.span;
            let read = Expr {
                kind: ExprKind::Var(alias.clone()),
                span: place,
            };
            lowered.push(Statement::Let {
                syntax: LetSyntax::Authored,
                name: alias.clone(),
                name_span: place,
                mutable: false,
                declared: Some(if window && input > 0 {
                    Type::Usize
                } else {
                    Type::SliceU8
                }),
                value: std::mem::replace(argument, read),
                span: place,
            });
            site.aliases.push(alias);
        }
        args.swap(0, site.input);
        args.truncate(1);
        let Some((&last, earlier)) = ranges.split_last() else {
            let selected = site.aliases.get(site.input).unwrap_or(&site.argument);
            value.kind = ExprKind::Var(selected.clone());
            return site;
        };
        // Every step keeps its own bounds check against the view before it.
        // Flattening the chain would accept an inner range that must fail.
        for (step, &bounds) in earlier.iter().enumerate() {
            let alias = format!("{alias_prefix}_r{step}");
            let read = Expr {
                kind: ExprKind::Var(alias.clone()),
                span,
            };
            let mut step_args = std::mem::replace(args, vec![read]);
            push_bounds(&mut step_args, bounds, &site.aliases, span);
            lowered.push(Statement::Let {
                syntax: LetSyntax::Authored,
                name: alias.clone(),
                name_span: span,
                mutable: false,
                declared: Some(Type::SliceU8),
                value: Expr {
                    kind: ExprKind::Call {
                        name: RANGE_NAME.to_owned(),
                        type_arguments: Vec::new(),
                        args: step_args,
                    },
                    span,
                },
                span,
            });
            site.range_aliases.push(alias);
        }
        RANGE_NAME.clone_into(name);
        push_bounds(args, last, &site.aliases, span);
        site
    }
}

/// `args` holds only the view that this step reads. A symbolic end measures
/// that same view, so an outer step never sees the length of an earlier one.
/// A parameter bound reads the snapshot of that argument in `aliases`;
/// `accepted` admits only the indices of a window helper.
fn push_bounds(
    args: &mut Vec<Expr>,
    (start, end): (RangeEnd, RangeEnd),
    aliases: &[String],
    span: Span,
) {
    let bounds = [start, end].map(|bound| Expr {
        kind: match bound {
            RangeEnd::Literal(offset) => ExprKind::Usize(offset),
            RangeEnd::ByteLen => ExprKind::Call {
                name: LEN_NAME.to_owned(),
                type_arguments: Vec::new(),
                args: args.clone(),
            },
            RangeEnd::Parameter(input) => ExprKind::Var(aliases[input].clone()),
        },
        span,
    });
    args.extend(bounds);
}

/// Whether the ranges fit the arity. A window is exactly one range from the
/// second to the third parameter of its first one. No other helper has a
/// parameter bound.
fn consistent(origin: &ViewOrigin) -> bool {
    if origin.arity == WINDOW_ARITY {
        origin.input == 0
            && matches!(
                origin.ranges.as_slice(),
                [(RangeEnd::Parameter(1), RangeEnd::Parameter(2))]
            )
    } else {
        !origin.ranges.iter().any(|(start, end)| {
            matches!(start, RangeEnd::Parameter(_)) || matches!(end, RangeEnd::Parameter(_))
        })
    }
}

/// `fresh_prefix` is a valid start of a local name that occurs nowhere in the
/// authored source. An argument alias appends the site index and the input
/// index. An intermediate range alias appends the site index and `r<step>`.
pub(super) fn lower(
    function: &mut Function,
    templates: &BTreeMap<String, Template>,
    sites: &mut Vec<Site>,
    fresh_prefix: &str,
) -> Result<(), Diagnostic> {
    if templates.is_empty() {
        return Ok(());
    }
    let mut scan = Scan {
        templates,
        pending: Vec::new(),
        range_binder: None,
        len_binder: None,
    };
    for param in &function.params {
        scan.binder(&param.name, param.span)?;
    }
    for clause in function.requires.iter().chain(&function.ensures) {
        scan.expression(clause)?;
    }

    let mut planned = Vec::new();
    if matches!(&function.body.kind, ExprKind::Block { .. }) {
        scan_block(
            &function.body,
            &function.stable_id,
            &mut scan,
            &mut planned,
            sites.len(),
        )?;
    } else {
        scan.expression(&function.body)?;
    }

    // A ranged lowering names the compiler's `byte_range`. A local of that
    // name would receive the call instead.
    if let Some(span) = scan.range_binder {
        if planned.iter().any(|plan| !plan.ranges.is_empty()) {
            return Err(refuse(
                format!(
                    "local `{RANGE_NAME}` hides the operation that a ranged view helper lowers to"
                ),
                span,
                "rename the local; a function that calls a ranged view helper cannot bind \
                 `byte_range`",
            ));
        }
    }
    // The same holds for `byte_len`, which only a symbolic end names.
    if let Some(span) = scan.len_binder {
        if planned.iter().any(|plan| {
            plan.ranges.iter().any(|(start, end)| {
                matches!(start, RangeEnd::ByteLen) || matches!(end, RangeEnd::ByteLen)
            })
        }) {
            return Err(refuse(
                format!(
                    "local `{LEN_NAME}` hides the operation that a suffix view helper lowers to"
                ),
                span,
                "rename the local; a function that calls a suffix view helper cannot bind \
                 `byte_len`",
            ));
        }
    }

    if planned.is_empty() {
        return Ok(());
    }
    let mut plans = planned.into_iter();
    lower_block(
        &mut function.body,
        &function.stable_id,
        templates,
        sites,
        fresh_prefix,
        &mut plans,
    )?;
    if let Some(extra) = plans.next() {
        return Err(refuse(
            "unmatched inline view plan".to_string(),
            extra.site.span,
            SHAPE_HELP,
        ));
    }
    Ok(())
}

/// Scan an admitted block without mutating it. Only an immutable let whose
/// entire initializer is an if, or an if in tail position, opens nested arms.
fn scan_block<'a>(
    block: &'a Expr,
    caller: &str,
    scan: &mut Scan<'a>,
    planned: &mut Vec<Planned>,
    prior_sites: usize,
) -> Result<(), Diagnostic> {
    let ExprKind::Block { statements, tail } = &block.kind else {
        return scan.expression(block);
    };
    for statement in statements {
        scan.statement_binders(statement)?;
        if let Some((ranges, site)) = accepted(statement, caller, scan.templates)? {
            if prior_sites + planned.len() >= 256 {
                return Err(refuse(
                    "too many inline view calls".to_owned(),
                    site.span,
                    "use at most 256 inline view calls in one module",
                ));
            }
            planned.push(Planned { ranges, site });
        } else if let Statement::Let {
            syntax: LetSyntax::Authored,
            mutable: false,
            value,
            ..
        } = statement
        {
            if matches!(&value.kind, ExprKind::If { .. }) {
                scan_if(value, caller, scan, planned, prior_sites)?;
            } else {
                scan.expression(value)?;
            }
        } else {
            for child in 0..statement.child_count() {
                if let Some(child) = statement.child(child) {
                    scan.expression(child)?;
                }
            }
        }
    }
    if matches!(&tail.kind, ExprKind::If { .. }) {
        scan_if(tail, caller, scan, planned, prior_sites)
    } else {
        scan.expression(tail)
    }
}

fn scan_if<'a>(
    expression: &'a Expr,
    caller: &str,
    scan: &mut Scan<'a>,
    planned: &mut Vec<Planned>,
    prior_sites: usize,
) -> Result<(), Diagnostic> {
    let ExprKind::If {
        condition,
        then_branch,
        else_branch,
    } = &expression.kind
    else {
        return scan.expression(expression);
    };
    scan.expression(condition)?;
    for branch in [then_branch, else_branch] {
        match &branch.kind {
            ExprKind::Block { .. } => scan_block(branch, caller, scan, planned, prior_sites)?,
            ExprKind::If { .. } => scan_if(branch, caller, scan, planned, prior_sites)?,
            _ => scan.expression(branch)?,
        }
    }
    Ok(())
}

/// Replay the same lexical traversal after all refusals have been checked.
fn lower_block(
    block: &mut Expr,
    caller: &str,
    templates: &BTreeMap<String, Template>,
    sites: &mut Vec<Site>,
    fresh_prefix: &str,
    plans: &mut impl Iterator<Item = Planned>,
) -> Result<(), Diagnostic> {
    let ExprKind::Block { statements, tail } = &mut block.kind else {
        return Ok(());
    };
    let authored = std::mem::take(statements);
    statements.reserve(authored.len());
    for mut statement in authored {
        if accepted(&statement, caller, templates)?.is_some() {
            let plan = plans.next().ok_or_else(|| {
                refuse(
                    "missing inline view plan".to_string(),
                    block.span,
                    SHAPE_HELP,
                )
            })?;
            if let Statement::Let { value, .. } = &mut statement {
                let alias_prefix = format!("{fresh_prefix}{}", sites.len());
                sites.push(plan.apply(value, &alias_prefix, statements));
            }
        } else if let Statement::Let {
            syntax: LetSyntax::Authored,
            mutable: false,
            value,
            ..
        } = &mut statement
        {
            if matches!(&value.kind, ExprKind::If { .. }) {
                lower_if(value, caller, templates, sites, fresh_prefix, plans)?;
            }
        }
        statements.push(statement);
    }
    if matches!(&tail.kind, ExprKind::If { .. }) {
        lower_if(tail, caller, templates, sites, fresh_prefix, plans)?;
    }
    Ok(())
}

fn lower_if(
    expression: &mut Expr,
    caller: &str,
    templates: &BTreeMap<String, Template>,
    sites: &mut Vec<Site>,
    fresh_prefix: &str,
    plans: &mut impl Iterator<Item = Planned>,
) -> Result<(), Diagnostic> {
    let ExprKind::If {
        then_branch,
        else_branch,
        ..
    } = &mut expression.kind
    else {
        return Ok(());
    };
    for branch in [then_branch, else_branch] {
        match &branch.kind {
            ExprKind::Block { .. } => {
                lower_block(branch, caller, templates, sites, fresh_prefix, plans)?
            }
            ExprKind::If { .. } => lower_if(branch, caller, templates, sites, fresh_prefix, plans)?,
            _ => {}
        }
    }
    Ok(())
}

/// The lowering and the site of `statement` if its initializer is a call of a
/// helper. Such a statement must have the accepted shape exactly.
fn accepted(
    statement: &Statement,
    caller: &str,
    templates: &BTreeMap<String, Template>,
) -> Result<Option<(Vec<(RangeEnd, RangeEnd)>, Site)>, Diagnostic> {
    let Statement::Let {
        syntax,
        name: binding,
        mutable,
        declared,
        value,
        ..
    } = statement
    else {
        return Ok(None);
    };
    let ExprKind::Call {
        name: helper,
        type_arguments,
        args,
    } = &value.kind
    else {
        return Ok(None);
    };
    let Some(template) = templates.get(helper) else {
        return Ok(None);
    };
    if *syntax != LetSyntax::Authored {
        return Err(refuse(
            format!("call of view helper `{helper}` does not initialize a plain `let`"),
            value.span,
            SHAPE_HELP,
        ));
    }
    if *mutable {
        return Err(refuse(
            format!("view helper `{helper}` initializes the mutable binding `{binding}`"),
            value.span,
            "remove `mut`; a projected view is an immutable binding",
        ));
    }
    if declared.as_ref().is_some_and(|ty| *ty != Type::SliceU8) {
        return Err(refuse(
            format!("binding `{binding}` of view helper `{helper}` declares another type"),
            value.span,
            "omit the annotation or write `Slice<u8>`; a projected view has exactly that type",
        ));
    }
    if !type_arguments.is_empty() {
        return Err(refuse(
            format!("call of view helper `{helper}` has type arguments"),
            value.span,
            "remove the type arguments; a view helper is not generic",
        ));
    }
    let expected = match template.origin.arity {
        1 => "one",
        2 => "two",
        WINDOW_ARITY => "three",
        _ => {
            return Err(refuse(
                format!(
                    "view helper `{helper}` does not take one or two views, or one view and two \
                     offsets"
                ),
                value.span,
                SHAPE_HELP,
            ));
        }
    };
    if !consistent(&template.origin) {
        return Err(refuse(
            format!("range of view helper `{helper}` does not match its parameters"),
            value.span,
            SHAPE_HELP,
        ));
    }
    if args.len() != template.origin.arity {
        return Err(refuse(
            format!(
                "call of view helper `{helper}` has {} arguments, not {expected}",
                args.len()
            ),
            value.span,
            SHAPE_HELP,
        ));
    }
    // Every argument is checked, also one that the result does not borrow.
    let mut arguments = Vec::with_capacity(args.len());
    for argument in args {
        match &argument.kind {
            ExprKind::Var(name) if !templates.contains_key(name) => arguments.push(name.clone()),
            _ => {
                return Err(refuse(
                    format!("argument of view helper `{helper}` is not a named local"),
                    argument.span,
                    "bind the argument with `let` first and pass that name",
                ));
            }
        }
    }
    let Some(argument) = arguments.get(template.origin.input).cloned() else {
        return Err(refuse(
            format!("result of view helper `{helper}` borrows no argument of this call"),
            value.span,
            SHAPE_HELP,
        ));
    };
    Ok(Some((
        template.origin.ranges.clone(),
        Site {
            caller: caller.to_owned(),
            helper: template.id.clone(),
            argument,
            arguments,
            input: template.origin.input,
            aliases: Vec::new(),
            range_aliases: Vec::new(),
            binding: binding.clone(),
            span: value.span,
        },
    )))
}

/// Refuses every mention of a helper outside the accepted calls. The walk
/// keeps its own worklist, so source depth does not reach the host stack.
struct Scan<'a> {
    templates: &'a BTreeMap<String, Template>,
    pending: Vec<&'a Expr>,
    /// The first local named `byte_range`, refused only beside a ranged call.
    range_binder: Option<Span>,
    /// The first local named `byte_len`, refused only beside a symbolic end.
    len_binder: Option<Span>,
}

impl<'a> Scan<'a> {
    fn binder(&mut self, name: &str, span: Span) -> Result<(), Diagnostic> {
        if self.templates.contains_key(name) {
            return Err(refuse(
                format!("local `{name}` hides view helper `{name}`"),
                span,
                SHADOW_HELP,
            ));
        }
        if name == RANGE_NAME && self.range_binder.is_none() {
            self.range_binder = Some(span);
        }
        if name == LEN_NAME && self.len_binder.is_none() {
            self.len_binder = Some(span);
        }
        Ok(())
    }

    fn mention(&self, name: &str, span: Span, what: &str) -> Result<(), Diagnostic> {
        if self.templates.contains_key(name) {
            return Err(refuse(
                format!("view helper `{name}` is {what}"),
                span,
                SHAPE_HELP,
            ));
        }
        Ok(())
    }

    fn statement_binders(&mut self, statement: &Statement) -> Result<(), Diagnostic> {
        match statement {
            Statement::Let {
                name, name_span, ..
            } => self.binder(name, *name_span),
            // An assignment targets the name and binds nothing, but the target
            // would be a local that hides the helper.
            Statement::Assign {
                name, name_span, ..
            } => self.binder(name, *name_span),
            Statement::For {
                item, item_span, ..
            }
            | Statement::ForOwn {
                item, item_span, ..
            } => self.binder(item, *item_span),
            Statement::ForBorrow {
                item,
                item_span,
                index,
                ..
            } => {
                self.binder(item, *item_span)?;
                match index {
                    Some(index) => self.binder(&index.name, index.span),
                    None => Ok(()),
                }
            }
            Statement::Unsafe { .. } | Statement::While { .. } => Ok(()),
        }
    }

    fn pattern_binders(&mut self, pattern: &MatchPattern) -> Result<(), Diagnostic> {
        let mut patterns = vec![pattern];
        let mut records: Vec<&[RecordMatchPatternField]> = Vec::new();
        while let Some(pattern) = patterns.pop() {
            match pattern {
                MatchPattern::Variant { fields, .. } => {
                    for field in fields {
                        self.binder(&field.binding, field.binding_span)?;
                    }
                }
                MatchPattern::Record { fields, .. } => records.push(fields),
                MatchPattern::Or { alternatives, .. } => patterns.extend(alternatives.iter().rev()),
                MatchPattern::Binding { name, span } => self.binder(name, *span)?,
                MatchPattern::Wildcard { .. } | MatchPattern::Literal { .. } => {}
            }
            while let Some(fields) = records.pop() {
                for field in fields {
                    match &field.pattern {
                        RecordMatchFieldPattern::Binding { name, span } => {
                            self.binder(name, *span)?;
                        }
                        RecordMatchFieldPattern::Record { fields, .. } => records.push(fields),
                        RecordMatchFieldPattern::Wildcard { .. } => {}
                    }
                }
            }
        }
        Ok(())
    }

    /// Visits `root` and everything below it, parents first in source order.
    fn expression(&mut self, root: &'a Expr) -> Result<(), Diagnostic> {
        self.pending.clear();
        self.pending.push(root);
        while let Some(expression) = self.pending.pop() {
            match &expression.kind {
                ExprKind::Var(name) => {
                    self.mention(name, expression.span, "used as a value")?;
                }
                ExprKind::Call { name, .. } => {
                    self.mention(
                        name,
                        expression.span,
                        "called outside a top-level `let` initializer",
                    )?;
                }
                ExprKind::MethodCall {
                    method,
                    method_span,
                    ..
                } => self.mention(method, *method_span, "called as a method")?,
                ExprKind::Closure { params, .. } => {
                    for param in params {
                        self.binder(&param.name, param.span)?;
                    }
                }
                ExprKind::Block { statements, .. } => {
                    for statement in statements {
                        self.statement_binders(statement)?;
                    }
                }
                ExprKind::Match { arms, .. } => {
                    for arm in arms {
                        self.pattern_binders(&arm.pattern)?;
                    }
                }
                _ => {}
            }
            let mark = self.pending.len();
            let pending = &mut self.pending;
            expression.for_each_child(|child| pending.push(child));
            self.pending[mark..].reverse();
        }
        Ok(())
    }
}

fn refuse(message: String, span: Span, help: &str) -> Diagnostic {
    Diagnostic::error(CODE, message, span).with_help(help)
}
