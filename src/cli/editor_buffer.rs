//! In-memory source projections. Stdin is the only source authority.
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;

const MAX_SOURCE: u64 = 16 * 1024 * 1024;
const MAX_REPORT: usize = 16 * 1024 * 1024;
mod calls;
pub(super) mod compact_source;
mod complete;
mod create;
mod explain;
mod explain_context;
pub(super) mod hierarchy;
mod hints;
mod outline;
mod session;
mod suggest;
mod triage;

pub(crate) use suggest::attach;

const LABEL: &str = "editor.spx";

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let Some(operation) = args.first() else {
        return Err(2);
    };
    let tail = &args[1..];
    if operation == "complete" {
        return complete::run(tail);
    }
    if operation == "sketch-session" {
        return session::run(tail);
    }
    if matches!(operation.as_str(), "calls" | "calls-at") {
        return calls::run(operation, tail);
    }
    if operation == "hierarchy" {
        return hierarchy::run(tail);
    }
    if operation == "hints" {
        return hints::run(tail);
    }
    let (review, tail) = match (operation.as_str(), tail) {
        ("sketch-review", [_, mode]) => {
            let mode = match mode.as_str() {
                "--brief" => create::Review::Brief,
                "--compact" => create::Review::Compact,
                "--edits" => create::Review::Edits,
                _ => return Err(2),
            };
            (mode, &tail[..1])
        }
        _ => (create::Review::Full, tail),
    };
    let mut budget = MAX_REPORT;
    let mut positions = Vec::new();
    let offset = match (operation.as_str(), tail) {
        ("sketch" | "sketch-batch" | "sketch-check", []) => None,
        ("query" | "format-edits" | "check" | "symbols" | "outline", []) | ("rename", [_, _]) => {
            None
        }
        (
            "triage"
            | "create"
            | "sketch-review"
            | "suggest"
            | "suggest-markers"
            | "compact-source"
            | "compact-source-reversible"
            | "compact-source-text",
            [limit],
        ) if !limit.is_empty() && limit.bytes().all(|b| b.is_ascii_digit()) => {
            budget = limit.parse::<usize>().map_err(|_| 2u8)?;
            if !(1..=MAX_REPORT).contains(&budget) {
                return Err(2);
            }
            None
        }
        ("preview" | "preview-markers" | "compact-source-replay", [before, after])
            if suggest::digest(before) && suggest::digest(after) =>
        {
            None
        }
        ("explain", [offset, limit])
            if [offset, limit]
                .iter()
                .all(|arg| !arg.is_empty() && arg.bytes().all(|b| b.is_ascii_digit())) =>
        {
            budget = limit.parse::<usize>().map_err(|_| 2u8)?;
            if !(1..=MAX_REPORT).contains(&budget) {
                return Err(2);
            }
            Some(offset.parse::<usize>().map_err(|_| 2u8)?)
        }
        ("local-rename" | "member-rename", [offset] | [offset, _])
            if !offset.is_empty() && offset.bytes().all(|b| b.is_ascii_digit()) =>
        {
            Some(offset.parse::<usize>().map_err(|_| 2u8)?)
        }
        ("at-batch", offsets)
            if (1..=semaprax::editor_sites::MAX_AT_OFFSETS).contains(&offsets.len())
                && offsets
                    .iter()
                    .all(|arg| !arg.is_empty() && arg.bytes().all(|b| b.is_ascii_digit())) =>
        {
            for arg in offsets {
                positions.push(arg.parse::<usize>().map_err(|_| 2u8)?);
            }
            None
        }
        ("at" | "local-references", [offset])
            if !offset.is_empty() && offset.bytes().all(|b| b.is_ascii_digit()) =>
        {
            Some(offset.parse::<usize>().map_err(|_| 2u8)?)
        }
        _ => {
            eprintln!("invalid editor-buffer operation or arguments");
            return Err(2);
        }
    };
    let limit = if matches!(
        operation.as_str(),
        "create" | "sketch" | "sketch-batch" | "sketch-check" | "sketch-review"
    ) {
        create::MAX_INPUT
    } else if matches!(
        operation.as_str(),
        "outline"
            | "suggest"
            | "suggest-markers"
            | "preview"
            | "preview-markers"
            | "compact-source"
            | "compact-source-reversible"
            | "compact-source-replay"
            | "compact-source-text"
    ) {
        suggest::MAX_BUFFER as u64
    } else if matches!(
        operation.as_str(),
        "symbols"
            | "at"
            | "at-batch"
            | "rename"
            | "local-rename"
            | "member-rename"
            | "local-references"
    ) {
        1024 * 1024
    } else {
        MAX_SOURCE
    };
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| 1u8)?;
    if bytes.len() as u64 > limit {
        eprintln!("editor-buffer source exceeds its bound");
        return Err(1);
    }
    let source = std::str::from_utf8(&bytes).map_err(|_| {
        eprintln!("editor-buffer source is not UTF-8");
        1u8
    })?;
    if operation == "sketch-review" {
        return create::review(source, budget, review);
    }
    if matches!(
        operation.as_str(),
        "create" | "sketch" | "sketch-batch" | "sketch-check"
    ) {
        let text = if operation == "create" {
            create::canonical(source, budget).ok_or_else(|| {
                eprintln!("editor-buffer create refused draft or output budget");
                1u8
            })?
        } else {
            create::sketches(source, operation).map_err(|member| {
                eprintln!("editor-buffer {operation} refused member {member}");
                1u8
            })?
        };
        let mut stdout = std::io::stdout().lock();
        return stdout
            .write_all(text.as_bytes())
            .and_then(|_| stdout.flush())
            .map_err(|_| 1u8);
    }
    let unsupported = || {
        eprintln!("editor-buffer source or request outside checked navigation profile");
        1u8
    };
    let source_sha256 = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(&bytes))
    );
    let projection = match operation.as_str() {
        "check" => check_projection(source, None)?,
        "suggest-markers" | "preview-markers" => {
            suggest::markers::project(source, &source_sha256, tail)?
        }
        "suggest" | "preview" => suggest::project(source, &source_sha256, tail)?,
        "compact-source"
        | "compact-source-reversible"
        | "compact-source-replay"
        | "compact-source-text" => {
            compact_source::project(source, &source_sha256, operation, tail)?
        }
        "triage" => triage::group(check_projection(source, None)?, budget, &source_sha256)
            .ok_or_else(|| {
                eprintln!("editor-buffer triage cannot fit its first diagnostic or envelope");
                1u8
            })?,
        "explain" => check_projection(source, Some((offset.ok_or(2u8)?, budget, &source_sha256)))?,
        "outline" => outline::project(source).ok_or_else(unsupported)?,
        "symbols" | "at" => {
            semaprax::editor_sites::symbols(source, offset).ok_or_else(unsupported)?
        }
        "at-batch" => {
            let matches =
                semaprax::editor_sites::at_batch(source, &positions).ok_or_else(unsupported)?;
            serde_json::json!({"matches":matches})
        }
        "member-rename" => {
            member_rename::project(source, offset.ok_or(2u8)?, tail.get(1).map(String::as_str))
                .ok_or_else(unsupported)?
        }
        "local-references" => {
            local_rename::references(source, offset.ok_or(2u8)?).ok_or_else(unsupported)?
        }
        "local-rename" => {
            local_rename::project(source, offset.ok_or(2u8)?, tail.get(1).map(String::as_str))
                .ok_or_else(unsupported)?
        }
        "rename" => {
            semaprax::editor_sites::rename(source, &tail[0], &tail[1]).ok_or_else(unsupported)?
        }
        _ => source_projection(source, operation)?,
    };
    if operation == "compact-source-text" {
        let text = projection["source"].as_str().ok_or(1u8)?.as_bytes();
        if text.len() > budget {
            eprintln!("editor-buffer report exceeds its bound");
            return Err(1);
        }
        let mut stdout = std::io::stdout().lock();
        stdout
            .write_all(text)
            .and_then(|_| stdout.flush())
            .map_err(|_| 1u8)?;
        return Ok(());
    }
    let report = envelope(operation, &source_sha256, projection);
    let mut output = serde_json::to_vec(&report).map_err(|_| 1u8)?;
    output.push(b'\n');
    if output.len() > budget {
        eprintln!("editor-buffer report exceeds its bound");
        return Err(1);
    }
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&output)
        .and_then(|_| stdout.flush())
        .map_err(|_| 1u8)
}

