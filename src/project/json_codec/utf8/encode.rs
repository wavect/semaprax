//! Deterministic ordinary-source encoding of independently owned request values.
use super::super::owned::encode::RowText;
use super::*;

pub(super) fn source(
    root: &TypeDeclaration,
    row: &TypeDeclaration,
    string: &FieldDeclaration,
) -> String {
    let name = &root.name;
    let id = &root.stable_id;
    let row_name = &row.name;
    let mut out = String::new();
    RowText::Utf8.write_encoder(&mut out, row, string);
    let root_fields = fields(root);
    let punctuation = root_fields[0].name.len() + root_fields[1].name.len() + 13;
    writeln!(out, "@id(\"{id}.json.utf8.owned.encoded-len\")
fn json_{name}_utf8_owned_encoded_len(words:borrow Vec<string>,rows:borrow Vec<{row_name}>)->usize {{
let count=vec_len<string>(words);let row_count=vec_len<{row_name}>(rows);
let mut valid=count<=8usize && row_count<=256usize;
let mut total={punctuation}usize;let mut index=0usize;
while valid && index<count {{
let word=vec_clone_at<string>(words,index);let quoted=json_{row_name}_utf8_quoted_len(string_as_str(word));valid=quoted!=18446744073709551615usize;
let _ = if valid {{total=total+quoted+(if index>0usize{{1usize}}else{{0usize}});true}}else{{false}};
index=index+1usize;valid && index<count
}}
let mut at=0usize;
while valid && at<row_count {{
let row=vec_clone_at<{row_name}>(rows,at);let size=json_{row_name}_owned_row_len(row);
let comma=if at>0usize{{1usize}}else{{0usize}};
let _ = if !valid || size==18446744073709551615usize || total>131072usize-comma || size>131072usize-total-comma {{valid=false;false}}else{{total=total+size+comma;true}};
at=at+1usize;valid && at<row_count
}}
if valid{{total}}else{{18446744073709551615usize}}
}}
@id(\"{id}.json.utf8.owned.encode\")
fn json_{name}_utf8_owned_encode(words:borrow Vec<string>,rows:borrow Vec<{row_name}>,output_limit:usize)->{row_name}JsonViewEncode {{
let required=json_{name}_utf8_owned_encoded_len(words,rows);
if required==18446744073709551615usize || required>output_limit {{{row_name}JsonViewEncode::Refused{{required:required}}}}else{{
let mut text={};let mut index=0usize;
while index<vec_len<string>(words) {{
let _ = if index>0usize{{text=string_concat(text,\",\");true}}else{{true}};
let word=vec_clone_at<string>(words,index);
text=string_concat(text,json_{row_name}_utf8_quote(string_as_str(word)));
index=index+1usize;index<vec_len<string>(words)
}}
text=string_concat(text,{});let mut at=0usize;
while at<vec_len<{row_name}>(rows) {{
let _ = if at>0usize{{text=string_concat(text,\",\");true}}else{{true}};
let row=vec_clone_at<{row_name}>(rows,at);text=string_concat(text,json_{row_name}_owned_row_render(row));
at=at+1usize;at<vec_len<{row_name}>(rows)
}}
{row_name}JsonViewEncode::Encoded{{text:string_concat(text,\"]}}\")}}
}}
}}", literal(&format!("{{\"{}\":[", root_fields[0].name)),
        literal(&format!("],\"{}\":[", root_fields[1].name))).unwrap();
    out
}
