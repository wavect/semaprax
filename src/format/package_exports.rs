//! Canonical text of the module policy: `permit` and the package exports.
use super::{write_escaped, write_joined};
use crate::ast::package_exports::{PackageExports, VERSION};

pub(super) fn write_policy(
    output: &mut impl std::fmt::Write,
    permits: &[String],
    exports: Option<&PackageExports>,
) {
    if !permits.is_empty() {
        write!(output, "\npermit {{ ").unwrap();
        write_joined(output, permits, ", ");
        writeln!(output, " }}").unwrap();
    }
    let Some(exports) = exports else {
        return;
    };
    writeln!(output, "\nexport {VERSION} {{").unwrap();
    for (kind, list) in [
        ("function", &exports.functions),
        ("type", &exports.types),
        ("protocol", &exports.protocols),
    ] {
        for id in list {
            write!(output, "    {kind} \"").unwrap();
            write_escaped(output, id);
            writeln!(output, "\";").unwrap();
        }
    }
    if exports.effects.is_empty() {
        writeln!(output, "    effects {{}}").unwrap();
    } else {
        write!(output, "    effects {{ ").unwrap();
        write_joined(output, &exports.effects, ", ");
        writeln!(output, " }}").unwrap();
    }
    writeln!(output, "}}").unwrap();
}
