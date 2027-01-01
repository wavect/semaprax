//! Authored references are independent of checked instance reachability.
use semaprax::ast::{ExprKind, Function, ModuleUseKind, Statement, TypeDeclarationKind};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const MAX_SOURCES: usize = 128;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_SITES: usize = 4096;

pub(super) fn collect(
    sources: &BTreeMap<String, String>,
    provider: &str,
) -> Result<Vec<Value>, String> {
    if provider.is_empty()
        || provider.len() > 256
        || sources.len() > MAX_SOURCES
        || sources
            .values()
            .try_fold(0usize, |n, s| n.checked_add(s.len()))
            .filter(|n| *n <= MAX_BYTES)
            .is_none()
    {
        return Err("impact inventory exceeds bounds".into());
    }
    let mut result = Vec::new();
    let mut remaining = super::MAX_REPORT;
    for (path, source) in sources {
        let program = semaprax::parse(source, path).map_err(|_| "consumer parse refused")?;
        let imports: Vec<_> = program
            .module_uses
            .iter()
            .filter(|u| u.target_module == provider)
            .collect();
        if imports.is_empty() {
            continue;
        }
        let mut aliases = BTreeMap::new();
        for import in &imports {
            if import.kind == ModuleUseKind::Function
                && aliases.insert(import.alias.as_str(), *import).is_some()
            {
                return Err("ambiguous provider import".into());
            }
        }
        let mut functions: Vec<&Function> = program
            .functions
            .iter()
            .filter(|f| f.span != f.name_span)
            .collect();
        for declaration in &program.types {
            if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
                functions.extend(methods);
            }
        }
        let mut used = BTreeSet::new();
        // Walk each function twice regardless of the number of aliases. Do not
        // attribute a syntactic reference to a provider if shadowing is possible.
        for function in functions {
            let mut shadows: BTreeSet<_> = function.params.iter().map(|p| p.name.clone()).collect();
            let roots = function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures);
            let mut has_pattern = false;
            for root in roots.clone() {
                root.visit_all_nodes(&mut |node| match &node.kind {
                    ExprKind::Block { statements, .. } => {
                        for statement in statements {
                            match statement {
                                Statement::Let { name, .. }
                                | Statement::For { item: name, .. }
                                | Statement::ForBorrow { item: name, .. }
                                | Statement::ForOwn { item: name, .. } => {
                                    shadows.insert(name.clone());
                                }
                                _ => {}
                            }
                        }
                    }
                    ExprKind::Match { .. } | ExprKind::Closure { .. } => has_pattern = true,
                    _ => {}
                });
            }
            for root in roots {
                let mut exceeded = false;
                root.visit_all_nodes(&mut |node| {
                    if exceeded {return}
                    let (name,types)=match &node.kind {
                        ExprKind::Call { name, type_arguments, .. } => (name,Some(type_arguments)),
                        ExprKind::Var(name) => (name,None),
                        _=>return,
                    };
                    let Some(import)=aliases.get(name.as_str()) else {return};
                    let kind=if has_pattern || shadows.contains(name) || types.is_none() {"unknown"} else {"call"};
                    let args=types.map(|types|types.iter().map(ToString::to_string).collect::<Vec<_>>());
                    let row=json!({"kind":kind,"path":path,"id":import.persistent_id,"alias":import.alias,
                        "line":node.span.line,"column":node.span.column,
                        "enclosing":function.explicit_id.then_some(&function.stable_id),
                        "type_arguments":args});
                    used.insert(import.alias.as_str());
                    exceeded = !push(&mut result, &mut remaining, row);
                });
                if exceeded {
                    return Err("impact inventory exceeds bounds".into());
                }
            }
        }
        for import in imports {
            if import.kind == ModuleUseKind::Function && used.contains(import.alias.as_str()) {
                continue;
            }
            let row = json!({"kind":"import_only","path":path,"id":import.persistent_id,
                "alias":import.alias,"line":import.span.line,"column":import.span.column,
                "enclosing":Value::Null,"type_arguments":Value::Null});
            if !push(&mut result, &mut remaining, row) {
                return Err("impact inventory exceeds bounds".into());
            }
        }
    }
    Ok(result)
}

fn push(rows: &mut Vec<Value>, remaining: &mut usize, row: Value) -> bool {
    let Some(left) = remaining.checked_sub(row.to_string().len()) else {
        return false;
    };
    if rows.len() >= MAX_SITES {
        return false;
    }
    *remaining = left;
    rows.push(row);
    true
}
