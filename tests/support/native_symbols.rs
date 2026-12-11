use semaprax::hir::ResolvedType;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

// Derive the ABI names independently of the emitter so the C probes check its output.
fn named(prefix: &str, id: &str) -> String {
    let mut name = String::with_capacity(prefix.len() + id.len() * 2);
    name.push_str(prefix);
    for byte in id.bytes() {
        write!(name, "{byte:02x}").unwrap();
    }
    name
}

pub(crate) fn declaration(id: &str) -> String {
    named("spx_decl_", id)
}

pub(crate) fn variant(id: &str) -> String {
    named("spx_variant_", id)
}

pub(crate) fn variant_instance(ty: &ResolvedType) -> String {
    let ResolvedType::Nominal { declaration, .. } = ty else {
        panic!("native variant instance requires a nominal type")
    };
    let mut name = variant(declaration.as_str());
    let mut digest = Sha256::new();
    digest.update(b"semaprax.native-variant-instance.v1\0");
    digest.update(ty.identity_key().as_bytes());
    name.push_str("_inst_");
    for byte in digest.finalize() {
        write!(name, "{byte:02x}").unwrap();
    }
    name
}
