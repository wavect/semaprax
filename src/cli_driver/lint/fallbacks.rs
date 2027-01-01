//! SPX-LINT024: a `match` arm for `None` or `Err` that returns `Ok` with an
//! empty value, beside an arm that returns data.
//!
//! The caller then cannot tell missing data from a value that is really empty.
//! `if let Some(v) = read() { return Ok(v); } Ok([])` is the same mistake.
//! Every constructor is identified by its checked identity, never by its name.
//! `Option` and `Result` have three checked forms: the prelude types, and the
//! variant or the record that the parser declares in the file where one holds a
//! record, a list or a map (`docs/PRELUDE-SHORTHAND-V1.md`).
//!
//! `@audit("reason")` in front of the call that reads the value accepts it.
use super::{checked_functions, flow, location, Advice, CheckedModule, Location, Program, Rule};
use semaprax::ast::{Expr, ExprKind, LexicalExitKind, Span, Type, TypeDeclarationKind};
use semaprax::hir::{
    self, PatternValue, Place, PlaceProjection, ResolvedExpr, ResolvedExprKind as E,
    ResolvedFieldInitializer, ResolvedMatchArm, ResolvedMatchPattern as P, ResolvedStatement,
    ValueId,
};
use std::collections::{BTreeMap, BTreeSet};

/// The most names and nested values that one value is followed through.
const DEPTH: usize = 16;

/// The case of an `Option` or a `Result` that holds no data, by its word.
type Absent = &'static str;

/// The checked identities of every form of `Option` and `Result`.
struct Outcomes {
    /// The compiler-provided empty object constructor of this module.
    json_object: Option<String>,
    /// Each case; `Err` of a case with data.
    cases: BTreeMap<String, Result<Absent, Absent>>,
    /// The `Ok` cases.
    successes: BTreeSet<String>,
    /// The flag field of each record form, with the case of a cleared flag.
    flags: BTreeMap<String, Absent>,
    /// The record forms of a `Result`, with their flag fields.
    records: BTreeMap<String, String>,
}

impl Outcomes {
    fn of(program: &Program) -> Self {
        // The text prelude gives every token of a supplied function the
        // span of the request. An authored function, even with the same
        // explicit identity, has distinct spans for its name and body.
        let json_object = program
            .functions
            .iter()
            .find(|f| {
                f.name == "json_object"
                    && f.name_span == f.body.span
                    && f.stable_id == format!("{}.json_object", program.module)
            })
            .map(|f| f.stable_id.clone());
        let mut all = Self {
            json_object,
            cases: BTreeMap::new(),
            successes: BTreeSet::new(),
            flags: BTreeMap::new(),
            records: BTreeMap::new(),
        };
        all.variant("core.option", "some", "none", "None");
        all.variant("core.result", "ok", "err", "Err");
        for declaration in &program.types {
            let id = &declaration.stable_id;
            for (name, part, data, other, absent) in [
                ("OptionOf", "option_", "some", "none", "None"),
                ("ResultOf", "result_", "ok", "err", "Err"),
            ] {
                if !declaration.name.starts_with(name)
                    || !id.starts_with(&format!("{}.{part}", program.module))
                {
                    continue;
                }
                match &declaration.kind {
                    TypeDeclarationKind::Variant { cases }
                        if cases.len() == 2
                            && cases[0].stable_id == format!("{id}.{data}")
                            && cases[1].stable_id == format!("{id}.{other}") =>
                    {
                        all.variant(id, data, other, absent);
                    }
                    TypeDeclarationKind::Record { fields }
                        if fields.first().is_some_and(|flag| {
                            flag.ty == Type::Bool && flag.stable_id == format!("{id}.{data}")
                        }) =>
                    {
                        let flag = format!("{id}.{data}");
                        if absent == "Err" {
                            all.records.insert(id.clone(), flag.clone());
                        }
                        all.flags.insert(flag, absent);
                    }
                    _ => {}
                }
            }
        }
        all
    }

    fn variant(&mut self, id: &str, data: &str, other: &str, absent: Absent) {
        let data = format!("{id}.{data}");
        if absent == "Err" {
            self.successes.insert(data.clone());
        }
        self.cases.insert(data, Err(absent));
        self.cases.insert(format!("{id}.{other}"), Ok(absent));
    }