#[derive(Clone, Copy)]
pub(crate) enum Inventory {
    Outline,
    Symbols,
}

/// A null projection represents an unsupported source in the multiplexed
/// editor session. The source binding is identical to the one-shot route.
pub(crate) fn session_inventory(source: &str, operation: Inventory) -> serde_json::Value {
    let digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    );
    let (name, projection) = match operation {
        Inventory::Outline => ("outline", outline::project(source)),
        Inventory::Symbols => ("symbols", semaprax::editor_sites::symbols(source, None)),
    };
    envelope(name, &digest, projection.unwrap_or(serde_json::Value::Null))
}

fn envelope(operation: &str, hash: &str, projection: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"schema":"semaprax.editor-buffer.v1","operation":operation,"source_sha256":hash,"projection":projection})
}

fn source_projection(source: &str, operation: &str) -> Result<serde_json::Value, u8> {
    let (program, comments) =
        semaprax::parse_with_comments(source, Path::new(LABEL)).map_err(|_| {
            eprintln!("editor-buffer source could not be parsed");
            1u8
        })?;
    Ok(if operation == "query" {
        let diagnostics = semaprax::verify::verify(&program);
        if diagnostics.iter().any(|d| d.severity.is_error()) {
            eprintln!("editor-buffer source did not verify");
            return Err(1);
        }
        let result =
            semaprax::query::run(&program, &comments, &Default::default()).map_err(|_| 1u8)?;
        serde_json::from_str::<serde_json::Value>(&semaprax::query::json(&result))
            .map_err(|_| 1u8)?
    } else {
        let canonical = semaprax::formatted(source, LABEL).map_err(|_| 1u8)?;
        super::fmt::editor_preview(source, &canonical)
    })
}

