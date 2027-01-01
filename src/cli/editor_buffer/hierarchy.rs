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
fn classes<'a>(program: &'a Program, nodes: &mut Nodes<'_>) -> Option<Vec<(&'a str, &'a str)>> {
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
    let mut imports = BTreeMap::new();
    for item in &program.module_uses {
        imports
            .entry(item.alias.as_str())
            .or_insert(item.persistent_id.as_str());
    }
    let mut edges = Vec::new();
    for ty in &program.types {
        let Some(base) = ty.class_parent() else {
            continue;
        };
        let Type::Named { name, arguments } = base else {
            return None;
        };
        if !arguments.is_empty() {
            return None;
        }
        let stable = ids
            .get(name.as_str())
            .or_else(|| imports.get(name.as_str()))?;
        edges.push((ty.stable_id.as_str(), *stable));
    }
    Some(edges)
}

fn supported(program: &Program) -> bool {
    program.interfaces.is_empty()
        && program.agents.is_empty()
        && program.session_protocols.is_empty()
}

fn parse(source: &str) -> Option<Program> {
    if source.len() > MAX_BUFFER {
        return None;
    }
    #[cfg(test)]
    PARSES.set(PARSES.get() + 1);
    semaprax::parse(source, "editor.spx").ok()
}

fn facts(program: &Program, project: bool) -> Option<Value> {
    if !supported(program) {
        return None;
    }
    #[cfg(test)]
    TABLES.set(TABLES.get() + 1);
    if project {
        return semaprax::static_protocol::declared_facts(program).ok();
    }
    if !program.module_uses.is_empty() {
        return None;
    }
    // A compatible signature alone cannot establish source admission.
    let facts = semaprax::static_protocol::facts(program).ok()?;
    (facts["full_source_admitted"] == true).then_some(facts)
}

#[cfg(test)]
thread_local! {
    pub(crate) static PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static TABLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
/// The neighborhood in one module of a Project that the caller has checked.
/// An imported declaration may be the root or the parent. It has no node here,
/// because another module declares it.
pub(crate) fn checked(source: &str, root: &str) -> Option<Value> {
    let program = parse(source)?;
    let facts = facts(&program, true)?;
    neighborhood(source, root, &program, &facts)
}

pub(crate) fn project(source: &str, root: &str) -> Option<Value> {
    let program = parse(source)?;
    let facts = facts(&program, false)?;
    neighborhood(source, root, &program, &facts)
}

struct Inventory<'a> {
    classes: Vec<(&'a str, &'a str)>,
    spans: BTreeMap<(&'a str, &'a str), Span>,
    imports: BTreeSet<&'a str>,
    rows: BTreeMap<String, Value>,
}

fn inventory<'a>(source: &str, program: &'a Program) -> Option<Inventory<'a>> {
    let mut nodes = Nodes {
        source,
        rows: BTreeMap::new(),
    };
    let classes = classes(program, &mut nodes)?;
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
    Some(Inventory {
        classes,
        spans,
        imports: program
            .module_uses
            .iter()
            .map(|item| item.persistent_id.as_str())
            .collect(),
        rows: nodes.rows,
    })
}