    /// What each arm matches. `None` where an arm has another kind of pattern.
    fn arms(&self, scrutinee: &ResolvedExpr, arms: &[ResolvedMatchArm]) -> Option<Vec<Side>> {
        if let Some(absent) = self.flag(scrutinee) {
            let mut remaining = None;
            return arms
                .iter()
                .map(|arm| {
                    let data = match &arm.pattern {
                        P::Literal(PatternValue::Bool(value)) => *value,
                        P::Wildcard => remaining?,
                        _ => return None,
                    };
                    if arm.guard.is_none() {
                        remaining = Some(!data);
                    }
                    Some(if data {
                        Side::Data
                    } else {
                        Side::Absent(absent)
                    })
                })
                .collect();
        }
        let case = |arm: &ResolvedMatchArm| match &arm.pattern {
            P::Variant { case, .. } => self.cases.get(case.as_str()).copied(),
            _ => None,
        };
        // `_` stands for the other case when an arm above takes all data.
        let rest = arms
            .iter()
            .filter(|arm| arm.guard.is_none())
            .find_map(|arm| case(arm)?.err());
        arms.iter()
            .map(|arm| match (case(arm), &arm.pattern) {
                (Some(Ok(absent)), _) => Some(Side::Absent(absent)),
                (Some(Err(_)), _) => Some(Side::Data),
                (None, P::Wildcard) => Some(rest.map_or(Side::Data, Side::Absent)),
                _ => None,
            })
            .collect()
    }

    fn flag(&self, scrutinee: &ResolvedExpr) -> Option<Absent> {
        let field = match &scrutinee.kind {
            E::Project { field, .. } => field,
            E::Place(place) => match place.projections.last()? {
                PlaceProjection::Field(field) => field,
                PlaceProjection::VariantField { .. } => return None,
            },
            _ => return None,
        };
        self.flags.get(field.as_str()).copied()
    }
}

#[derive(Clone, Copy)]
enum Side {
    Data,
    Absent(Absent),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Empty {
    /// Zero, `false` or `None`: an ordinary answer when it stands alone.
    Scalar,
    Text,
    List,
    Map,
    Bytes,
    Record,
}

impl Empty {
    fn words(self) -> Option<&'static str> {
        match self {
            Self::Scalar => None,
            Self::Text => Some("an empty string"),
            Self::List => Some("an empty list"),
            Self::Map => Some("an empty map"),
            Self::Bytes => Some("empty bytes"),
            Self::Record => Some("a record of default values"),
        }
    }
}

/// One checked function: its outcomes and the values of its immutable names.
struct Body<'a> {
    outcomes: &'a Outcomes,
    names: BTreeMap<&'a ValueId, &'a ResolvedExpr>,
}

impl<'a> Body<'a> {
    /// The value behind a name, a field of a name or the end of a block.
    fn behind(&self, mut expr: &'a ResolvedExpr) -> &'a ResolvedExpr {
        for _ in 0..DEPTH {
            let next = match &expr.kind {
                E::Block { tail, .. } => Some(&**tail),
                E::Place(place) => self.place(place),
                _ => None,
            };
            let Some(next) = next else { break };
            expr = next;
        }
        expr
    }

    fn place(&self, place: &Place) -> Option<&'a ResolvedExpr> {
        let mut value = self.names.get(&place.root).copied()?;
        for projection in &place.projections {
            let (PlaceProjection::Field(wanted), E::ConstructRecord { fields, .. }) =
                (projection, &value.kind)
            else {
                return None;
            };
            value = &fields.iter().find(|field| field.field == *wanted)?.value;
        }
        Some(value)
    }

    /// What `expr` is when it certainly holds nothing.
    fn empty(&self, expr: &'a ResolvedExpr, depth: usize) -> Option<Empty> {
        if depth == 0 {
            return None;
        }
        let expr = self.behind(expr);
        match &expr.kind {
            E::Int(0)
            | E::Int32(0)
            | E::Uint32(0)
            | E::Uint8(0)
            | E::Usize(0)
            | E::Float32(0)
            | E::Float64(0)
            | E::Bool(false) => Some(Empty::Scalar),
            E::String(text) if text.is_empty() => Some(Empty::Text),
            E::VecConstructor { count: 0, .. } => Some(Empty::List),
            E::Call { callee, args, .. } => {
                let none = args.first().is_some_and(|n| matches!(n.kind, E::Usize(0)));
                match callee.as_str() {
                    "core.vec.with-capacity" => Some(Empty::List),
                    "core.map.new" | "core.collection.map.new.v2" => Some(Empty::Map),
                    "core.bytes.zeroed" if none => Some(Empty::Bytes),
                    _ => None,
                }
            }
            E::ConstructVariant { case, .. }
                if matches!(self.outcomes.cases.get(case.as_str()), Some(Ok("None"))) =>
            {
                Some(Empty::Scalar)
            }
            E::ConstructRecord { fields, .. } => {
                let all = fields
                    .iter()
                    .all(|field| self.empty(&field.value, depth - 1).is_some());
                (all && !fields.is_empty()).then_some(Empty::Record)
            }
            _ => None,
        }
    }