// The ordinary checker also enforces the selected-import boundary.
fn checked_diagnostics(
    source: &str,
    include_help: bool,
) -> Result<Vec<semaprax::diagnostic::Diagnostic>, u8> {
    let diagnostics = match semaprax::check_with_diagnostics(source, Path::new(LABEL)) {
        Ok((_, warnings)) => warnings,
        Err(errors) => errors,
    };
    let refused = || {
        eprintln!("editor-buffer diagnostics cannot be represented");
        1u8
    };
    if diagnostics.len() > 8192 {
        return Err(refused());
    }
    let mut budget = MAX_REPORT;
    for diagnostic in &diagnostics {
        let cost = diagnostic
            .message
            .len()
            .saturating_mul(6)
            .saturating_add(256);
        let help_cost = if include_help {
            diagnostic
                .help
                .as_ref()
                .map_or(0, |h| h.len().saturating_mul(6))
        } else {
            0
        };
        budget = budget
            .checked_sub(cost.saturating_add(help_cost))
            .ok_or_else(refused)?;
        let span = diagnostic.span.ok_or_else(refused)?;
        if diagnostic.path.as_deref().is_some_and(|p| p != LABEL)
            || source.get(span.start..span.end).is_none()
        {
            return Err(refused());
        }
    }
    Ok(diagnostics)
}

fn check_projection(
    source: &str,
    page: Option<(usize, usize, &str)>,
) -> Result<serde_json::Value, u8> {
    let diagnostics = checked_diagnostics(source, page.is_some())?;
    let rejected = diagnostics.iter().any(|d| d.severity.is_error());
    let mut rows = Vec::with_capacity(diagnostics.len());
    for diagnostic in diagnostics {
        let span = diagnostic.span.expect("validated diagnostic span");
        let mut row = serde_json::json!({
            "code": diagnostic.code, "severity": diagnostic.severity.as_str(),
            "message": diagnostic.message.as_ref(), "start":span.start, "end":span.end,
        });
        if page.is_some() {
            row["help"] = serde_json::json!(diagnostic.help);
        }
        rows.push(row);
    }
    let status = if rejected { "rejected" } else { "valid" };
    if let Some((offset, limit, hash)) = page {
        return explain::page(source, rows, status, offset, limit, hash).ok_or_else(|| {
            eprintln!("editor-buffer diagnostics cannot be represented");
            1u8
        });
    }
    Ok(serde_json::json!({"status":status,"diagnostics":rows}))
}

/// The edits of a checked field or case rename, or without a name its places.
pub(super) fn member_edits(
    source: &str,
    offset: usize,
    name: Option<&str>,
) -> Option<serde_json::Value> {
    Some(member_rename::project(source, offset, name)?["edits"].take())
}

mod local_rename {
    // Checked, revision-bound preview for scalar local bindings.
    use semaprax::ast::Span;
    use semaprax::hir::{
        self, ResolvedExpr, ResolvedExprKind as E, ResolvedStatement as S, ResolvedType as T,
    };
    use semaprax::lexer::{self, Token, TokenKind};
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    use std::path::Path;

