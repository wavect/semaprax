//! The Kernel-0 receipt that `semaprax build --target wasm --certify` writes.
//!
//! A receipt is a claim, not a proof. It carries what
//! `proofs/kernel-stack/codec/certificate.py` needs besides the module: the
//! source as `semaprax fmt` prints it and its graph. That verifier trusts neither.
//! Lean checks that the certified functions read from the graph render to their text
//! in the source and compile to exactly their bytes in the module.
use crate::ast::Program;
use crate::diagnostic::{quote_json, Diagnostic};
use crate::digest_hex::encode_prefixed_bytes;
use crate::hir::{self, ResolvedProgram};
use crate::kernel_zero;
use sha2::{Digest, Sha256};
use std::path::Path;
use wasmparser::{Parser, Payload};

pub const SCHEMA: &str = "semaprax.wasm-kernel-receipt.v1";
/// The file name of the receipt beside `app.wasm`.
pub const FILE_NAME: &str = "app.wasm.receipt.json";
/// The export of `main` in a module without `--export`.
const ENTRY: &str = "semaprax_main";
/// The name of a selected export before the hexadecimal digits of its identity.
const SCALAR_EXPORT: &str = "spx_scalar_";
/// Six operations and the report of a false clause, and two more for prints.
const HOST_IMPORTS: [u32; 2] = [7, 9];

/// The receipt for `module`, the Wasm file that `source` was built to.
pub fn render(source: &str, path: &Path, module: &[u8]) -> Result<String, Vec<Diagnostic>> {
    // The verifier can compare this text with the file of the author, and the
    // proofs read the spellings that `fmt` prints. The graph is that of this text.
    let source = crate::formatted(source, path)
        .or_else(|_| crate::parse_canonical(source, path).map(|(_, text)| text))
        .map_err(|error| vec![error])?;
    let program = &crate::parse(&source, path).map_err(|error| vec![error])?;
    let resolved = hir::resolve(program)?;
    let graph = crate::graph::to_json(program)?;
    let layout = Layout::read(module).map_err(|error| {
        vec![Diagnostic::io(
            "SPX-W100",
            format!("cannot read the exports of the built module: {error}"),
        )]
    })?;
    let rows: Vec<_> = layout
        .exports
        .iter()
        .map(|name| {
            let reason = match layout.outside {
                Some(reason) => Some(reason.to_owned()),
                None => outside(program, &resolved, name),
            };
            let name = quote_json(name);
            match reason {
                Some(reason) => format!(
                    "{{\"name\":{name},\"status\":\"uncertified\",\"reason\":{}}}",
                    quote_json(&reason)
                ),
                None => format!("{{\"name\":{name},\"status\":\"claimed\"}}"),
            }
        })
        .collect();
    Ok(format!(
        "{{\"schema\":\"{SCHEMA}\",\"module\":{{\"sha256\":\"{:x}\",\"bytes\":{}}},\"exports\":[{}],\"source\":{},\"graph\":{}}}\n",
        crate::digest_hex::LowerHex(Sha256::digest(module)),
        module.len(),
        rows.join(","),
        quote_json(&source),
        graph.trim_end(),
    ))
}

/// The exports of the built module, and why no proof covers its layout. The proofs
/// need a module whose functions share nothing but the call depth, one global.
struct Layout {
    exports: Vec<String>,
    outside: Option<&'static str>,
}

impl Layout {
    fn read(module: &[u8]) -> Result<Self, wasmparser::BinaryReaderError> {
        let mut layout = Layout {
            exports: Vec::new(),
            outside: None,
        };
        for payload in Parser::new(0).parse_all(module) {
            match payload? {
                Payload::ExportSection(section) => {
                    for export in section {
                        layout.exports.push(export?.name.to_owned());
                    }
                }
                Payload::MemorySection(_)
                | Payload::TableSection(_)
                | Payload::ElementSection(_)
                | Payload::DataSection(_)
                | Payload::DataCountSection { .. }
                | Payload::StartSection { .. }
                | Payload::CustomSection(_) => {
                    layout
                        .outside
                        .get_or_insert("the module has a memory, a table or a start function");
                }
                Payload::ImportSection(section) if !HOST_IMPORTS.contains(&section.count()) => {
                    layout.outside.get_or_insert("the module has other imports");
                }
                Payload::GlobalSection(section) if section.count() != 1 => {
                    layout.outside.get_or_insert("the module has other globals");
                }
                _ => {}
            }
        }
        Ok(layout)
    }
}

/// The first reason why the export `name` is outside the profile. Only the function
/// behind it and those that it can call count.
fn outside(program: &Program, resolved: &ResolvedProgram, name: &str) -> Option<String> {
    let function = resolved.functions.iter().find(|function| {
        if name == ENTRY {
            function.name == "main"
        } else {
            encode_prefixed_bytes(SCALAR_EXPORT, function.id.as_str().as_bytes()) == name
        }
    });
    let Some(function) = function else {
        return Some("the export is no function of the source".into());
    };
    // These can add functions to the module that the source does not list as such.
    if !(program.module_uses.is_empty()
        && program.interfaces.is_empty()
        && program.protocols.is_empty()
        && program.implementations.is_empty()
        && program.session_protocols.is_empty()
        && program.agents.is_empty()
        && resolved.function_templates.is_empty())
    {
        return Some("the module has declarations other than functions and types".into());
    }
    let (cause, reason) = kernel_zero::refusal(resolved, &function.id)?;
    Some(format!("`{}` {reason}", cause.as_str()))
}
