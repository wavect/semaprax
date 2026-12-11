//! Explicit bounded UTF-8 owned request policy; no identifier domain or authority.
use super::template::{key_array, literal};
use super::validated_fields as fields;
mod encode;
mod request;
#[cfg(test)]
mod tests;
mod text;

/// Reuse only validated owned-string encoding, with a distinct helper namespace.
pub(super) fn response_text(record: &TypeDeclaration, bound: usize) -> String {
    text::response_source(record, bound)
}

/// Reuse checked scalar pull/materialization with an independent nested namespace.
pub(super) fn nested_decode_text(root: &TypeDeclaration, bound: usize) -> String {
    text::nested_decode_source(root, bound)
}

use crate::ast::{FieldDeclaration, Program, Type, TypeDeclaration};
use crate::diagnostic::Diagnostic;
use std::fmt::Write as _;

pub(super) fn stream_source(
    program: &Program,
    root: &TypeDeclaration,
    max_string_bytes: usize,
) -> Result<String, Vec<Diagnostic>> {
    // The unchanged normalizer selects raw grammar faults; the decoder selects
    // schema faults in the normalized immutable bytes supplied by its caller.
    let normalization = super::views::stream_normalizer_source(program, root)?;
    let mut result = source(program, root, max_string_bytes)?;
    result.push_str(&normalization);
    Ok(result)
}

pub(super) fn source(
    program: &Program,
    root: &TypeDeclaration,
    max_string_bytes: usize,
) -> Result<String, Vec<Diagnostic>> {
    // This successor uses plain bounded UTF-8 Strings, not identifier domains.
    // The schema-derived worst-case escaped storage bound stays fixed;
    // no name grants authority or inherits an application identifier domain.
    if !(1..=64).contains(&max_string_bytes) {
        return Err(super::refusal(
            "UTF-8 owned request requires max_string_bytes in 1..=64",
        ));
    }
    use super::request_shape::{RequestShape, RequestText};
    let shape = RequestShape::validate(program, root, RequestText::Utf8)?;
    let mut out = request::source(program, root, max_string_bytes, shape)?;
    super::owned::materialization::write_source(&mut out, root, shape, RequestText::Utf8);
    out.push_str(&encode::source(root, shape.record, shape.text));
    Ok(out)
}

pub(super) fn nested_response_text_version(
    root: &TypeDeclaration,
    bound: usize,
    family: &str,
    namespace: &str,
) -> String {
    text::nested_response_source_version(root, bound, family, namespace)
}