    #[derive(Clone, Debug, Eq, PartialEq)]
    struct Site {
        id: String,
        name: String,
        start: usize,
        end: usize,
        declaration: bool,
    }
    fn supported_type(t: &T) -> bool {
        matches!(
            t,
            T::I64 | T::I32 | T::U8 | T::Usize | T::Bool | T::Char | T::String
        )
    }
    fn token(tokens: &[Token], span: Span, name: &str) -> Option<(usize, usize)> {
        let i = tokens
            .binary_search_by_key(&span.start, |t| t.span.start)
            .ok()?;
        let t = &tokens[i];
        if t.span.end > span.end || !matches!(&t.kind, TokenKind::Ident(s) if s == name) {
            return None;
        }
        Some((t.span.start, t.span.end))
    }
    fn walk(
        e: &ResolvedExpr,
        tokens: &[Token],
        sites: &mut Vec<Site>,
        calls: &mut Vec<(String, String)>,
        depth: usize,
    ) -> Option<()> {
        if depth >= 128 || sites.len() >= 32768 || !supported_type(&e.ty) {
            return None;
        }
        match &e.kind {
            E::Place(p) if p.projections.is_empty() => {
                let t = tokens.get(
                    tokens
                        .binary_search_by_key(&e.span.start, |t| t.span.start)
                        .ok()?,
                )?;
                if t.span.end != e.span.end {
                    return None;
                }
                let TokenKind::Ident(name) = &t.kind else {
                    return None;
                };
                sites.push(Site {
                    id: p.root.as_str().into(),
                    name: name.clone(),
                    start: e.span.start,
                    end: e.span.end,
                    declaration: false,
                });
            }
            E::Int(_)
            | E::Int32(_)
            | E::Uint8(_)
            | E::Usize(_)
            | E::Char(_)
            | E::Bool(_)
            | E::String(_) => {}
            E::Unary { value, .. } => walk(value, tokens, sites, calls, depth + 1)?,
            E::Binary { left, right, .. } => {
                walk(left, tokens, sites, calls, depth + 1)?;
                walk(right, tokens, sites, calls, depth + 1)?;
            }
            E::If {
                condition,
                then_branch,
                else_branch,
            } => {
                walk(condition, tokens, sites, calls, depth + 1)?;
                walk(then_branch, tokens, sites, calls, depth + 1)?;
                walk(else_branch, tokens, sites, calls, depth + 1)?;
            }
            E::Call {
                callee,
                type_arguments,
                instance,
                args,
            } if type_arguments.is_empty() && instance.is_none() => {
                if calls.len() >= 32768 {
                    return None;
                }
                calls.push((e.id.as_str().into(), callee.as_str().into()));
                for arg in args {
                    walk(arg, tokens, sites, calls, depth + 1)?;
                }
            }
            E::Block { statements, tail } => {
                for statement in statements {
                    let S::Let {
                        binding,
                        mutable: false,
                        value,
                        ..
                    } = statement
                    else {
                        return None;
                    };
                    if !supported_type(&binding.ty) {
                        return None;
                    }
                    walk(value, tokens, sites, calls, depth + 1)?;
                    let (start, end) = token(tokens, binding.span, &binding.name)?;
                    sites.push(Site {
                        id: binding.id.as_str().into(),
                        name: binding.name.clone(),
                        start,
                        end,
                        declaration: true,
                    });
                }
                walk(tail, tokens, sites, calls, depth + 1)?;
            }
            _ => return None,
        }
        Some(())
    }
    type Inventory = (Vec<Site>, Vec<(String, String)>);

