use semaprax::hir::ResolvedType;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

#[path = "native_names.rs"]
mod names;
pub(crate) use names::declaration;
use names::named;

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