    /// The fields of the payload when `expr` constructs `Ok`.
    fn success(&self, expr: &'a ResolvedExpr) -> Option<Vec<&'a ResolvedFieldInitializer>> {
        match &expr.kind {
            E::ConstructVariant { case, fields, .. }
                if self.outcomes.successes.contains(case.as_str()) =>
            {
                Some(fields.iter().collect())
            }
            E::ConstructRecord { record, fields } => {
                let flag = self.outcomes.records.get(record.as_str())?;
                let set = fields.iter().any(|field| {
                    field.field.as_str() == flag && matches!(field.value.kind, E::Bool(true))
                });
                let value = format!("{}.value", record.as_str());
                set.then(|| {
                    let payload = fields.iter();
                    payload
                        .filter(|field| field.field.as_str().starts_with(&value))
                        .collect()
                })
            }
            _ => None,
        }
    }

    /// A Result holding a Json stores its text and nodes separately. Both
    /// must come from the same immutable binding of the supplied constructor.
    fn empty_object(&self, fields: &[&ResolvedFieldInitializer]) -> bool {
        let Some(constructor) = &self.outcomes.json_object else {
            return false;
        };
        let [first, second] = fields else {
            return false;
        };
        let (E::Place(a), E::Place(b)) = (&first.value.kind, &second.value.kind) else {
            return false;
        };
        if a.root != b.root
            || a.projections.len() != 1
            || b.projections.len() != 1
            || a.projections == b.projections
        {
            return false;
        }
        let Some(value) = self.names.get(&a.root) else {
            return false;
        };
        matches!(&self.behind(value).kind,E::Call {callee,args,..}
            if callee.as_str()==constructor && args.is_empty())
    }

    /// Where `expr` ends in `Ok` with an empty value, and what that value is.
    fn lost(&self, mut expr: &'a ResolvedExpr) -> Option<(Span, &'static str)> {
        let fields = loop {
            expr = match &expr.kind {
                E::Block { tail, .. } => tail,
                E::LexicalExit {
                    kind: LexicalExitKind::Return,
                    value: Some(value),
                    ..
                } => value,
                _ => break self.success(expr)?,
            };
        };
        if self.empty_object(&fields) {
            return Some((expr.span, "an empty JSON object"));
        }
        let kinds = fields
            .iter()
            .map(|field| self.empty(&field.value, DEPTH))
            .collect::<Option<Vec<_>>>()?;
        let words = match (fields.as_slice(), kinds.as_slice()) {
            ([], _) => return None,
            // The prelude calls its one field `value`, also for a scalar.
            ([only], [kind]) if only.field.as_str().ends_with(".value") => kind.words()?,
            // A variant is stored as the number of its case. Case 0 is a value.
            _ if fields.iter().any(|field| {
                let id = field.field.as_str();
                id.ends_with(".case") || id.ends_with(".value_case")
            }) =>
            {
                return None
            }
            _ => Empty::Record.words()?,
        };
        Some((expr.span, words))
    }

    /// The fallbacks of one `match`.
    fn matched(&self, scrutinee: &'a ResolvedExpr, arms: &'a [ResolvedMatchArm]) -> Vec<Loss<'a>> {
        let Some(sides) = self.outcomes.arms(scrutinee, arms) else {
            return Vec::new();
        };
        let mut sided = arms.iter().zip(&sides);
        if !sided.any(|(arm, side)| matches!(side, Side::Data) && self.carries(&arm.value)) {
            return Vec::new();
        }
        arms.iter()
            .zip(sides)
            .filter_map(|(arm, side)| {
                // A guard states when the fallback is meant.
                let (Side::Absent(absent), None) = (side, &arm.guard) else {
                    return None;
                };
                let (span, empty) = self.lost(&arm.value)?;
                Some(Loss {
                    scrutinee,
                    absent,
                    span,
                    empty,
                })
            })
            .collect()
    }