    fn inventory(source: &str) -> Option<Inventory> {
        let ast = semaprax::check(source, Path::new(super::LABEL)).ok()?;
        let program = hir::resolve(&ast).ok()?;
        hir::validate(&program).ok()?;
        if !program.function_templates.is_empty()
            || !program.function_instances.is_empty()
            || program.functions.len() > 4096
        {
            return None;
        }
        let tokens = lexer::lex(source, super::LABEL).ok()?;
        let mut sites = Vec::new();
        let mut calls = Vec::new();
        for f in &program.functions {
            if !f.effects.is_empty() || f.yields.is_some() || !supported_type(&f.return_type) {
                return None;
            }
            for p in &f.params {
                if !supported_type(&p.ty) {
                    return None;
                }
                let (start, end) = token(&tokens, p.span, &p.name)?;
                sites.push(Site {
                    id: p.id.as_str().into(),
                    name: p.name.clone(),
                    start,
                    end,
                    declaration: true,
                });
            }
            for expression in f.requires.iter().chain(&f.ensures).chain([&f.body]) {
                walk(expression, &tokens, &mut sites, &mut calls, 0)?;
            }
        }
        sites.sort_by_key(|s| s.start);
        if sites.len() > 32768 || sites.windows(2).any(|s| s[0].end > s[1].start) {
            return None;
        }
        Some((sites, calls))
    }
    fn valid_name(name: &str) -> bool {
        let mut b = name.bytes();
        name.len() <= 128
            && b.next()
                .is_some_and(|c| c.is_ascii_lowercase() || c == b'_')
            && b.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    }
    fn selection<'a>(
        source: &str,
        sites: &'a [Site],
        offset: usize,
    ) -> Option<(&'a Site, Vec<&'a Site>)> {
        if offset >= source.len() || !source.is_char_boundary(offset) {
            return None;
        }
        let selected = sites.iter().find(|s| s.start <= offset && offset < s.end)?;
        let edits: Vec<_> = sites.iter().filter(|s| s.id == selected.id).collect();
        if edits.iter().filter(|s| s.declaration).count() != 1
            || edits.iter().any(|s| {
                s.name != selected.name || source.get(s.start..s.end) != Some(s.name.as_str())
            })
        {
            return None;
        }
        Some((selected, edits))
    }
    pub(super) fn references(source: &str, offset: usize) -> Option<Value> {
        let (sites, _) = inventory(source)?;
        let (selected, matches) = selection(source, &sites, offset)?;
        let rows: Vec<_> = matches
            .iter()
            .map(|s| {
                json!({
                    "start": s.start, "end": s.end, "declaration": s.declaration
                })
            })
            .collect();
        Some(json!({"target":selected.id,"name":selected.name,"sites":rows}))
    }
    pub(super) fn project(source: &str, offset: usize, replacement: Option<&str>) -> Option<Value> {
        let (sites, calls) = inventory(source)?;
        let (selected, edits) = selection(source, &sites, offset)?;
        let rows: Vec<_> = edits
            .iter()
            .map(|s| json!({"start":s.start,"end":s.end}))
            .collect();
        let mut candidate_hash = None;
        if let Some(name) = replacement {
            if !valid_name(name) || name == selected.name {
                return None;
            }
            let mut candidate = String::new();
            let mut cursor = 0;
            for site in &edits {
                candidate.push_str(&source[cursor..site.start]);
                candidate.push_str(name);
                cursor = site.end;
            }
            candidate.push_str(&source[cursor..]);
            if candidate.len() > 1024 * 1024 {
                return None;
            }
            let (after, after_calls) = inventory(&candidate)?;
            if calls != after_calls {
                return None;
            }
            if after.len() != sites.len()
                || sites.iter().zip(&after).any(|(before, after)| {
                    before.id != after.id
                        || before.declaration != after.declaration
                        || after.name
                            != if before.id == selected.id {
                                name
                            } else {
                                &before.name
                            }
                })
            {
                return None;
            }
            candidate_hash = Some(format!(
                "sha256:{:x}",
                semaprax::digest_hex::LowerHex(Sha256::digest(candidate.as_bytes()))
            ));
        }
        Some(
            json!({"target":selected.id,"name":selected.name,"replacement":replacement,"edits":rows,"candidate_sha256":candidate_hash}),
        )
    }
}

mod member_rename {
    use semaprax::ast::TypeDeclarationKind;
    use semaprax::lexer::{self, TokenKind};
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    use std::path::Path;

