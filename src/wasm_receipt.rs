//! The Kernel-0 receipt that `semaprax build --target wasm --certify` writes.
//!
//! A receipt is a claim, not a proof. It carries what
//! `proofs/kernel-stack/codec/certificate.py` needs besides the module: the
//! canonical source and its graph. That verifier trusts neither. Lean checks
//! that the functions read from the graph render to the source and compile to
//! exactly the bytes of the module.
use crate::ast::Program;
use crate::diagnostic::{quote_json, Diagnostic};
use crate::hir::{self, ResolvedProgram};
use crate::kernel_zero;
use sha2::{Digest, Sha256};
use wasmparser::{Parser, Payload};

pub const SCHEMA: &str = "semaprax.wasm-kernel-receipt.v1";
/// The file name of the receipt beside `app.wasm`.
pub const FILE_NAME: &str = "app.wasm.receipt.json";
/// The one export of a module in the profile.
const ENTRY: &str = "semaprax_main";

/// The receipt for `module`, the Wasm file that `program` was built to.
pub fn render(program: &Program, module: &[u8]) -> Result<String, Vec<Diagnostic>> {
    let resolved = hir::resolve(program)?;
    let graph = crate::graph::to_json(program)?;
    let names = exports(module).map_err(|error| {
        vec![Diagnostic::io(
            "SPX-W100",
            format!("cannot read the exports of the built module: {error}"),
        )]
    })?;
    let outside = outside(program, &resolved);
    let rows: Vec<_> = names
        .iter()
        .map(|name| {
            let reason = if name != ENTRY {
                Some("only the entry of a module without other exports is in the profile".into())
            } else if names.len() != 1 {
                Some("the module has other exports".into())
            } else {
                outside.clone()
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
        quote_json(&crate::format::canonical(program)),
        graph.trim_end(),
    ))
}

fn exports(module: &[u8]) -> Result<Vec<String>, wasmparser::BinaryReaderError> {
    let mut names = Vec::new();
    for payload in Parser::new(0).parse_all(module) {
        if let Payload::ExportSection(section) = payload? {
            for export in section {
                names.push(export?.name.to_owned());
            }
        }
    }
    Ok(names)
}

/// The first reason why the whole module is outside the profile. The proof
/// covers complete files, so one such function leaves no export certified.
fn outside(program: &Program, resolved: &ResolvedProgram) -> Option<String> {
    if !(program.module_uses.is_empty()
        && program.permits.is_empty()
        && program.types.is_empty()
        && program.interfaces.is_empty()
        && program.protocols.is_empty()
        && program.implementations.is_empty()
        && program.session_protocols.is_empty()
        && program.agents.is_empty())
    {
        return Some("the module has declarations other than functions".into());
    }
    resolved.functions.iter().find_map(|function| {
        let reason = kernel_zero::refusal(resolved, &function.id)?;
        Some(format!("`{}` {reason}", function.id.as_str()))
    })
}
