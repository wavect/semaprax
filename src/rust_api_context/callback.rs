//! A manual callback is identified by its explicit ID. Neither a source name
//! nor a Rust path selects a declaration on this route.

use super::{render, MAX_BYTES};
use crate::ast::Program;
use crate::diagnostic::Diagnostic;
use crate::hir::{
    self, lexical_exit::ChildCursor, DeclarationId, OwnershipMode, ResolvedExpr, ResolvedExprKind,
    ResolvedImportFailure, ResolvedImportResultKind, ResolvedProgram,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Verify one source and describe a manual native Rust callback without
/// constructing its module graph. Only the sorted caller suffix may be omitted.
/// The byte limit includes the JSON envelope but excludes any CLI line ending.
pub fn native_rust_callback_context_json(
    program: &Program,
    symbol: &str,
    requested_max_bytes: usize,
) -> Result<Option<String>, Vec<Diagnostic>> {
    let Some(source) = program
        .interfaces
        .iter()
        .flat_map(|i| &i.imports)
        .find(|import| {
            import.native_rust
                && import.explicit_id
                && import.stable_id == symbol
                && !import.index_selected
                && import.rust_path.is_none()
                && import.selected_signature.is_none()
                && import.selected_index_digest.is_none()
                && import.selected_receiver.is_none()
        })
    else {
        return Ok(None);
    };

    let resolved = hir::resolve(program)?;
    let import = resolved
        .interfaces
        .iter()
        .flat_map(|i| &i.imports)
        .find(|import| import.id.as_str() == symbol)
        .ok_or_else(|| vec![Diagnostic::io("SPX-G002", "missing resolved Rust callback")])?;
    let parameters = import
        .parameters
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "type_id": p.ty.identity_key(),
                "ownership_mode": ownership(p.ownership),
                "consumes_on_failure": p.consumes_on_failure,
            })
        })
        .collect::<Vec<_>>();
    let failure = match &import.failure {
        ResolvedImportFailure::Infallible => json!({"kind":"infallible"}),
        ResolvedImportFailure::Status {
            domain_id,
            normalization,
        } => json!({
            "kind":"status", "domain_id":domain_id, "normalization":normalization,
        }),
    };
    let mut result = json!({
        "type": source.result.to_string(),
        "ownership_mode": ownership(import.result.ownership),
    });
    // Match graph result spelling where a nominal source name is resolved.
    match &import.result.kind {
        ResolvedImportResultKind::OwnedResource { resource } => {
            result["type"] = json!(resource.as_str())
        }
        ResolvedImportResultKind::OwnedResultResourceI64 { resource } => {
            result["type"] = json!("Result<resource, i64>");
            result["resource"] = json!(resource.as_str());
        }
        _ => {}
    }
    let callers = direct_callers(&resolved, &import.id);
    let limit = requested_max_bytes.min(MAX_BYTES);
    let envelope = json!({
        "schema":"semaprax.native-rust-callback-context.v1",
        "revision":crate::graph::revision(program),
        "module":resolved.module,
        "interface_id":import.interface.as_str(),
        "import_id":import.id.as_str(),
        "name":import.name,
        "parameters":parameters,
        "result":result,
        "effects":import.effects,
        "required_authority":import.required_authority,
        "failure":failure,
        "callers":[],
        "caller_count":callers.len(),
        "truncated":!callers.is_empty(),
        "budget":{"max_bytes":limit,"used_bytes":0},
    });
    bounded(envelope, callers, limit).map(Some)
}

fn ownership(mode: OwnershipMode) -> &'static str {
    match mode {
        OwnershipMode::Value => "value",
        OwnershipMode::Own => "own",
        OwnershipMode::Borrow => "borrow",
        OwnershipMode::Shared => "shared",
    }
}

// As in the persistent call index, report the declaring function or template
// once, never an additional caller for every monomorphization or call site.
fn direct_callers<'a>(program: &'a ResolvedProgram, target: &DeclarationId) -> BTreeSet<&'a str> {
    let functions = program
        .functions
        .iter()
        .map(|f| (&f.id, &f.requires, &f.body, &f.ensures));
    let templates = program
        .function_templates
        .iter()
        .map(|f| (&f.id, &f.requires, &f.body, &f.ensures));
    let mut callers = BTreeSet::new();
    let mut stack = Vec::new();
    for (id, requires, body, ensures) in functions.chain(templates) {
        if requires
            .iter()
            .chain(std::iter::once(body))
            .chain(ensures)
            .any(|root| calls(root, target, &mut stack))
        {
            callers.insert(id.as_str());
        }
    }
    callers
}

fn calls<'a>(
    root: &'a ResolvedExpr,
    target: &DeclarationId,
    stack: &mut Vec<ChildCursor<'a>>,
) -> bool {
    stack.clear();
    stack.push(ChildCursor::new(root));
    while let Some(frame) = stack.last_mut() {
        if !frame.is_started()
            && matches!(&frame.expression().kind,
            ResolvedExprKind::NativeRustImportCall(call) if &call.import == target)
        {
            return true;
        }
        if let Some(child) = frame.next() {
            stack.push(ChildCursor::new(child));
        } else {
            stack.pop();
        }
    }
    false
}

fn bounded(
    mut envelope: Value,
    callers: BTreeSet<&str>,
    limit: usize,
) -> Result<String, Vec<Diagnostic>> {
    let minimum = render(envelope.clone());
    let Some(mut space) = limit.checked_sub(minimum.len()) else {
        return Err(vec![Diagnostic::io(
            "SPX-G004",
            format!("native Rust callback context requires at least {} output bytes but max_bytes is {limit}", minimum.len()),
        )]);
    };
    // Size only a bounded prefix. JSON escaping, separators, the additional
    // byte of false and the decimal width of used_bytes all count.
    let mut prefix = Vec::new();
    for &id in &callers {
        if id.len() > space {
            break;
        }
        let cost = json!(id).to_string().len() + usize::from(!prefix.is_empty());
        let Some(left) = space.checked_sub(cost) else {
            break;
        };
        prefix.push(id);
        space = left;
    }
    while !prefix.is_empty() {
        envelope["truncated"] = json!(prefix.len() < callers.len());
        envelope["callers"] = json!(prefix);
        let text = render(envelope.clone());
        if text.len() <= limit {
            return Ok(text);
        }
        prefix.pop();
    }
    Ok(minimum)
}