    struct Member<'a> {
        owner: &'a str,
        id: &'a str,
        name: &'a str,
        case: bool,
    }

    fn safe_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 256
            && !id.chars().any(|c| c.is_whitespace() || c.is_control())
    }

    fn valid_name(name: &str) -> bool {
        let mut bytes = name.bytes();
        name.len() <= 128
            && bytes
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
            && bytes.all(|c| c.is_ascii_alphanumeric() || c == b'_')
    }

    fn operation(member: &Member<'_>, name: &str) -> String {
        if member.case {
            format!(
                "rename-case owner {} case {} to {}",
                member.owner, member.id, name
            )
        } else {
            format!(
                "rename-member owner {} member {} to {}",
                member.owner, member.id, name
            )
        }
    }

    fn preview(
        source: &str,
        member: &Member<'_>,
        name: &str,
    ) -> Option<Vec<(usize, usize, String)>> {
        if !valid_name(name) || name == member.name {
            return None;
        }
        let edits = semaprax::patch::preview_member_edits(source, &operation(member, name))?;
        if edits.is_empty() || edits.len() > 32768 {
            return None;
        }
        let mut end = 0;
        for (start, stop, text) in &edits {
            if *start < end
                || *start >= *stop
                || source.get(*start..*stop) != Some(member.name)
                || text.len() > 1024 * 1024
            {
                return None;
            }
            end = *stop;
        }
        Some(edits)
    }

    pub(super) fn project(source: &str, offset: usize, replacement: Option<&str>) -> Option<Value> {
        if offset >= source.len() || !source.is_char_boundary(offset) {
            return None;
        }
        let tokens = lexer::lex(source, super::LABEL).ok()?;
        let token = tokens
            .iter()
            .find(|t| t.span.start <= offset && offset < t.span.end)?;
        let TokenKind::Ident(spelling) = &token.kind else {
            return None;
        };
        let program = semaprax::check(source, Path::new(super::LABEL)).ok()?;
        let mut candidates = Vec::new();
        for ty in &program.types {
            if !ty.explicit_id || !safe_id(&ty.stable_id) {
                continue;
            }
            match &ty.kind {
                TypeDeclarationKind::Record { fields } => {
                    for field in fields {
                        if field.explicit_id && field.name == *spelling && safe_id(&field.stable_id)
                        {
                            candidates.push(Member {
                                owner: &ty.stable_id,
                                id: &field.stable_id,
                                name: &field.name,
                                case: false,
                            });
                        }
                    }
                }
                TypeDeclarationKind::Variant { cases } => {
                    for case in cases {
                        if !case.explicit_id || !safe_id(&case.stable_id) {
                            continue;
                        }
                        if case.name == *spelling {
                            candidates.push(Member {
                                owner: &ty.stable_id,
                                id: &case.stable_id,
                                name: &case.name,
                                case: true,
                            });
                        }
                        for field in &case.fields {
                            if field.explicit_id
                                && field.name == *spelling
                                && safe_id(&field.stable_id)
                            {
                                candidates.push(Member {
                                    owner: &case.stable_id,
                                    id: &field.stable_id,
                                    name: &field.name,
                                    case: false,
                                });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if candidates.is_empty() || candidates.len() > 8 {
            return None;
        }
        let fresh = |case: bool| {
            (0..32)
                .map(|i| {
                    if case {
                        format!("SemapraxRenameProbe{i}")
                    } else {
                        format!("semaprax_rename_probe_{i}")
                    }
                })
                .find(|name| {
                    !tokens.iter().any(
                        |token| matches!(&token.kind, TokenKind::Ident(value) if value == name),
                    )
                })
        };
        let mut selected = None;
        for member in &candidates {
            let name = fresh(member.case)?;
            let edits = preview(source, member, &name)?;
            if edits
                .iter()
                .any(|(start, end, _)| *start <= offset && offset < *end)
            {
                if selected.is_some() {
                    return None;
                }
                selected = Some((member, edits));
            }
        }
        let (member, probe) = selected?;
        let (edits, candidate_sha256) = if let Some(name) = replacement {
            let edits = preview(source, member, name)?;
            if edits
                .iter()
                .map(|(a, b, _)| (a, b))
                .ne(probe.iter().map(|(a, b, _)| (a, b)))
            {
                return None;
            }
            let mut candidate = String::new();
            let mut cursor = 0;
            for (start, end, text) in &edits {
                candidate.push_str(&source[cursor..*start]);
                candidate.push_str(text);
                cursor = *end;
                if candidate.len() > 1024 * 1024 {
                    return None;
                }
            }
            candidate.push_str(&source[cursor..]);
            if candidate.len() > 1024 * 1024 {
                return None;
            }
            let hash = format!(
                "sha256:{:x}",
                semaprax::digest_hex::LowerHex(Sha256::digest(candidate.as_bytes()))
            );
            (edits, Some(hash))
        } else {
            (probe, None)
        };
        let rows: Vec<_> = edits
            .iter()
            .map(|(start, end, text)| {
                json!({
                    "start": start, "end": end, "text": replacement.map(|_| text)
                })
            })
            .collect();
        Some(
            json!({"target":member.id,"name":member.name,"replacement":replacement,"edits":rows,"candidate_sha256":candidate_sha256}),
        )
    }
}