fn neighborhood(source: &str, root: &str, program: &Program, facts: &Value) -> Option<Value> {
    let Inventory {
        classes,
        spans,
        imports,
        mut rows,
    } = inventory(source, program)?;
    let mut parent = None;
    let mut children = Vec::new();
    for (child, base) in classes {
        if child == root {
            parent = Some(base.to_owned());
        }
        if base == root {
            children.push(child.to_owned());
        }
    }
    children.sort();
    let imported = |id: &str| !rows.contains_key(id) && imports.contains(id);
    if !rows.contains_key(root) && !imported(root) {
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
    rows.retain(|id, _| selected.contains(id.as_str()));
    if rows.len() != selected.len() {
        return None;
    }
    Some(json!({
        "schema":"semaprax.hierarchy.v1", "root":root, "nodes":rows,
        "parent":parent, "children":children, "implementations":implementations
    }))
}

/// Compact request-local declarations. The text, AST and fact table do not
/// travel with the item. These are exactly the selectable kinds for LSP.
pub(crate) struct TypeNode {
    pub(crate) file: usize,
    pub(crate) kind: &'static str,
    pub(crate) name: Span,
    pub(crate) whole: Span,
}

#[derive(Default)]
pub(crate) struct TypeIndex {
    declarations: BTreeMap<String, TypeNode>,
    refused: BTreeSet<String>,
    pub(crate) above: BTreeSet<String>,
    pub(crate) below: BTreeSet<String>,
}

impl TypeIndex {
    pub(crate) fn get(&self, id: &str) -> Option<&TypeNode> {
        if self.refused.contains(id) {
            return None;
        }
        self.declarations.get(id)
    }

    fn edge(&mut self, root: &str, child: &str, base: &str, valid: bool) {
        if !valid {
            // Both endpoint neighborhoods would select the bad row. Do not
            // turn an unrelated selector's failure into a global refusal.
            self.refused.extend([child.to_owned(), base.to_owned()]);
        } else if root == child {
            self.above.insert(base.to_owned());
        } else if root == base {
            self.below.insert(child.to_owned());
        }
    }

    fn collect(
        &mut self,
        file: usize,
        source: &str,
        program: &Program,
        project: bool,
        root: &str,
    ) -> Option<()> {
        let facts = facts(program, project)?;
        let inventory = inventory(source, program)?;
        let available =
            |id: &str| inventory.rows.contains_key(id) || inventory.imports.contains(id);
        for &(child, base) in &inventory.classes {
            self.edge(root, child, base, available(child) && available(base));
        }
        for row in facts["implementations"].as_array()? {
            let id = row["id"].as_str()?;
            let protocol = row["protocol_id"].as_str()?;
            let receiver = row["receiver_id"].as_str()?;
            let mut valid = available(id) && available(protocol) && available(receiver);
            for binding in row["members"].as_array()? {
                let method = binding["method_id"].as_str()?;
                let function = binding["function_id"].as_str()?;
                valid &= inventory.spans.contains_key(&(id, method))
                    && available(method)
                    && available(function);
            }
            self.edge(root, receiver, protocol, valid);
        }
        let mut declare = |id: &str, kind, name, whole| {
            let node = TypeNode {
                file,
                kind,
                name,
                whole,
            };
            if self.declarations.insert(id.to_owned(), node).is_some() {
                self.refused.insert(id.to_owned());
            }
        };
        for ty in &program.types {
            let kind = match ty.kind {
                TypeDeclarationKind::Record { .. } => "record",
                TypeDeclarationKind::Class { .. } => "class",
                _ => continue,
            };
            declare(&ty.stable_id, kind, ty.name_span, ty.span);
        }
        for p in &program.protocols {
            declare(&p.stable_id, "protocol", p.name_span, p.span);
        }
        Some(())
    }
}

/// A Project has already passed Project admission. The standalone path still
/// needs full source admission here. Discard each module before the next parse.
pub(crate) fn type_index(texts: &[(&str, &str)], project: bool, root: &str) -> Option<TypeIndex> {
    let mut index = TypeIndex::default();
    let mut unavailable = Vec::new();
    for (file, &(_, source)) in texts.iter().enumerate() {
        let Some(program) = parse(source) else {
            if !project {
                return None;
            }
            unavailable.push(source);
            continue;
        };
        if index
            .collect(file, source, &program, project, root)
            .is_none()
        {
            index
                .refused
                .extend(program.module_uses.iter().map(|u| u.persistent_id.clone()));
            index
                .refused
                .extend(program.types.iter().map(|t| t.stable_id.clone()));
            index
                .refused
                .extend(program.protocols.iter().map(|p| p.stable_id.clone()));
        }
    }
    // A source outside the parser cap cannot grant any relation. Only rule
    // out participation when none of the possible quoted spellings can match.
    // Scan consecutive quote pairs once, including any in comments.
    let quoted_id = root.contains('"')
        || index
            .above
            .iter()
            .chain(&index.below)
            .any(|id| id.contains('"'));
    for source in unavailable {
        let mut quotes = source.match_indices('"').map(|(offset, _)| offset);
        let Some(mut start) = quotes.next() else {
            continue;
        };
        for end in quotes {
            let piece = &source[start + 1..end];
            let literal = &source[start..=end];
            start = end;
            let tokens;
            let candidate = if piece.contains('\\') {
                // A quoted ID could straddle two pieces. Otherwise no ID
                // accepted by Nodes::insert exceeds 256 ten-byte escapes.
                if quoted_id && piece.ends_with('\\') {
                    return None;
                }
                if piece.len() > 256 * 10 {
                    continue;
                }
                let Ok(lexed) = semaprax::lexer::lex(literal, "editor.spx") else {
                    continue;
                };
                tokens = lexed;
                let semaprax::lexer::TokenKind::String(value) = &tokens.first()?.kind else {
                    return None;
                };
                value.as_str()
            } else {
                piece
            };
            if candidate == root
                || index.above.contains(candidate)
                || index.below.contains(candidate)
            {
                index.refused.insert(candidate.to_owned());
            }
        }
    }
    Some(index)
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
