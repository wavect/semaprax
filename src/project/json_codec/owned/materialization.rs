//! Shared owner transfer from already validated request spans and row views.

use super::super::request_shape::{RequestShape, RequestText};
use super::super::validated_fields as fields;
use crate::ast::{Type, TypeDeclaration};
use std::fmt::Write as _;

pub(in super::super) fn write_source(
    out: &mut String,
    root: &TypeDeclaration,
    shape: RequestShape<'_>,
    policy: RequestText,
) {
    let (namespace, result, text_decoder, materialize, decode) = match policy {
        RequestText::Identifiers => (
            "",
            "JsonOwnedDecode",
            "owned_identifier",
            "owned_materialize",
            "owned_decode",
        ),
        RequestText::Utf8 => (
            "utf8.",
            "JsonUtf8OwnedDecode",
            "utf8_text",
            "utf8_materialize",
            "utf8_owned_decode",
        ),
    };
    let row = shape.record;
    let name = &root.name;
    let id = &root.stable_id;
    let row_name = &row.name;
    let row_id = &row.stable_id;
    let first = &shape.strings.name;
    let second = &shape.rows.name;
    writeln!(
        out,
        "@id(\"{id}.json.{namespace}owned-result\") variant {name}{result} {{
@id(\"{id}.json.{namespace}owned-ready\") Decoded {{
@id(\"{id}.json.{namespace}owned-first\") {first}:Vec<string>,
@id(\"{id}.json.{namespace}owned-second\") {second}:Vec<{row_name}>,
}},
@id(\"{id}.json.{namespace}owned-error\") Error {{
@id(\"{id}.json.{namespace}owned-code\") code:i64,
@id(\"{id}.json.{namespace}owned-offset\") offset:usize,
@id(\"{id}.json.{namespace}owned-field\") field:i64,
}},
}}"
    )
    .unwrap();
    if matches!(policy, RequestText::Identifiers) {
        super::write_identifier(out, row);
    }
    writeln!(
        out,
        "@id(\"{row_id}.json.{namespace}owned-materialize\")
fn json_{row_name}_{materialize}(input:borrow Slice<u8>,value:{row_name}JsonView)->{row_name} {{
{row_name} {{"
    )
    .unwrap();
    for field in fields(row) {
        if field.ty == Type::String {
            writeln!(
                out,
                "{}:json_{row_name}_{text_decoder}(input,value.{}_start,value.{}_end),",
                field.name, field.name, field.name
            )
            .unwrap();
        } else {
            writeln!(out, "{}:value.{},", field.name, field.name).unwrap();
        }
    }
    writeln!(out, "}}
}}
@id(\"{id}.json.{namespace}owned.decode\")
fn json_{name}_{decode}(input:borrow Slice<u8>)->{name}{result} {{
let parsed=json_{name}_request_decode(input);
match own parsed {{
{name}JsonRequestDecode::Error{{code,offset,field}}=>{name}{result}::Error{{code:code,offset:offset,field:field}},
{name}JsonRequestDecode::Decoded{{servers:spans,patients:views}}=>{{
let mut words=vec_with_capacity<string>(vec_len<{name}JsonIdentifierSpan>(spans));
let mut rows=vec_with_capacity<{row_name}>(vec_len<{row_name}JsonView>(views));
let mut index=0usize;
while index<vec_len<{name}JsonIdentifierSpan>(spans) {{
let span=vec_get<{name}JsonIdentifierSpan>(spans,index);
let word=json_{row_name}_{text_decoder}(input,span.start,span.end);
words=vec_push<string>(words,word);
index=index+1usize;index<vec_len<{name}JsonIdentifierSpan>(spans)
}}
let mut at=0usize;
while at<vec_len<{row_name}JsonView>(views) {{
let view=vec_get<{row_name}JsonView>(views,at);
let row=json_{row_name}_{materialize}(input,view);
rows=vec_push<{row_name}>(rows,row);
at=at+1usize;at<vec_len<{row_name}JsonView>(views)
}}
{name}{result}::Decoded{{{first}:words,{second}:rows}}
}},
}}
}}").unwrap();
}
