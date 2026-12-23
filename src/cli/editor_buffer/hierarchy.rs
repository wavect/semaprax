//! Read-only neighborhoods of checked static bindings and class declarations.
use super::{envelope, suggest::MAX_BUFFER, MAX_REPORT};
use semaprax::ast::{Program, Span, Type, TypeDeclarationKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};

struct Nodes<'a> {
    source: &'a str,
    rows: BTreeMap<String, Value>,
}

impl Nodes<'_> {
    fn insert(
        &mut self,
        id: &str,
        explicit: bool,
        kind: &str,
        name: Option<&str>,
        span: Span,
    ) -> Option<()> {
        let bytes = self.source.get(span.start..span.end)?;
        if !explicit
            || id.is_empty()
            || id.len() > 256
            || id.chars().any(char::is_control)
            || self.rows.len() >= 4096
            || bytes.is_empty()
            || name.is_some_and(|s| s.len() > 128 || s != bytes)
        {
            return None;
        }
        let row = json!({"kind":kind,"name":name,"start":span.start,"end":span.end});
        self.rows.insert(id.to_owned(), row).is_none().then_some(())
    }
}

/// HIR has already verified the nominal class parent, including cycles and
/// inheritance restrictions. Translate its source name to a stable ID.
fn classes(
    program: &Program,
    nodes: &mut Nodes<'_>,
    root: &str,
) -> Option<(Option<String>, Vec<String>)> {
    let mut ids = BTreeMap::new();
    for ty in &program.types {
        let kind = match ty.kind {
            TypeDeclarationKind::Record { .. } => "record",
            TypeDeclarationKind::Class { .. } => {
                if ids
                    .insert(ty.name.as_str(), ty.stable_id.as_str())
                    .is_some()
                {
                    return None;
                }
                "class"
            }
            _ => continue,
        };
        nodes.insert(
            &ty.stable_id,
            ty.explicit_id,
            kind,
            Some(&ty.name),
            ty.name_span,
        )?;
    }
    let mut parent = None;
    let mut children = Vec::new();
    for ty in &program.types {
        let Some(base) = &ty.extends else { continue };
        let Type::Named { name, arguments } = base else {
            return None;
        };
        if !arguments.is_empty() {
            return None;
        }
        let import = || program.module_uses.iter().find(|item| item.alias == *name);
        let stable = match ids.get(name.as_str()) {
            Some(id) => *id,
            None => import()?.persistent_id.as_str(),
        };
        if ty.stable_id == root {
            parent = Some(stable.to_owned());
        }
        if stable == root {
            children.push(ty.stable_id.clone());
        }
    }
    children.sort();
    Some((parent, children))
}

fn parse(source: &str) -> Option<Program> {
    if source.len() > MAX_BUFFER {
        return None;
    }
    let program = semaprax::parse(source, "editor.spx").ok()?;
    (program.interfaces.is_empty()
        && program.agents.is_empty()
        && program.session_protocols.is_empty())
    .then_some(program)
}

/// The neighborhood in one module of a Project that the caller has checked.
/// An imported declaration may be the root or the parent. It has no node here,
/// because another module declares it.
pub(crate) fn checked(source: &str, root: &str) -> Option<Value> {
    let program = parse(source)?;
    let facts = semaprax::static_protocol::declared_facts(&program).ok()?;
    neighborhood(source, root, &program, &facts)
}

pub(crate) fn project(source: &str, root: &str) -> Option<Value> {
    let program = parse(source)?;
    if !program.module_uses.is_empty() {
        return None;
    }
    // This route requires full source admission. A compatible signature on
    // its own cannot establish a relationship or authorize a source edit.
    let facts = semaprax::static_protocol::facts(&program).ok()?;
    if facts["full_source_admitted"] != true {
        return None;
    }
    neighborhood(source, root, &program, &facts)
}

fn neighborhood(source: &str, root: &str, program: &Program, facts: &Value) -> Option<Value> {
    let mut nodes = Nodes {
        source,
        rows: BTreeMap::new(),
    };
    let (parent, children) = classes(program, &mut nodes, root)?;
    for protocol in &program.protocols {
        nodes.insert(
            &protocol.stable_id,
            protocol.explicit_id,
            "protocol",
            Some(&protocol.name),
            protocol.name_span,
        )?;
        for method in &protocol.methods {
            nodes.insert(
                &method.stable_id,
                method.explicit_id,
                "requirement",
                Some(&method.name),
                method.name_span,
            )?;
        }
    }
    for f in &program.functions {
        nodes.insert(
            &f.stable_id,
            f.explicit_id,
            "function",
            Some(&f.name),
            f.name_span,
        )?;
    }
    let mut spans = BTreeMap::new();
    for item in &program.implementations {
        nodes.insert(
            &item.stable_id,
            item.explicit_id,
            "implementation",
            None,
            item.span,
        )?;
        for member in &item.members {
            spans.insert(
                (item.stable_id.as_str(), member.method_id.as_str()),
                member.span,
            );
        }
    }
    let imported = |id: &str| {
        let mut imports = program.module_uses.iter();
        !nodes.rows.contains_key(id) && imports.any(|item| item.persistent_id == id)
    };
    if !nodes.rows.contains_key(root) && !imported(root) {
        return None;
    }
    let mut selected = BTreeSet::from([root]);
    selected.extend(parent.iter().chain(&children).map(String::as_str));
    let mut implementations = Vec::new();
    // Facts are in stable-ID order, independently of declaration order.
    for row in facts["implementations"].as_array()? {
        let id = row["id"].as_str()?;
        let protocol = row["protocol_id"].as_str()?;
        let receiver = row["receiver_id"].as_str()?;
        let whole = [id, protocol, receiver].contains(&root);
        let mut members = Vec::new();
        for binding in row["members"].as_array()? {
            let method = binding["method_id"].as_str()?;
            let function = binding["function_id"].as_str()?;
            if whole || method == root || function == root {
                let span = spans.get(&(id, method))?;
                selected.extend([method, function]);
                members.push(
                    json!({"method":method,"function":function,"start":span.start,"end":span.end}),
                );
            }
        }
        if whole || !members.is_empty() {
            selected.extend([id, protocol, receiver]);
            implementations
                .push(json!({"id":id,"protocol":protocol,"receiver":receiver,"members":members}));
        }
    }
    selected.retain(|id| !imported(id));
    nodes.rows.retain(|id, _| selected.contains(id.as_str()));
    if nodes.rows.len() != selected.len() {
        return None;
    }
    Some(json!({
        "schema":"semaprax.hierarchy.v1", "root":root, "nodes":nodes.rows,
        "parent":parent, "children":children, "implementations":implementations
    }))
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let bad = || {
        eprintln!("invalid editor-buffer hierarchy arguments");
        2u8
    };
    let [id, size] = args else { return Err(bad()) };
    let budget = size.parse::<usize>().map_err(|_| bad())?;
    if id.is_empty()
        || id.len() > 256
        || !size.bytes().all(|b| b.is_ascii_digit())
        || !(1..=MAX_REPORT).contains(&budget)
    {
        return Err(bad());
    }
    let refuse = || {
        eprintln!("editor-buffer hierarchy refused source, identity or budget");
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
    let projection = project(&source, id).ok_or_else(refuse)?;
    let digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    );
    let mut bytes =
        serde_json::to_vec(&envelope("hierarchy", &digest, projection)).map_err(|_| refuse())?;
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
