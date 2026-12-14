use std::fmt::Write as _;

use sha2::{Digest as _, Sha256};

use crate::hir::{DeclarationId, ResolvedType};

pub(in crate::codegen) fn c_record_symbol(ty: &ResolvedType) -> String {
    nominal_symbol(
        ty,
        "record",
        "spx_record_",
        b"semaprax.native-record-instance.v1\0",
    )
}

pub(in crate::codegen) fn c_variant_symbol(ty: &ResolvedType) -> String {
    nominal_symbol(
        ty,
        "variant",
        "spx_variant_",
        b"semaprax.native-variant-instance.v1\0",
    )
}

fn nominal_symbol(ty: &ResolvedType, kind: &str, prefix: &str, domain: &[u8]) -> String {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        unreachable!("{kind} C symbols require nominal types");
    };
    let mut symbol = stable_c_symbol(prefix, declaration.as_str());
    if !arguments.is_empty() {
        let mut digest = Sha256::new();
        digest.update(domain);
        digest.update(ty.identity_key().as_bytes());
        symbol.push_str("_inst_");
        for byte in digest.finalize() {
            write!(symbol, "{byte:02x}").expect("writing to a string cannot fail");
        }
    }
    symbol
}

pub(in crate::codegen) fn c_case_symbol(id: &DeclarationId) -> String {
    stable_c_symbol("spx_case_", id.as_str())
}

pub(in crate::codegen) fn c_field_symbol(id: &DeclarationId) -> String {
    field_symbol_from_text(id.as_str())
}

pub(super) fn field_symbol_from_text(id: &str) -> String {
    stable_c_symbol("spx_field_", id)
}

fn stable_c_symbol(prefix: &str, id: &str) -> String {
    let mut symbol = crate::bounded_output::CappedString::new();
    symbol.push_str(prefix);
    for byte in id.bytes() {
        write!(symbol, "{byte:02x}").expect("writing to a string cannot fail");
    }
    symbol.into_string()
}