    /// `if let Some(v) = read() { return Ok(v); } Ok([])`: the arm with data
    /// leaves, so the end of the block is the arm without.
    fn split(
        &self,
        statements: &'a [ResolvedStatement],
        tail: &'a ResolvedExpr,
    ) -> Option<Loss<'a>> {
        let (span, empty) = self.lost(tail)?;
        // `let none: Vec<i64> = [];` may stand in between.
        let last = statements.iter().rev().find(|statement| {
            !matches!(statement, ResolvedStatement::Let { mutable: false, value, .. }
                if self.empty(value, DEPTH).is_some())
        })?;
        let (ResolvedStatement::Let { value, .. } | ResolvedStatement::CopyDiscard { value, .. }) =
            last
        else {
            return None;
        };
        let mut value = value;
        while let E::Block { statements, tail } = &value.kind {
            if !statements.is_empty() {
                return None;
            }
            value = tail;
        }
        let (scrutinee, absent) = match &value.kind {
            E::Match {
                scrutinee, arms, ..
            } => {
                let sides = self.outcomes.arms(scrutinee, arms)?;
                let mut absent = None;
                for (arm, side) in arms.iter().zip(sides) {
                    match side {
                        Side::Data
                            if arm.guard.is_some()
                                || !returns(&arm.value)
                                || !self.carries(&arm.value) =>
                        {
                            return None
                        }
                        Side::Data => {}
                        Side::Absent(_) if returns(&arm.value) => return None,
                        Side::Absent(case) => absent = Some(case),
                    }
                }
                (&**scrutinee, absent?)
            }
            // The same statement over the record form of an outcome.
            E::If {
                condition,
                then_branch,
                ..
            } if returns(then_branch) && self.carries(then_branch) => {
                (&**condition, self.outcomes.flag(condition)?)
            }
            _ => return None,
        };
        Some(Loss {
            scrutinee,
            absent,
            span,
            empty,
        })
    }

    /// Whether some end of `expr` gives a value that the program computed.
    fn carries(&self, expr: &'a ResolvedExpr) -> bool {
        let mut open = vec![expr];
        while let Some(expr) = open.pop() {
            match &expr.kind {
                E::Block { tail, .. } => open.push(tail),
                E::If {
                    then_branch,
                    else_branch,
                    ..
                } => open.extend([&**then_branch, &**else_branch]),
                E::Match { arms, .. } => open.extend(arms.iter().map(|arm| &arm.value)),
                E::LexicalExit {
                    kind: LexicalExitKind::Return,
                    value: Some(value),
                    ..
                } => open.push(value),
                E::LexicalExit { .. } => {}
                E::ConstructVariant { .. } | E::ConstructRecord { .. } => {
                    let data = self.success(expr).is_some_and(|fields| {
                        fields.iter().any(|field| !self.fixed(&field.value, DEPTH))
                    });
                    if data {
                        return true;
                    }
                }
                _ if !self.fixed(expr, DEPTH) => return true,
                _ => {}
            }
        }
        false
    }

    /// `expr` is written in the source and the same in every run.
    fn fixed(&self, expr: &'a ResolvedExpr, depth: usize) -> bool {
        if depth == 0 {
            return false;
        }
        let expr = self.behind(expr);
        match &expr.kind {
            E::Int(_)
            | E::Int32(_)
            | E::Uint32(_)
            | E::Uint8(_)
            | E::Usize(_)
            | E::Char(_)
            | E::Bool(_)
            | E::Float32(_)
            | E::Float64(_)
            | E::String(_)
            | E::BorrowedUtf8Literal(_) => true,
            E::ConstructRecord { fields, .. } | E::ConstructVariant { fields, .. } => fields
                .iter()
                .all(|field| self.fixed(&field.value, depth - 1)),
            _ => self.empty(expr, depth).is_some(),
        }
    }

    /// The expression that the matched value comes from.
    fn source(&self, scrutinee: &'a ResolvedExpr) -> &'a ResolvedExpr {
        match &scrutinee.kind {
            E::Project { base, .. } => self.behind(base),
            // The flag of a record form: follow the record, not the field.
            E::Place(place) if !place.projections.is_empty() => self
                .names
                .get(&place.root)
                .map_or(scrutinee, |value| self.behind(value)),
            _ => self.behind(scrutinee),
        }
    }
}

/// Whether `expr` ends in `return`.
fn returns(mut expr: &ResolvedExpr) -> bool {
    while let E::Block { tail, .. } = &expr.kind {
        expr = tail;
    }
    matches!(
        expr.kind,
        E::LexicalExit {
            kind: LexicalExitKind::Return,
            ..
        }
    )
}

/// One `Ok` with an empty value, and the value whose absence it hides.
struct Loss<'a> {
    scrutinee: &'a ResolvedExpr,
    absent: Absent,
    span: Span,
    empty: &'static str,
}

struct Fallback {
    /// The expression that the matched value comes from.
    source: Location,
    advice: Advice,
}

