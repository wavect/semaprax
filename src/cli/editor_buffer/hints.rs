//! Read-only source hints. HIR supplies meaning and the AST supplies authored sites.
use super::{envelope, suggest::MAX_BUFFER, MAX_REPORT};
use semaprax::ast::{Expr, ExprKind, LetSyntax, Span, Statement, TypeDeclarationKind};
use semaprax::hir::{
    self, OwnershipMode, ResolvedBinding, ResolvedExprKind, ResolvedFunction, ResolvedStatement,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};

type Key = (usize, usize);

fn key(span: Span) -> Key {
    (span.start, span.end)
}

fn ownership(value: OwnershipMode) -> &'static str {
    match value {
        OwnershipMode::Value => "value",
        OwnershipMode::Borrow => "borrow",
        OwnershipMode::Own => "own",
        OwnershipMode::Shared => "shared",
    }
}

#[derive(Default)]
struct Sites<'a> {
    bindings: BTreeMap<Key, &'a ResolvedBinding>,
    expressions: BTreeMap<Key, &'a ResolvedExprKind>,
}

fn sites(function: &ResolvedFunction) -> Option<Sites<'_>> {
    let mut index = Sites::default();
    let mut valid = true;
    hir::function_value::walk(function, |expr| match &expr.kind {
        ResolvedExprKind::Block { statements, .. }
        | ResolvedExprKind::VecConstructor { statements, .. } => {
            for statement in statements {
                if let ResolvedStatement::Let { binding, .. } = statement {
                    valid &= index.bindings.insert(key(binding.span), binding).is_none();
                }
            }
        }
        ResolvedExprKind::Call { .. } | ResolvedExprKind::ConstructVariant { .. } => {
            valid &= index
                .expressions
                .insert(key(expr.span), &expr.kind)
                .is_none();
        }
        ResolvedExprKind::Closure { .. } | ResolvedExprKind::Invoke { .. } => valid = false,
        _ => {}
    });
    valid.then_some(index)
}

struct Hints<'a> {
    source: &'a str,
    range: std::ops::Range<usize>,
    functions: BTreeMap<&'a str, &'a ResolvedFunction>,
    cases: BTreeMap<(&'a str, &'a str), (&'a str, &'a str)>,
    rows: Vec<(Key, Value)>,
}

impl Hints<'_> {
    fn push(&mut self, span: Span, owner: &str, mut data: Value) -> Option<()> {
        if self.rows.len() >= 4096
            || span.start >= span.end
            || self.source.get(span.start..span.end).is_none()
        {
            return None;
        }
        data["start"] = json!(span.start);
        data["end"] = json!(span.end);
        data["owner"] = json!(owner);
        self.rows.push((key(span), data));
        Some(())
    }

    fn collect(&mut self, owner: &str, index: &Sites<'_>, node: &Expr) -> Option<()> {
        match &node.kind {
            ExprKind::Block { statements, .. } => {
                for statement in statements {
                    let Statement::Let {
                        syntax: LetSyntax::Authored,
                        name,
                        name_span,
                        mutable,
                        declared: None,
                        ..
                    } = statement
                    else {
                        continue;
                    };
                    if !self.range.contains(&name_span.start) {
                        continue;
                    }
                    let binding = index.bindings.get(&key(*name_span))?;
                    if name.len() > 128
                        || binding.name != *name
                        || self.source.get(name_span.start..name_span.end)? != name
                        || binding.id.as_str().len() > 1024
                    {
                        return None;
                    }
                    let ty = binding.ty.identity_key();
                    if ty.len() > 1024 {
                        return None;
                    }
                    self.push(
                        *name_span,
                        owner,
                        json!({
                            "kind":"let", "name":name, "binding":binding.id.as_str(),
                            "mutable":mutable, "type":ty, "ownership":ownership(binding.ownership)
                        }),
                    )?;
                }
            }
            ExprKind::Call { name, args, .. } => {
                let Some(ResolvedExprKind::Call {
                    callee,
                    args: resolved,
                    ..
                }) = index.expressions.get(&key(node.span)).copied()
                else {
                    return Some(());
                };
                // Intrinsics and external declarations have no local parameter names.
                let Some(&target) = self.functions.get(callee.as_str()) else {
                    return Some(());
                };
                if name != &target.name
                    || args.len() != target.params.len()
                    || args.len() != resolved.len()
                {
                    return None;
                }
                for (i, arg) in args.iter().enumerate() {
                    if !self.range.contains(&arg.span.start) {
                        continue;
                    }
                    let param = &target.params[i];
                    if param.name.len() > 128 {
                        return None;
                    }
                    self.push(
                        arg.span,
                        owner,
                        json!({
                            "kind":"argument", "target":callee.as_str(), "index":i,
                            "name":param.name, "ownership":ownership(param.ownership)
                        }),
                    )?;
                }
            }
            ExprKind::ConstructVariant {
                type_name,
                case_name,
                case_span,
                ..
            } if self.range.contains(&case_span.start) => {
                let ResolvedExprKind::ConstructVariant { variant, case, .. } =
                    index.expressions.get(&key(node.span)).copied()?
                else {
                    return None;
                };
                let pair = (variant.as_str(), case.as_str());
                let Some(&(ty, label)) = self.cases.get(&pair) else {
                    return Some(());
                };
                if type_name != ty
                    || case_name != label
                    || self.source.get(case_span.start..case_span.end)? != label
                {
                    return None;
                }
                self.push(
                    *case_span,
                    owner,
                    json!({
                        "kind":"case", "variant":pair.0, "case":pair.1, "name":label
                    }),
                )?;
            }
            _ => {}
        }
        Some(())
    }
}

