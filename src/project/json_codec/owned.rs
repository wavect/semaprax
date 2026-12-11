//! Owned request materialization over the independently checked identifier policy.
//! No generated declaration is privileged at source, HIR, profile or backend gates.
use super::request_shape::RequestText;
use super::template::literal;
use super::validated_fields as fields;
pub(super) mod encode;
pub(super) mod materialization;
#[cfg(test)]
mod tests;

use crate::ast::{FieldDeclaration, Program, Type, TypeDeclaration};
use crate::diagnostic::Diagnostic;
use std::fmt::Write as _;

pub(super) fn source(
    program: &Program,
    root: &TypeDeclaration,
    stream: bool,
) -> Result<String, Vec<Diagnostic>> {
    // This closed selector inherits the exact existing wire policy and its
    // schema-derived normalized storage bound; no benchmark-name exception.
    let (mut out, shape) = super::views::render_request(program, root, stream)?;
    materialization::write_source(&mut out, root, shape, RequestText::Identifiers);
    out.push_str(&encode::source(root, shape.record, shape.text));
    Ok(out)
}

fn write_identifier(out: &mut String, row: &TypeDeclaration) {
    let row_id = &row.stable_id;
    let row_name = &row.name;
    // Revalidate even the private materializer: plain offsets never become
    // authenticated views merely by passing through a generated helper.
    writeln!(
        out,
        "@id(\"{row_id}.json.owned-identifier\")
fn json_{row_name}_owned_identifier(input:borrow Slice<u8>,start:usize,end:usize)->string {{
if !json_{row_name}_identifier_valid(input,start,end) {{\"\"}} else {{
let mut unescaped=true;let mut raw_at=start+1usize;
while unescaped && raw_at<end-1usize {{
unescaped=match byte_get(input,raw_at){{Option::Some{{value}}=>value!=92u8,Option::None{{}}=>false,}};
raw_at=raw_at+1usize;unescaped && raw_at<end-1usize
}}
if unescaped{{string_from_utf8(byte_range(input,start+1usize,end-1usize))}}else{{
let mut text=\"\";let mut cursor=start+1usize;
while cursor<end-1usize {{
let byte=u8_from_i64(jv_emit_at(input,cursor,0usize));
text=string_concat(text,string_from_char(char_from_u8(byte)));
cursor=jv_token_end(input,cursor);cursor<end-1usize
}}
text
}}
}}
}}"
    )
    .unwrap();
}
