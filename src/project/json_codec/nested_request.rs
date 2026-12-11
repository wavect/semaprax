//! Finite checked nested request derivation; all output is ordinary source.
use super::template::{key_array, type_name};
pub(super) mod descriptor;
mod emit;
mod materialize;
mod stream;
#[cfg(test)]
mod tests;
mod validate;

use super::refusal;
use crate::ast::{FieldDeclaration, Program, Type, TypeDeclaration, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use std::fmt::Write as _;

pub(super) fn derive(
    program: &Program,
    root: &TypeDeclaration,
    max_string_bytes: usize,
    max_array_items: usize,
) -> Result<String, Vec<Diagnostic>> {
    let shape = descriptor::validate(program, root, max_string_bytes, max_array_items)?;
    Ok(render(program, &shape, max_string_bytes, max_array_items))
}

fn render(
    program: &Program,
    shape: &descriptor::Shape<'_>,
    max_string_bytes: usize,
    max_array_items: usize,
) -> String {
    let root = shape.root.declaration;
    let mut output = super::views::imports(program);
    output.push_str(&super::utf8::nested_decode_text(root, max_string_bytes));
    output.push_str(&emit::source(root, shape, max_array_items));
    output
}

/// One-call streaming adapter over a source-derived worst-spelling envelope.
pub(super) fn derive_stream(
    program: &Program,
    root: &TypeDeclaration,
    max_string_bytes: usize,
    max_array_items: usize,
) -> Result<String, Vec<Diagnostic>> {
    let shape = descriptor::validate(program, root, max_string_bytes, max_array_items)?;
    stream::validate_envelope(&shape.root, max_string_bytes, max_array_items)?;
    let normalization = super::views::stream_normalizer_source(program, root)?;
    let mut output = render(program, &shape, max_string_bytes, max_array_items);
    output.push_str(&normalization);
    output.push_str(&stream::wrapper(root));
    Ok(output)
}
