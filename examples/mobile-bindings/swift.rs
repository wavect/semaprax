use super::Export;
use std::fmt::Write;

pub(super) fn render(exports: &[Export]) -> String {
    let mut out = String::from(
        "public struct SemapraxFailure: Error {\n    public let domain: UInt32\n    public let code: UInt32\n}\n\npublic enum Semaprax {\n",
    );
    for export in exports {
        let params = export
            .params
            .iter()
            .enumerate()
            .map(|(i, boolean)| format!("_ p{i}: {}", if *boolean { "Bool" } else { "Int64" }))
            .collect::<Vec<_>>()
            .join(", ");
        let args = (0..export.params.len())
            .map(|i| format!("p{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let ty = if export.boolean { "Bool" } else { "Int64" };
        let value = if export.boolean {
            "outcome.value != 0"
        } else {
            "outcome.value"
        };
        writeln!(
            out,
            "    public static func `{}`({params}) throws -> {ty} {{",
            export.name
        )
        .unwrap();
        writeln!(out, "        let outcome = {}({args})", export.symbol).unwrap();
        out.push_str("        guard outcome.domain == 0 && outcome.code == 0 else {\n            throw SemapraxFailure(domain: outcome.domain, code: outcome.code)\n        }\n");
        writeln!(out, "        return {value}\n    }}").unwrap();
    }
    out.push_str("}\n");
    out
}
