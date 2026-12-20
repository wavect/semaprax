//! Fresh standalone modules only. Drafts have no authority over existing IDs.
use semaprax::ast::Program;
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub(super) const MAX_INPUT: u64 = 64 * 1024;
const MAX_OUTPUT: usize = 1024 * 1024;

fn word(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && !name.as_bytes()[0].is_ascii_digit()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn path(name: &str) -> bool {
    name.split('.').take(5).count() <= 4 && name.split('.').all(word)
}

// Exclude comments and quoted literals before counting delimiters. This is
// just a resource limit. The real parser owns declaration and body boundaries.
fn bounded(body: &str) -> bool {
    if ["//", "/*", "*/"]
        .iter()
        .any(|marker| body.contains(marker))
    {
        return false;
    }
    let mut depth = 0u32;
    for byte in body.bytes() {
        match byte {
            b'{' | b'(' | b'[' if depth < 64 => depth += 1,
            b'}' | b')' | b']' if depth > 0 => depth -= 1,
            b'{' | b'(' | b'[' | b'}' | b')' | b']' | b'@' | b'"' | b'\'' => return false,
            b' '..=b'~' | b'\n' => {}
            _ => return false,
        }
    }
    depth == 0
}

fn standalone(program: &Program, module: &str) -> bool {
    program.module == module
        && program.module_uses.is_empty()
        && program.permits.is_empty()
        && program.types.is_empty()
        && program.interfaces.is_empty()
        && program.protocols.is_empty()
        && program.implementations.is_empty()
        && program.session_protocols.is_empty()
        && program.agents.is_empty()
        && (1..=64).contains(&program.functions.len())
        && program.functions.iter().all(|f| {
            f.type_parameters.is_empty()
                && f.effects.is_empty()
                && f.follows.is_none()
                && f.yields.is_none()
        })
}

pub(super) fn canonical(input: &str, budget: usize) -> Option<String> {
    let (header, body) = input.split_once('\n')?;
    let (module, prefix) = header.split_once(' ')?;
    if !path(module) || !path(prefix) || prefix.split('.').next()? == "core" || !bounded(body) {
        return None;
    }
    let raw = format!("module {module};\n{body}");
    let parsed = semaprax::parse(&raw, super::LABEL).ok()?;
    if !standalone(&parsed, module) {
        return None;
    }
    let mut names = BTreeSet::new();
    let mut expanded = String::new();
    let mut from = 0;
    for function in &parsed.functions {
        let start = function.span.start;
        if function.explicit_id
            || !word(&function.name)
            || !names.insert(&function.name)
            || !raw.get(..start)?.ends_with('\n')
            || !raw.get(start..)?.starts_with("fn ")
        {
            return None;
        }
        expanded.push_str(raw.get(from..start)?);
        writeln!(expanded, "@id(\"{prefix}.{}\")", function.name).ok()?;
        from = start;
    }
    expanded.push_str(raw.get(from..)?);
    let checked = semaprax::check(&expanded, super::LABEL).ok()?;
    let text = semaprax::format::canonical(&checked);
    if text.len() > budget.min(MAX_OUTPUT) {
        return None;
    }
    // Recheck the exact bytes that will leave the process. A change to the
    // formatter must never drop an ID, insert a declaration or alter its owner.
    let output = semaprax::check(&text, super::LABEL).ok()?;
    if !standalone(&output, module)
        || output.functions.len() != parsed.functions.len()
        || !output
            .functions
            .iter()
            .zip(&parsed.functions)
            .all(|(f, original)| {
                f.explicit_id
                    && f.name == original.name
                    && f.stable_id == format!("{prefix}.{}", f.name)
            })
        || semaprax::format::canonical(&output) != text
    {
        return None;
    }
    Some(text)
}
