use super::Export;
use std::fmt::Write;

const STATUS: &str = r#"
static SpxOutcome spx_mobile_failure(const struct spx_context *ctx, spx_status_token token) {
    const struct spx_normalized_status *s = spx_status_resolve(ctx, token);
    if (!s || !s->domain_id || !s->code) return (SpxOutcome){0, 5, 1};
    uint32_t domain;
    if (!strcmp(s->domain_id, "semaprax.contract.v1")) domain = 1;
    else if (!strcmp(s->domain_id, "semaprax.arithmetic.v1")) domain = 2;
    else if (!strcmp(s->domain_id, "semaprax.convert.v1")) domain = 3;
    else if (!strcmp(s->domain_id, "semaprax.runtime.v1")) domain = 4;
    else return (SpxOutcome){0, 5, 2};
    return (SpxOutcome){0, domain, s->code};
}
"#;

pub(super) fn render(exports: &[Export], unit: &str) -> (String, String) {
    let mut header = String::from("#pragma once\n#include <stdint.h>\n#include <stdbool.h>\ntypedef struct { int64_t value; uint32_t domain; uint32_t code; } SpxOutcome;\n");
    let mut c = format!("#include \"semaprax.h\"\n#define SPX_NO_ENTRY_WRAPPER\n{unit}\n{STATUS}");
    let ty = |boolean| if boolean { "bool" } else { "int64_t" };
    for export in exports {
        let mut params = Vec::new();
        let mut args = String::new();
        for (i, &boolean) in export.params.iter().enumerate() {
            params.push(format!("{} p{i}", ty(boolean)));
            write!(args, ", p{i}").unwrap();
        }
        if params.is_empty() {
            params.push("void".into());
        }
        let signature = format!("SpxOutcome {}({})", export.symbol, params.join(", "));
        writeln!(header, "{signature};").unwrap();
        // Native monomorphic symbols encode persistent ID bytes, never the display name.
        let mut callee = String::from("spx_decl_");
        for byte in export.id.bytes() {
            write!(callee, "{byte:02x}").unwrap();
        }
        let result = ty(export.boolean);
        writeln!(
            c,
            r#"
{signature} {{
    struct spx_status_entry entries[1];
    struct spx_context ctx = {{0}};
    if (!spx_context_init(&ctx, 1, entries, 1, NULL, NULL, NULL))
        return (SpxOutcome){{0, 5, 3}};
    {result} value;
    spx_status_token status = {callee}(&ctx{args}, &value);
    if (status != SPX_STATUS_SUCCESS) return spx_mobile_failure(&ctx, status);
    return (SpxOutcome){{value, 0, 0}};
}}"#
        )
        .unwrap();
    }
    (header, c)
}
