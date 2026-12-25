//! `stdin_text()`, `arg_i64(index)`, `file_read_text_or(path, fallback)` and
//! `file_read_text_result(path)`, provided functions of `split` for
//! command-line programs (`docs/TEXT-TOOLKIT-V1.md`, command-line programs;
//! #3036).
//!
//! Every program that reads standard input wrote the same two lines, and
//! every program with a number among its arguments the same three. The
//! functions are those lines. They grant nothing: each declares the effect
//! of the operation it calls, so the file still writes `permit` and the
//! caller `uses`, and `SPX-E101` and `SPX-E102` name the exact line where one
//! is missing.

use super::split::Function;

/// All of standard input as text. Input that is not UTF-8 fails the run as
/// `string_from_utf8` does.
const STDIN_TEXT_SOURCE: &str = r#"
@id("MODULE.stdin_text")
fn stdin_text() -> string
    uses { process.stdin.read }
{
    let input = stdin_read();
    string_from_utf8(bytes_as_slice(input))
}
"#;

/// The argument at `index` as a number: `None` where there is no such
/// argument or it is not an optional `-` and digits, as `string_to_i64` reads.
const ARG_I64_SOURCE: &str = r#"
@id("MODULE.arg_i64")
fn arg_i64(index: usize) -> Option<i64>
    uses { process.args.read }
{
    let text = if index < args_len() { string_from_str(arg_utf8(index)) } else { "" };
    string_to_i64(text)
}
"#;

/// The text of the file, or `fallback` where `file_status` says the read
/// would fail. The check and the read are two operations: a file that goes
/// away or grows between them, and one that is not UTF-8, still ends the run.
const FILE_READ_TEXT_OR_SOURCE: &str = r#"
@id("MODULE.file_read_text_or")
fn file_read_text_or(path: borrow str, fallback: borrow str) -> string
    uses { fs.read }
{
    if file_status(path) == 0 { file_read_text(path) } else { string_from_str(fallback) }
}
"#;

/// The text of the file, or the `semaprax.filesystem.v1` code `file_status`
/// answered. The same two operations, with the same gap between them.
const FILE_READ_TEXT_RESULT_SOURCE: &str = r#"
@id("MODULE.file_read_text_result")
fn file_read_text_result(path: borrow str) -> Result<string, i64>
    uses { fs.read }
{
    let status = file_status(path);
    if status == 0 { Ok(file_read_text(path)) } else { Err(status) }
}
"#;

/// Name, the method that `method_calls` reads for it or `""`, and source.
pub(super) const FUNCTIONS: [Function; 4] = [
    ("stdin_text", "", STDIN_TEXT_SOURCE),
    ("arg_i64", "", ARG_I64_SOURCE),
    ("file_read_text_or", "", FILE_READ_TEXT_OR_SOURCE),
    ("file_read_text_result", "", FILE_READ_TEXT_RESULT_SOURCE),
];