/// `before` counts the lines in front of the source in a joined program.
fn scan(program: &Program, checked: &CheckedModule<'_>, before: usize) -> Vec<Fallback> {
    let outcomes = Outcomes::of(program);
    let mut found = BTreeMap::new();
    for (function, checked) in checked_functions(program, checked) {
        // Only the authored tree has the names as the file writes them.
        let mut written = BTreeMap::new();
        function
            .body
            .visit_all_nodes(&mut |expr: &Expr| match &expr.kind {
                ExprKind::Call { name, .. }
                | ExprKind::MethodCall { method: name, .. }
                | ExprKind::Var(name)
                    if !name.starts_with('_') =>
                {
                    written.insert(location(expr.span), name.clone());
                }
                _ => {}
            });
        let mut names = BTreeMap::new();
        hir::function_value::walk(checked, |expr| {
            let E::Block { statements, .. } = &expr.kind else {
                return;
            };
            for statement in statements {
                if let ResolvedStatement::Let {
                    binding,
                    mutable: false,
                    value,
                    ..
                } = statement
                {
                    names.insert(&binding.id, value);
                }
            }
        });
        let body = Body {
            outcomes: &outcomes,
            names,
        };
        hir::function_value::walk(checked, |expr| {
            let losses = match &expr.kind {
                E::Match {
                    scrutinee, arms, ..
                } => body.matched(scrutinee, arms),
                // Multi-field owned results join on the carrier flag.
                E::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    let Some(absent) = outcomes.flag(condition) else {
                        return;
                    };
                    let Some((span, empty)) = body.lost(else_branch) else {
                        return;
                    };
                    if !body.carries(then_branch) {
                        return;
                    }
                    vec![Loss {
                        scrutinee: condition,
                        absent,
                        span,
                        empty,
                    }]
                }
                E::Block { statements, tail } => body.split(statements, tail).into_iter().collect(),
                _ => return,
            };
            for loss in losses {
                let Loss {
                    scrutinee,
                    absent,
                    span,
                    empty,
                } = loss;
                let inside = function.body.span.start <= span.start
                    && span.start < span.end
                    && span.end <= function.body.span.end;
                if !inside {
                    continue;
                }
                let source = body.source(scrutinee);
                let name = written.get(&location(source.span));
                let shown = Span {
                    line: source.span.line.saturating_sub(before),
                    ..source.span
                };
                let advice = advice(
                    absent,
                    name.map(String::as_str),
                    shown,
                    span,
                    empty,
                    !function.ensures.is_empty(),
                );
                let source = location(source.span);
                found.insert(location(span), Fallback { source, advice });
            }
        });
    }
    found.into_values().collect()
}

fn advice(
    absent: Absent,
    name: Option<&str>,
    source: Span,
    span: Span,
    empty: &str,
    promises: bool,
) -> Advice {
    let (line, column) = (source.line, source.column);
    let from = match name {
        Some(name) => format!("`{name}` at {line}:{column}"),
        None => format!("the value at {line}:{column}"),
    };
    let repair = match absent {
        "Err" => "return the error here, as in `Err(error) => Err(error)`, or convert it",
        _ => "return `Err` with the reason here, or give the result an `Option` field",
    };
    let clauses = if promises {
        "; keep what the `ensures` clauses promise"
    } else {
        ""
    };
    Advice {
        rule: Rule::Fallback,
        span,
        subject: format!("{absent} as {empty}"),
        message: format!(
            "`{absent}` from {from} becomes `Ok` with {empty}, so a caller cannot tell missing \
             data from an empty value"
        ),
        help: format!(
            "{repair}{clauses}; for an intended default, put `@audit(\"reason\")` before a `let` \
             that is only the call that reads the value, and match on that name"
        ),
    }
}

pub(super) fn collect(
    program: &Program,
    checked: &CheckedModule<'_>,
    before: usize,
    found: &mut Vec<Advice>,
) {
    let fallbacks = scan(program, checked, before);
    if fallbacks.is_empty() {
        return;
    }
    let accepted = flow::accepted(program);
    let open = fallbacks
        .into_iter()
        .filter(|fallback| !accepted.contains_key(&fallback.source));
    found.extend(open.map(|fallback| fallback.advice));
}

/// The kind of each fallback by the expression that its value comes from, for
/// the list of accepted calls.
pub(super) fn subjects(
    program: &Program,
    checked: &CheckedModule<'_>,
) -> BTreeMap<Location, Vec<String>> {
    let mut subjects = BTreeMap::<_, Vec<_>>::new();
    for fallback in scan(program, checked, 0) {
        let of_source = subjects.entry(fallback.source).or_default();
        of_source.push(fallback.advice.subject);
    }
    subjects
}
