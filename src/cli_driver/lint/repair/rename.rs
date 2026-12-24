//! Checked, source-bound coordinated rename of a single local.
use super::*;
use semaprax::hir::{ResolvedExprKind, ResolvedStatement};

pub(super) fn run(path: &Path, preview: Option<&str>) -> Result<(), u8> {
    if let Some(value) = preview {
        if !value.strip_prefix("sha256:").is_some_and(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }) {
            eprintln!("invalid source digest");
            return Err(2);
        }
    }
    let source = snapshot(path)?;
    let digest = sha256_digest(source.as_bytes());
    if preview.is_some_and(|expected| expected != digest) {
        eprintln!("lint rename refused stale_source");
        return Err(1);
    }
    let program =
        semaprax::parse(&source, path).map_err(|error| report(&[error], preview.is_none()))?;
    let checked = semaprax::verify::analyze(&program);
    let resolved = checked
        .resolved
        .as_ref()
        .ok_or_else(|| report(&checked.diagnostics, preview.is_none()))?;
    let findings = collect(&program, resolved, &source);
    if findings.len() > MAX_SHOWN {
        eprintln!("lint rename refused too_many_findings");
        return Err(1);
    }
    let mut flagged = findings.values().filter(|(rule, _)| *rule == Rule::Read);
    let spans = match (flagged.next(), flagged.next()) {
        (Some((_, span)), None) => {
            let functions: Vec<_> = resolved.functions.iter().collect();
            candidate_spans(&source, &functions, *span)
        }
        _ => None,
    };
    let Some(spans) = spans else {
        if snapshot(path)? != source {
            eprintln!("lint rename refused stale_source");
            return Err(1);
        }
        if preview.is_some() {
            eprintln!("lint rename refused no_unique_safe_rename");
            return Err(1);
        }
        println!(
            "{}",
            json!({"schema":"semaprax.lint-rename.v1","source":digest,"revision":graph::revision(&program),"status":"manual","edits":[]})
        );
        return Ok(());
    };
    let edits = edits(&spans);
    let candidate = apply(&source, &edits).map_err(|_| 1)?;
    let retained: Vec<_> = findings
        .into_values()
        .filter(|(rule, span)| {
            !(*rule == Rule::Read && spans.iter().any(|s| location(*s) == location(*span)))
        })
        .collect();
    let revision =
        validate(path, &candidate, &checked.diagnostics, &retained, &edits).map_err(|reason| {
            eprintln!("lint rename refused {reason}");
            1
        })?;
    if snapshot(path)? != source {
        eprintln!("lint rename refused stale_source");
        return Err(1);
    }
    if preview.is_some() {
        std::io::stdout()
            .lock()
            .write_all(candidate.as_bytes())
            .map_err(|_| 1)?;
    } else {
        println!(
            "{}",
            json!({"schema":"semaprax.lint-rename.v1","source":digest,"revision":graph::revision(&program),"status":"ready","edits":edits.iter().map(Edit::json).collect::<Vec<_>>(),"candidate":{"source":sha256_digest(candidate.as_bytes()),"revision":revision,"remaining":retained.len()}})
        );
    }
    Ok(())
}

/// Remove the underscore at each of the spans.
pub(super) fn edits(spans: &[Span]) -> Vec<Edit> {
    let edit = |span: &Span| Edit {
        rule: Rule::Read,
        span: *span,
        start: span.start,
        end: span.start + 1,
        replacement: String::new(),
    };
    spans.iter().map(edit).collect()
}

// Resolve the single advisory read first. Never rescan an entire function
// separately for every local, and never replace by spelling alone.
pub(super) fn candidate_spans(
    source: &str,
    functions: &[&hir::ResolvedFunction],
    flagged: Span,
) -> Option<Vec<Span>> {
    let name = source.get(flagged.start..flagged.end)?;
    let target = name.strip_prefix('_')?;
    if !target.as_bytes().first()?.is_ascii_alphabetic()
        || !target
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        || matches!(
            target,
            "if" | "else"
                | "true"
                | "false"
                | "while"
                | "fn"
                | "let"
                | "mut"
                | "match"
                | "return"
                | "break"
                | "continue"
                | "result"
                | "requires"
                | "ensures"
                | "self"
                | "for"
                | "in"
                | "loop"
                | "module"
                | "unsafe"
                | "move"
                | "own"
                | "borrow"
                | "shared"
                | "uses"
                | "as"
        )
        || source
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|word| word == target)
    {
        return None;
    }
    for &function in functions {
        let mut root = None;
        hir::function_value::walk(function, |expr| {
            if location(expr.span) == location(flagged) {
                if let ResolvedExprKind::Place(place) = &expr.kind {
                    root = Some(&place.root)
                }
            }
        });
        let Some(id) = root else { continue };
        let mut binding_span = None;
        let mut spans = Vec::new();
        hir::function_value::walk(function, |expr| match &expr.kind {
            ResolvedExprKind::Block { statements, .. } => {
                for stmt in statements {
                    if let ResolvedStatement::Let {
                        binding,
                        mutable: false,
                        ..
                    } = stmt
                    {
                        if &binding.id == id
                            && binding.name == name
                            && hir::function_value::scalar(&binding.ty)
                        {
                            binding_span = Some(binding.span);
                        }
                    }
                }
            }
            ResolvedExprKind::Place(place) if &place.root == id => spans.push(expr.span),
            _ => {}
        });
        spans.push(binding_span?);
        spans.sort_by_key(|s| location(*s));
        spans.dedup_by_key(|s| location(*s));
        if spans.len() > MAX_SHOWN
            || spans.len() < 2
            || source.matches(name).count() != spans.len()
            || spans
                .iter()
                .any(|s| source.get(s.start..s.end) != Some(name))
        {
            return None;
        }
        return Some(spans);
    }
    None
}
