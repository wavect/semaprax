//! Checked, source-bound declaration outline for standalone editor buffers.
use semaprax::ast::{FieldDeclaration, Function, Span, TypeDeclarationKind};
use semaprax::lexer::{Token, TokenKind};
use serde_json::{json, Value};
use std::collections::BTreeSet;

struct Builder<'a> {
    source: &'a str,
    tokens: &'a [Token],
    ids: BTreeSet<String>,
    count: usize,
}

impl Builder<'_> {
    fn node(
        &mut self,
        id: &str,
        explicit: bool,
        name: &str,
        kind: &str,
        (span, name_span): (Span, Span),
        mut children: Vec<Value>,
    ) -> Option<Value> {
        self.count += 1;
        if self.count > 4096
            || !explicit
            || id.is_empty()
            || id.len() > 256
            || id.chars().any(char::is_control)
            || name.is_empty()
            || name.len() > 128
            || !self.ids.insert(id.to_owned())
            || span.start > name_span.start
            || name_span.start >= name_span.end
            || name_span.end > span.end
            || span.end > self.source.len()
            || !self.source.is_char_boundary(span.start)
            || !self.source.is_char_boundary(span.end)
            || self.source.get(name_span.start..name_span.end)? != name
        {
            return None;
        }
        let token = self
            .tokens
            .binary_search_by_key(&name_span.start, |t| t.span.start)
            .ok()
            .and_then(|i| self.tokens.get(i))?;
        if !matches!(&token.kind, TokenKind::Ident(s) if s == name)
            || token.span.end != name_span.end
        {
            return None;
        }
        children.sort_by_key(|child| child["start"].as_u64().unwrap_or(u64::MAX));
        let mut last = span.start;
        for child in &children {
            let start = child["start"].as_u64()? as usize;
            let end = child["end"].as_u64()? as usize;
            if start < last || end > span.end {
                return None;
            }
            last = end;
        }
        Some(
            json!({"id":id,"name":name,"kind":kind,"start":span.start,"end":span.end,"name_start":name_span.start,"name_end":name_span.end,"children":children}),
        )
    }

    fn field(&mut self, f: &FieldDeclaration) -> Option<Value> {
        self.node(
            &f.stable_id,
            f.explicit_id,
            &f.name,
            "field",
            (f.span, f.name_span),
            vec![],
        )
    }
    fn function(&mut self, f: &Function, kind: &str) -> Option<Value> {
        self.node(
            &f.stable_id,
            f.explicit_id,
            &f.name,
            kind,
            (f.span, f.name_span),
            vec![],
        )
    }
}

pub(super) fn project(source: &str) -> Option<Value> {
    let program = semaprax::parse(source, "editor.spx").ok()?;
    // HIR verifies source semantics, but selected Rust imports additionally
    // require an authenticated index, unavailable to standalone buffers.
    if program
        .interfaces
        .iter()
        .flat_map(|i| &i.imports)
        .any(|i| i.index_selected)
        || !program.module_uses.is_empty()
        || !program.agents.is_empty()
        || !program.implementations.is_empty()
        || !program.session_protocols.is_empty()
    {
        return None;
    }
    semaprax::hir::resolve(&program).ok()?;
    let tokens = semaprax::lexer::lex(source, "editor.spx").ok()?;
    let mut b = Builder {
        source,
        tokens: &tokens,
        ids: BTreeSet::new(),
        count: 0,
    };
    let mut declarations = Vec::new();
    for f in &program.functions {
        declarations.push(b.function(f, "function")?);
    }
    for ty in &program.types {
        let mut children = Vec::new();
        let kind = match &ty.kind {
            TypeDeclarationKind::Resource { lifecycles } => {
                for lifecycle in lifecycles {
                    let id = lifecycle.stable_id.as_ref()?;
                    if id.is_empty() || id.len() > 256 || !b.ids.insert(id.clone()) {
                        return None;
                    }
                }
                "resource"
            }
            TypeDeclarationKind::Record { fields } => {
                for field in fields {
                    children.push(b.field(field)?);
                }
                "record"
            }
            TypeDeclarationKind::Variant { cases } => {
                for case in cases {
                    let mut fields = Vec::new();
                    for field in &case.fields {
                        fields.push(b.field(field)?);
                    }
                    children.push(b.node(
                        &case.stable_id,
                        case.explicit_id,
                        &case.name,
                        "case",
                        (case.span, case.name_span),
                        fields,
                    )?);
                }
                "variant"
            }
            TypeDeclarationKind::Class { fields, methods } => {
                for field in fields {
                    children.push(b.field(field)?);
                }
                for method in methods {
                    children.push(b.function(method, "method")?);
                }
                "class"
            }
        };
        declarations.push(b.node(
            &ty.stable_id,
            ty.explicit_id,
            &ty.name,
            kind,
            (ty.span, ty.name_span),
            children,
        )?);
    }
    for interface in &program.interfaces {
        let mut children = Vec::new();
        for import in &interface.imports {
            children.push(b.node(
                &import.stable_id,
                import.explicit_id,
                &import.name,
                "import",
                (import.span, import.name_span),
                vec![],
            )?);
        }
        declarations.push(b.node(
            &interface.stable_id,
            interface.explicit_id,
            &interface.name,
            "interface",
            (interface.span, interface.name_span),
            children,
        )?);
    }
    for protocol in &program.protocols {
        let mut children = Vec::new();
        for method in &protocol.methods {
            children.push(b.node(
                &method.stable_id,
                method.explicit_id,
                &method.name,
                "requirement",
                (method.span, method.name_span),
                vec![],
            )?);
        }
        declarations.push(b.node(
            &protocol.stable_id,
            protocol.explicit_id,
            &protocol.name,
            "protocol",
            (protocol.span, protocol.name_span),
            children,
        )?);
    }
    declarations.sort_by_key(|v| v["start"].as_u64().unwrap_or(u64::MAX));
    if declarations
        .windows(2)
        .any(|p| p[0]["end"].as_u64() > p[1]["start"].as_u64())
    {
        return None;
    }
    Some(json!({"schema":"semaprax.outline.v1","declarations":declarations}))
}
