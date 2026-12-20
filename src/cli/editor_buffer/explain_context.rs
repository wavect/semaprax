//! Conservative source context for diagnosed local calls and record fields.
use semaprax::ast::{ExprKind, Function, Program, Span, TypeDeclarationKind};
use semaprax::lexer::{lex, Token, TokenKind};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const MAX_TOKENS: usize = 65_536;
const MAX_ROWS: usize = 128;
const MAX_WORK: usize = 131_072;

type Key = (usize, usize);
fn key(row: &Value) -> Option<Key> {
    Some((
        row["start"].as_u64()? as usize,
        row["end"].as_u64()? as usize,
    ))
}
fn span(span: Span) -> Value {
    json!([span.start, span.end])
}
fn ident(token: &Token, expected: &str) -> bool {
    matches!(&token.kind, TokenKind::Ident(name) if name == expected)
}

// A name used outside direct call and its declaration could be a shadowing
// binding or function value. Omit context instead of resolving invalid HIR.
fn unshadowed(tokens: &[Token], target: &Function) -> bool {
    tokens.iter().enumerate().all(|(i, token)| {
        !ident(token, &target.name)
            || token.span.start == target.name_span.start
            || tokens
                .get(i + 1)
                .is_some_and(|next| next.kind == TokenKind::LParen)
    })
}

