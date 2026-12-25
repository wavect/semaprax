//! The check of `let (a, b) = line.split(",");` as
//! `list_fits_names(count, names)`, a provided function of `split`
//! (`docs/TUPLES-V1.md`, names for a list).

use super::split::Function;

/// Fails unless a list has as many elements as names stand for it.
pub(in crate::parser) const FITS: &str = "list_fits_names";

const FITS_SOURCE: &str = r#"
@id("MODULE.list_fits_names")
fn list_fits_names(elements: usize, names: usize) -> i64
    requires elements == names
{
    0
}
"#;

pub(super) const FUNCTIONS: [Function; 1] = [(FITS, "", FITS_SOURCE)];