fn project(source: &str, start: usize, end: usize) -> Option<Value> {
    source.get(start..end)?;
    let program = semaprax::parse(source, "editor.spx").ok()?;
    if !program.module_uses.is_empty()
        || !program.interfaces.is_empty()
        || !program.protocols.is_empty()
        || !program.implementations.is_empty()
        || !program.agents.is_empty()
        || !program.session_protocols.is_empty()
        || program.functions.len() > 4096
    {
        return None;
    }
    let checked = hir::resolve(&program).ok()?;
    if checked.functions.len() != program.functions.len()
        || !checked.function_instances.is_empty()
        || !checked.function_templates.is_empty()
    {
        return None;
    }
    let mut hints = Hints {
        source,
        range: start..end,
        rows: Vec::new(),
        cases: BTreeMap::new(),
        functions: checked
            .functions
            .iter()
            .map(|f| (f.id.as_str(), f))
            .collect(),
    };
    for ty in &program.types {
        if !ty.explicit_id || ty.stable_id.len() > 256 || !ty.type_parameters.is_empty() {
            return None;
        }
        match &ty.kind {
            TypeDeclarationKind::Record { .. } => {}
            TypeDeclarationKind::Variant { cases } => {
                for case in cases {
                    if !case.explicit_id || case.stable_id.len() > 256 || case.name.len() > 128 {
                        return None;
                    }
                    hints
                        .cases
                        .insert((&ty.stable_id, &case.stable_id), (&ty.name, &case.name));
                }
            }
            _ => return None,
        }
    }
    for f in &program.functions {
        if !f.explicit_id || f.stable_id.len() > 256 || !f.type_parameters.is_empty() {
            return None;
        }
        let function = *hints.functions.get(f.stable_id.as_str())?;
        let index = sites(function)?;
        let mut status = Some(());
        for body in f
            .requires
            .iter()
            .chain(&f.ensures)
            .chain(std::iter::once(&f.body))
        {
            body.visit_all_nodes(&mut |node| {
                status = status.and_then(|_| hints.collect(&f.stable_id, &index, node));
            });
        }
        status?;
    }
    hints.rows.sort_by_key(|(span, _)| *span);
    let rows = hints
        .rows
        .into_iter()
        .map(|(_, row)| row)
        .collect::<Vec<_>>();
    Some(json!({"schema":"semaprax.hints.v1","start":start,"end":end,"hints":rows}))
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let bad = || {
        eprintln!("invalid editor-buffer hints arguments");
        2u8
    };
    let [start, end, budget] = args else {
        return Err(bad());
    };
    let number = |arg: &str| {
        if !arg.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        arg.parse::<usize>().map_err(|_| bad())
    };
    let (start, end, budget) = (number(start)?, number(end)?, number(budget)?);
    if !(1..=MAX_REPORT).contains(&budget) {
        return Err(bad());
    }
    let refuse = || {
        eprintln!("editor-buffer hints refused source, range or budget");
        1u8
    };
    let mut source = String::new();
    std::io::stdin()
        .lock()
        .take(MAX_BUFFER as u64 + 1)
        .read_to_string(&mut source)
        .map_err(|_| refuse())?;
    if source.len() > MAX_BUFFER {
        return Err(refuse());
    }
    let projection = project(&source, start, end).ok_or_else(refuse)?;
    let digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    );
    let mut bytes =
        serde_json::to_vec(&envelope("hints", &digest, projection)).map_err(|_| refuse())?;
    bytes.push(b'\n');
    if bytes.len() > budget {
        return Err(refuse());
    }
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&bytes)
        .and_then(|_| stdout.flush())
        .map_err(|_| 1u8)
}
