use std::fmt::Write as _;

// Derive the ABI names independently of the emitter so the C probes check its output.
pub(crate) fn named(prefix: &str, id: &str) -> String {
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