// Use the parser's own argument and initializer spans. Re-splitting a
// token stream at commas loses nested generic arguments and record fields.
fn collect(program: &Program, tokens: &[Token], rows: &[Value], output: &mut BTreeMap<Key, Value>) {
    let mut calls = Vec::new();
    let mut initializers = Vec::new();
    let mut budget = 0usize;
    let diagnosed: BTreeSet<_> = rows.iter().filter_map(key).collect();
    for owner in &program.functions {
        for root in owner
            .requires
            .iter()
            .chain(&owner.ensures)
            .chain(std::iter::once(&owner.body))
        {
            root.visit_all_nodes(&mut |node| {
                budget += 1;
                if budget > MAX_WORK {
                    return;
                }
                match &node.kind {
                    ExprKind::Call {
                        name,
                        type_arguments,
                        args,
                    } if type_arguments.is_empty() && args.len() <= 128 => {
                        if diagnosed.contains(&(node.span.start, node.span.end))
                            || args
                                .iter()
                                .any(|arg| diagnosed.contains(&(arg.span.start, arg.span.end)))
                        {
                            let spans: Vec<_> = args
                                .iter()
                                .map(|arg| (arg.span.start, arg.span.end))
                                .collect();
                            calls.push((name.clone(), node.span, spans));
                        }
                    }
                    ExprKind::ConstructRecord {
                        type_name,
                        type_arguments,
                        fields,
                        ..
                    } if type_arguments.is_empty() => {
                        for field in fields {
                            let range = (field.value.span.start, field.value.span.end);
                            if diagnosed.contains(&range) {
                                initializers.push((
                                    type_name.clone(),
                                    field.name.clone(),
                                    range,
                                    field.span,
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            });
        }
    }
    if budget > MAX_WORK {
        return;
    }
    let mut shadow_cache = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    for (name, call, args) in calls {
        budget += program.functions.len();
        if budget > MAX_WORK {
            return;
        }
        let Ok(at) = tokens.binary_search_by_key(&call.start, |t| t.span.start) else {
            continue;
        };
        if !ident(&tokens[at], &name) {
            continue;
        }
        let mut matches = program.functions.iter().filter(|f| f.name == name);
        let Some(target) = matches.next() else {
            continue;
        };
        if matches.next().is_some()
            || !target.explicit_id
            || !target.type_parameters.is_empty()
            || target.params.len() > 128
            || rows.iter().any(|row| {
                row["severity"] == "error"
                    && key(row) == Some((target.name_span.start, target.name_span.end))
            })
        {
            continue;
        }
        let clear = if let Some(clear) = shadow_cache.get(&name) {
            *clear
        } else {
            budget = budget.saturating_add(tokens.len());
            if budget > MAX_WORK {
                return;
            }
            let clear = unshadowed(tokens, target);
            shadow_cache.insert(name.clone(), clear);
            clear
        };
        if !clear {
            continue;
        }
        let names: BTreeSet<_> = target.params.iter().map(|p| &p.name).collect();
        if names.len() != target.params.len() {
            continue;
        }
        for row in rows {
            let Some(diagnostic) = key(row) else {
                continue;
            };
            let message = row["message"].as_str().unwrap_or("");
            let context = if row["code"] == "SPX-T205" {
                let Some(index) = args.iter().position(|arg| *arg == diagnostic) else {
                    continue;
                };
                let Some(param) = target.params.get(index) else {
                    continue;
                };
                let prefix = format!(
                    "argument `{}` to `{}` expects {}, received ",
                    param.name, name, param.ty
                );
                if !message.starts_with(&prefix) {
                    continue;
                }
                json!({"kind":"argument", "function_id":target.stable_id,
                    "call":span(call), "callee":[call.start, call.start + name.len()],
                    "ordinal":index + 1, "parameter":span(param.span), "parameter_name":param.name})
            } else if row["code"] == "SPX-T204"
                && diagnostic == (call.start, call.end)
                && message
                    == format!(
                        "`{name}` expects {} arguments, received {}",
                        target.params.len(),
                        args.len()
                    )
            {
                let parameters: Vec<_> = target
                    .params
                    .iter()
                    .map(|p| json!({"name":p.name,"span":span(p.span)}))
                    .collect();
                let missing: Vec<_> = (args.len()..target.params.len()).map(|i| i + 1).collect();
                let extra: Vec<_> = args
                    .iter()
                    .skip(target.params.len())
                    .map(|&(a, b)| json!([a, b]))
                    .collect();
                json!({"kind":"arity", "function_id":target.stable_id,
                    "call":span(call), "callee":[call.start, call.start + name.len()],
                    "parameters":parameters, "missing_ordinals":missing, "extra_arguments":extra})
            } else {
                continue;
            };
            if ambiguous.contains(&diagnostic) {
                continue;
            }
            if output.insert(diagnostic, context).is_some() {
                output.remove(&diagnostic);
                ambiguous.insert(diagnostic);
            }
        }
    }
    for (record_name, field_name, (start, end), initializer) in initializers {
        budget += program.types.len();
        if budget > MAX_WORK {
            return;
        }
        let Some(row) = rows
            .iter()
            .find(|row| row["code"] == "SPX-T215" && key(row) == Some((start, end)))
        else {
            continue;
        };
        let mut declarations = program.types.iter().filter(|d| d.name == record_name);
        let Some(decl) = declarations.next() else {
            continue;
        };
        if declarations.next().is_some() || !decl.explicit_id || !decl.type_parameters.is_empty() {
            continue;
        }
        let TypeDeclarationKind::Record { fields } = &decl.kind else {
            continue;
        };
        let mut fields = fields.iter().filter(|f| f.name == field_name);
        let Some(field) = fields.next() else {
            continue;
        };
        if fields.next().is_some() || !field.explicit_id {
            continue;
        }
        let prefix = format!(
            "field `{}.{}` expects {}, received ",
            record_name, field_name, field.ty
        );
        if !row["message"]
            .as_str()
            .is_some_and(|m| m.starts_with(&prefix))
        {
            continue;
        }
        let context = json!({"kind":"field", "record_id":decl.stable_id, "field_id":field.stable_id,
            "record_name":record_name, "field_name":field_name, "declaration":span(field.span),
            "initializer":span(initializer)});
        if output.insert((start, end), context).is_some() {
            output.remove(&(start, end));
        }
    }
}

pub(super) fn contexts(source: &str, rows: &[Value]) -> BTreeMap<Key, Value> {
    let mut result = BTreeMap::new();
    if source.len() > 262_144
        || rows.len() > MAX_ROWS
        || !rows.iter().any(|r| {
            matches!(
                r["code"].as_str(),
                Some("SPX-T204" | "SPX-T205" | "SPX-T215")
            )
        })
    {
        return result;
    }
    let Ok(program) = semaprax::parse(source, Path::new(super::LABEL)) else {
        return result;
    };
    if !program.module_uses.is_empty()
        || !program.interfaces.is_empty()
        || !program.protocols.is_empty()
        || !program.implementations.is_empty()
        || !program.session_protocols.is_empty()
        || !program.agents.is_empty()
    {
        return result;
    }
    let Ok(tokens) = lex(source, super::LABEL) else {
        return result;
    };
    if tokens.len() > MAX_TOKENS {
        return result;
    }
    collect(&program, &tokens, rows, &mut result);
    result
}
