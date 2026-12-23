//! Fix hints for the type-level habits a newcomer or coding agent brings from
//! other languages: a misspelled or foreign function name, a generic call or
//! generic variant without explicit type arguments, an unsuffixed integer
//! literal against a narrower operand, and an owned `string` handed to a byte
//! or host operation.
//!
//! These helpers retain the diagnostic code and span. For unknown types
//! with specific advice, the caller omits the generic resource suggestion.
//! The iterative verifier and test-only recursive oracle share the hints.

use crate::ast::program_source::ProgramSource;
use std::collections::HashMap;
use std::sync::OnceLock;

use super::diagnostics::error;
use super::type_table::TypeTable;
use crate::ast::{
    Expr, ExprKind, Function, Span, Type, TypeDeclarationKind, VariantCaseDeclaration,
};
use crate::diagnostic::Diagnostic;

mod foreign_functions;
pub(super) mod members;
pub(crate) use foreign_functions::path_help;
pub(super) mod method_table;
mod nested_vec;
pub(super) mod record_elements;
mod text_methods;

/// A single file of a multi-file project checked on its own. Both diagnostics
/// are correct and both leave an agent editing one project module without a
/// next step, so each names the project-level command.
pub(super) const PROJECT_IMPORTS_HELP: &str = "this module imports other modules, so check it \
                                              through the project that owns it: `semaprax check \
                                              <project-dir>` or its `semaprax.toml`";
/// `?` beside an owned text, and a value `string_format` does not take.
pub(super) const LIVE_OWNER_TRY_HELP: &str = "apply `?` before the owned value is created, take the text as `borrow str` parameters, or `match` each Result";
pub(super) const FORMAT_VALUE_HELP: &str =
    "convert the value to text first, as in `string_from_char(c)`, and pass that `string`";
pub(super) const LIBRARY_MODULE_HELP: &str = "a module without `fn main() -> i64` is a library \
                                             module: check it through the project that owns it with \
                                             `semaprax check <project-dir>`, or add `main` to run \
                                             this file alone";

/// Foreign output routines and the one admitted way to write bytes.
const PRINT_FAMILY: [&str; 8] = [
    "print",
    "println",
    "printf",
    "puts",
    "echo",
    "console_log",
    "log",
    "write",
];
const PRINT_HELP: &str =
    "print one line with `println(text);`, or exact bytes with `let view = string_as_str(text); \
                          let written = stdout_write(str_as_bytes(view));`, under `permit { \
                          process.stdout.write }` and `uses { process.stdout.write }`";
/// What the row of a `println` that did not normalize says. The name is
/// known; the argument is what the file does not spell as a text.
const PRINTLN_MESSAGE: &str = "`println` takes one `string` or `str` whose type this file spells";
/// `println(x)` that did not normalize: its argument is not visibly a text.
const PRINTLN_HELP: &str = "`println` prints one `string` or `str` whose type this file spells: \
                            `let text: string = …;` then `println(text);`; print a number with \
                            `println(string_from_i64(n));`";

/// Compiler-bundled standard-library functions are discoverable without a
/// checkout through `semaprax help library <name>`. Keep this lookup bound to the
/// same generated catalog rather than duplicating its growing function list.
/// Keep every owner so a collision can never turn into a spelling guess.
fn standard_functions() -> &'static HashMap<String, Vec<StandardFunction>> {
    static FUNCTIONS: OnceLock<HashMap<String, Vec<StandardFunction>>> = OnceLock::new();
    FUNCTIONS.get_or_init(|| {
        let catalog: serde_json::Value =
            serde_json::from_str(include_str!("../../std/catalog.json"))
                .expect("the checked-in standard-library catalog is valid JSON");
        let mut functions = HashMap::<String, Vec<StandardFunction>>::new();
        for module in catalog["modules"]
            .as_array()
            .expect("the standard-library catalog has modules")
        {
            let provider = module["module"]
                .as_str()
                .expect("a standard-library module has an identity");
            let dependency = module["dependency"]
                .as_str()
                .expect("a standard-library module has a dependency route");
            for declaration in module["declarations"]
                .as_array()
                .expect("a standard-library module has declarations")
            {
                if declaration["kind"].as_str() != Some("function") {
                    continue;
                }
                let function = declaration["name"]
                    .as_str()
                    .expect("a standard-library function has a name")
                    .to_owned();
                let entry = StandardFunction {
                    dependency: dependency.to_owned(),
                    profile: module["required_profile"]
                        .as_str()
                        .expect("a standard-library module has a profile")
                        .to_owned(),
                    provider: provider.to_owned(),
                    id: declaration["id"].as_str().unwrap_or_default().to_owned(),
                    signature: declaration["head"][0]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                };
                functions.entry(function).or_default().push(entry);
            }
        }
        for owners in functions.values_mut() {
            owners.sort_by(|a, b| (&a.provider, &a.id).cmp(&(&b.provider, &b.id)));
        }
        functions
    })
}

pub(crate) fn has_unique_library_function(name: &str) -> bool {
    standard_functions()
        .get(name)
        .is_some_and(|owners| owners.len() == 1)
}

/// One ASCII insertion, deletion or substitution. Prefix and suffix scans
/// avoid a quadratic distance calculation across the bundled catalog.
fn one_edit(a: &[u8], b: &[u8]) -> bool {
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (a, b) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if a.len() == b.len() {
        i < a.len() && a[i + 1..] == b[i + 1..]
    } else {
        a[i..] == b[i + 1..]
    }
}

fn nearby_library_help(name: &str) -> Option<String> {
    if !(5..=64).contains(&name.len()) || !name.is_ascii() {
        return None;
    }
    let mut near = standard_functions()
        .iter()
        .filter(|(candidate, _)| one_edit(name.as_bytes(), candidate.as_bytes()));
    let (candidate, owners) = near.next()?;
    // A competing spelling or multiple owners both preclude a unique repair.
    let [owner] = owners.as_slice() else {
        return None;
    };
    if near.next().is_some() {
        return None;
    }
    Some(format!(
        "did you mean `{candidate}` in `{}`? Check prerequisites with `semaprax help library {}`\n    library {}",
        owner.provider, owner.id, owner.signature
    ))
}

struct StandardFunction {
    dependency: String,
    profile: String,
    provider: String,
    id: String,
    signature: String,
}

/// `vec_get<string>`: the type argument is present; the operation is wrong.
pub(super) fn vector_element(
    program: &dyn ProgramSource,
    name: &str,
    op: crate::vec_ops::VecOp,
    type_arguments: &[Type],
    args: &[Expr],
    span: Span,
) -> Diagnostic {
    let values = match args.first().map(|arg| &arg.kind) {
        Some(ExprKind::Var(values)) => values.as_str(),
        _ => "values",
    };
    if let Some(diagnostic) = nested_vec::element(program, name, op, type_arguments, values, span) {
        return diagnostic;
    }
    if op != crate::vec_ops::VecOp::Get || type_arguments != [Type::String] {
        let refusal = error(
            program,
            "SPX-T281",
            format!("vector operation `{name}` requires one explicit admitted type argument"),
            span,
        );
        return with_optional_help(
            refusal,
            record_elements::help(program, type_arguments.first()),
        );
    }
    error(
        program,
        "SPX-T281",
        format!("vector operation `{name}` reads Copy elements only, not `string`"),
        span,
    )
    .with_help(format!(
        "read a `Vec<string>` element with `vec_str_at({values}, i)`, which takes no type \
         argument and returns a `str` view; for an owned copy write \
         `string_from_utf8(str_as_bytes(vec_str_at({values}, i)))`"
    ))
}

/// `for` over text or a vector that is not a plain traversal: name the
/// forms that are admitted.
pub(super) fn string_traversal(
    diagnostic: Diagnostic,
    actual: Option<&Type>,
    source: Option<&str>,
) -> Diagnostic {
    match actual {
        Some(Type::Named { name, arguments }) if name == "Vec" && arguments == &[Type::String] => {
            let values = source.unwrap_or("values");
            diagnostic.with_help(format!(
                "`for item in {values} {{ ... }}` reads `str` views of a name whose type the \
                 source spells, as in `let {values}: Vec<string> = ...;`; the indexed form is \
                 `for i in 0usize..vec_len<string>({values}) {{ let item = vec_str_at({values}, i); \
                 ... }}`, where `item` is a `str` view"
            ))
        }
        Some(Type::String | Type::Str) => diagnostic.with_help(
            "bind the text to a name first: `let text: string = ...; for ch in text { ... }` \
             visits its Unicode scalars",
        ),
        Some(Type::Named { name, arguments }) if name == "Vec" => {
            let values = source.unwrap_or("values");
            match arguments.as_slice() {
                [row] if crate::vec_ops::ast_copy_vec(row) => diagnostic.with_help(format!(
                    "`for` does not lend out rows; index them instead: \
                     `for row in 0usize..vec_len<{row}>({values}) {{ ... }}` with \
                     `vec_row_len<{row}>({values}, row)` and \
                     `vec_cell<{row}>({values}, row, column)`"
                )),
                // The parser lends rows only for a vector whose type the source spells.
                [Type::Named { arguments, .. }] if arguments.is_empty() => {
                    diagnostic.with_help(format!(
                        "visit records with `for borrow item in {values} {{ ... }}` and read \
                         their fields as `item.field`; a record with its own `@id` and at most \
                         two `string` or `Bytes` fields qualifies"
                    ))
                }
                _ => diagnostic,
            }
        }
        _ => diagnostic,
    }
}

/// Whether `name` is a spelling from another language that SPX-T203 already
/// explains, so no second rule about the call should be reported.
pub(super) fn is_foreign_function(name: &str) -> bool {
    foreign_function_help(name).is_some()
}

/// Foreign spellings of an operation the language provides under another name.
fn foreign_function_help(name: &str) -> Option<&'static str> {
    match name {
        "to_string" | "toString" | "str" | "itoa" | "string" | "String" => Some(
            "render an integer with the compiler-owned `string_from_i64(value)` or \
             `string_from_usize(value)`",
        ),
        "map_put" => Some(
            "use `map_set(map, key, value)`, which inserts or replaces and returns the map \
             (`map_add(map, key, delta)` adds to the value): declare the map with `let mut` and \
             write `counts = map_set(counts, key, value);`, \
             or `counts[key] = value;`",
        ),
        "assert" | "assert_eq" | "assertEqual" | "expect" | "panic" => Some(
            "a test function may use the statements `assert(condition);` and \
             `assert_eq(a, b);`, and a test returns `0` on success; elsewhere a checked condition is a \
             `requires` or `ensures` line, and there is no panic",
        ),
        _ => None,
    }
}

/// `unknown function` with the nearest declared or compiler-owned name when one
/// is unambiguous and close, or the output hint for print-family names.
pub(super) fn unknown_function(
    program: &dyn ProgramSource,
    name: &str,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
    span: Span,
) -> Diagnostic {
    let diagnostic = error(
        program,
        "SPX-T203",
        format!("unknown function `{name}`"),
        span,
    );
    if name == "println" {
        let mut diagnostic = diagnostic.with_help(PRINTLN_HELP);
        diagnostic.message = PRINTLN_MESSAGE.into();
        return diagnostic;
    }
    if let Some(help) = text_methods::spelling_help(name) {
        return diagnostic.with_help(help);
    }
    if PRINT_FAMILY.contains(&name) {
        return diagnostic.with_help(PRINT_HELP);
    }
    if let Some(help) = variant_shorthand_help(name).or_else(|| foreign_function_help(name)) {
        return diagnostic.with_help(help);
    }
    // An exact standard-library name outranks a near local spelling: `min`
    // is `std.core`'s, not a typo of `main`.
    // `string_replace_all` means the library function without the prefix.
    let library = ["string_", "str_"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .filter(|bare| standard_functions().contains_key(*bare))
        .unwrap_or(name);
    if let Some(owners) = standard_functions().get(library) {
        // `min` and `pow` have a form that needs no Project and no import.
        let local = foreign_functions::function(name)
            .map(|form| format!("; without the import, {form}"))
            .unwrap_or_default();
        let [function] = owners.as_slice() else {
            let choices = owners
                .iter()
                .take(4)
                .map(|owner| format!("`{}` in `{}`", owner.id, owner.provider))
                .collect::<Vec<_>>()
                .join(", ");
            return diagnostic.with_help(format!(
                "`{library}` has {} library matches including {choices}. Compare signatures with `semaprax help library {library}` before choosing an import{local}",
                owners.len()
            ));
        };
        let StandardFunction {
            dependency,
            profile,
            provider,
            id,
            signature,
        } = function;
        return diagnostic.with_help(format!(
            "`{signature}` is in `{provider}`: add `[dependencies] {dependency}` to \
             `semaprax.toml`, select the required `[package] profile = \"{profile}\"`, and import it directly after the `module` line: `use function \
             @id(\"{id}\") from {provider} as {library};`{local}"
        ));
    }
    if let Some(help) = method_table::function(name).or_else(|| foreign_functions::function(name)) {
        return diagnostic.with_help(help);
    }
    match nearest_function_name(name, functions) {
        Nearest::Unique(candidate) => {
            let declared = functions.get(&candidate).map(|function| function.payload());
            return diagnostic
                .with_help(crate::name_suggestions::function_help(&candidate, declared));
        }
        Nearest::Absent => {
            if let Some(help) = nearby_library_help(name) {
                return diagnostic.with_help(help);
            }
        }
        Nearest::Tied => {}
    }
    diagnostic.with_help(format!(
        "declare `{name}` in this module, or in a project import it directly after the \
             `module` line: `use function @id(\"stable.id\") from other.module as {name};`"
    ))
}

use crate::name_suggestions::Nearest;

fn nearest_function_name(
    name: &str,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
) -> Nearest {
    let mut candidates = functions
        .keys()
        .map(|key| (*key).to_owned())
        .collect::<Vec<_>>();
    candidates.extend(
        crate::string_ops::StringOp::ALL
            .iter()
            .map(|op| op.name().to_owned()),
    );
    candidates.extend(
        crate::string_ops::StringOp::BITWISE
            .iter()
            .chain(&crate::string_ops::StringOp::FLOAT_FUNCTIONS)
            .chain(&crate::string_ops::StringOp::INTEGER_FUNCTIONS)
            .map(|op| op.name().to_owned()),
    );
    candidates.extend(
        crate::byte_ops::ByteOp::ALL
            .iter()
            .map(|op| op.name().to_owned()),
    );
    candidates.extend(
        [
            crate::string_ops::I64_FROM_U8_NAME,
            crate::string_ops::U8_FROM_I64_NAME,
            crate::string_ops::CHAR_FROM_U8_NAME,
            crate::string_ops::CHAR_FROM_I64_NAME,
            crate::str_ops::LEN_BYTES_NAME,
            crate::str_ops::IS_EMPTY_NAME,
            crate::str_ops::STARTS_WITH_NAME,
            crate::str_ops::CONTAINS_NAME,
            crate::str_ops::BYTE_AT_NAME,
            crate::str_ops::CHAR_AT_NAME,
            crate::host_io_ops::STDOUT_WRITE_NAME,
            crate::clock_ops::NAME,
            crate::command_io_ops::ARGS_LEN_NAME,
            crate::command_io_ops::ARG_UTF8_NAME,
            crate::command_io_ops::STDIN_READ_NAME,
            crate::command_io_ops::STDERR_WRITE_NAME,
        ]
        .iter()
        .map(|candidate| (*candidate).to_owned()),
    );
    // Enumerate the same compiler-owned operation identities used for admission.
    candidates.extend(crate::vec_ops::ALL.iter().map(|op| op.name().to_owned()));
    candidates.extend(crate::list_ops::ALL.iter().map(|op| op.name().to_owned()));
    candidates.extend(
        crate::map_ops::MapOp::ALL
            .iter()
            .map(|op| op.name().to_owned()),
    );
    candidates.extend(crate::box_ops::ALL.iter().map(|op| op.name().to_owned()));
    candidates.extend(
        crate::iterator_ops::ALL
            .iter()
            .map(|op| op.name().to_owned()),
    );
    candidates.sort();
    candidates.dedup();
    crate::name_suggestions::nearest(name, candidates)
}

pub(super) fn nearest_variant_case_name(
    name: &str,
    cases: &[VariantCaseDeclaration],
) -> Option<String> {
    let threshold = 1 + name.len() / 5;
    let mut nearest = None;
    let mut nearest_distance = usize::MAX;
    let mut ambiguous = false;
    for case in cases {
        if case.name.len() > 64 || case.name == name {
            continue;
        }
        let distance = edit_distance(name.as_bytes(), case.name.as_bytes());
        if distance < nearest_distance {
            nearest = Some(case.name.clone());
            nearest_distance = distance;
            ambiguous = false;
        } else if distance == nearest_distance {
            ambiguous = true;
        }
    }
    (nearest_distance <= threshold && !ambiguous)
        .then_some(nearest)
        .flatten()
}

/// Levenshtein distance over bytes; `right` is at most 64 bytes.
pub(crate) fn edit_distance(left: &[u8], right: &[u8]) -> usize {
    let mut previous = [0usize; 65];
    let mut current = [0usize; 65];
    for (index, slot) in previous.iter_mut().take(right.len() + 1).enumerate() {
        *slot = index;
    }
    for (left_index, left_byte) in left.iter().enumerate() {
        current[0] = left_index + 1;
        for (right_index, right_byte) in right.iter().enumerate() {
            current[right_index + 1] = (previous[right_index + 1] + 1)
                .min(current[right_index] + 1)
                .min(previous[right_index] + usize::from(left_byte != right_byte));
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

/// A generic function called without its explicit type arguments.
pub(super) fn generic_call_help(name: &str) -> String {
    format!(
        "call it as `{name}<i64>(…)`: generic calls spell a direct `i64` or `bool` type argument"
    )
}

/// A generic type named without its type arguments, in a signature or a
/// constructor.
pub(super) fn type_arguments_help(name: &str, expected: usize) -> String {
    match (name, expected) {
        ("Option", 1) => "spell the type argument at every use: `Option<i64>` in a signature and \
                          `Option<i64>::Some { value: … }` when constructing; patterns stay \
                          `Option::Some { value: v }`"
            .to_owned(),
        ("Result", 2) => "spell both type arguments at every use: `Result<i64, bool>` in a signature \
                          and `Result<i64, bool>::Ok { value: … }` when constructing; patterns stay \
                          `Result::Ok { value: v }`"
            .to_owned(),
        _ => format!("spell the type arguments at every use, including constructors: `{name}<…>`"),
    }
}

// Mirror the lexer's suffix ranges, independent of the host pointer width.
fn suffix_literal_fits(expected: &Type, literal: i64) -> bool {
    match expected {
        Type::I32 => i32::try_from(literal).is_ok(),
        Type::U8 => u8::try_from(literal).is_ok(),
        Type::Usize => u64::try_from(literal).is_ok(),
        _ => false,
    }
}

fn suffix_range_help(expected: &Type) -> String {
    format!("the integer literal is outside the `{expected}` range; choose a value and type that fit the intended computation")
}

/// An unsuffixed integer literal meets a narrower integer operand.
pub(super) fn literal_suffix_help(expected: &Type, left: &Expr, right: &Expr) -> Option<String> {
    let suffix = match expected {
        Type::I32 => "i32",
        Type::U8 => "u8",
        Type::Usize => "usize",
        _ => return None,
    };
    let literal = [left, right]
        .into_iter()
        .find_map(|operand| match operand.kind {
            ExprKind::Int(value) => Some(value),
            _ => None,
        })?;
    if !suffix_literal_fits(expected, literal) {
        return Some(suffix_range_help(expected));
    }
    Some(format!(
        "integer literals are `i64` unless suffixed; write `{literal}{suffix}` to match the `{expected}` operand"
    ))
}

/// The bounds of a range `for`, held in two parser-named locals, differ in type.
pub(super) fn range_bound_help<'a>(
    left: &Expr,
    right: &Expr,
    mut types: impl Iterator<Item = &'a Type>,
) -> Option<String> {
    let bound = |side: &Expr| matches!(&side.kind, ExprKind::Var(name) if name.starts_with("_if"));
    if !bound(left) || !bound(right) {
        return None;
    }
    let suffix = types.find_map(|ty| match ty {
        Type::I32 => Some("i32"),
        Type::U8 => Some("u8"),
        Type::Usize => Some("usize"),
        _ => None,
    })?;
    Some(format!(
        "both bounds of a range have one type and an unsuffixed literal is `i64`; suffix the \
         literal bound, as in `0{suffix}..n`"
    ))
}

/// An owned or mismatched value reaches a byte or host operation that takes a
/// borrowed view.
pub(super) fn view_argument_help(operation: &str, actual: &Type) -> Option<String> {
    let help = match (operation, actual) {
        ("str_as_bytes", Type::String) => {
            "`str_as_bytes` takes a `str` view; bind one first: \
             `let view = string_as_str(binding); str_as_bytes(view)`"
        }
        ("string_as_str", Type::Str) => {
            "`string_as_str` takes an owned `string` binding; this value is already a `str` view"
        }
        ("stdout_write" | "stderr_write", Type::String | Type::Str) => {
            "output takes `borrow Slice<u8>`; write `let view = string_as_str(text); \
             stdout_write(str_as_bytes(view))`, or pass a `borrow str` parameter as `view`"
        }
        (_, Type::String | Type::Str | Type::Bytes | Type::ArrayU8(_)) => {
            "byte operations take `borrow Slice<u8>`; produce one with `str_as_bytes(view)`, \
             `array_as_slice(array)`, or `bytes_as_slice(bytes)`"
        }
        _ => return None,
    };
    Some(help.to_owned())
}

/// An owned or mismatched value reaches a user function parameter declared
/// as a borrowed view.
pub(super) fn argument_view_help(name: &str, expected: &Type, actual: &Type) -> Option<String> {
    let help = match (expected, actual) {
        (Type::Str, Type::String) => format!(
            "`{name}` takes a `str` view; borrow the owned string first: \
             `{name}(string_as_str(binding))`, binding a literal with `let` before that"
        ),
        (Type::SliceU8, Type::String) => format!(
            "`{name}` takes `borrow Slice<u8>`; bind a literal first, then both views: \
             `let bytes = str_as_bytes(string_as_str(text)); {name}(bytes)`"
        ),
        (Type::SliceU8, Type::Str | Type::Bytes | Type::ArrayU8(_)) => format!(
            "`{name}` takes `borrow Slice<u8>`; produce one with `str_as_bytes(view)`, \
             `array_as_slice(array)`, or `bytes_as_slice(bytes)`"
        ),
        (Type::String, Type::I64) => format!(
            "`{name}` takes a `string`; render the integer first with `string_from_i64(value)`"
        ),
        (Type::String, Type::Usize) => format!(
            "`{name}` takes a `string`; render the integer first with `string_from_usize(value)`"
        ),
        (Type::String, Type::Str) if name == "string_byte_at" => {
            "`str_byte_at(view, index)` reads a view: it takes a `usize` and returns `Option<u8>`"
                .to_owned()
        }
        (Type::String, Type::Str)
            if crate::string_ops::by_name(name).is_some()
                || crate::map_ops::by_name(name).is_some() =>
        {
            format!("`{name}` takes a `string`; copy the view with `string_from_str(view)`")
        }
        (Type::String, Type::Str) => format!(
            "a view `x` stays with its owner and `{name}` takes a `string` of its own: declare \
             the parameter `borrow str` if `{name}` only reads the text, or copy the view at the \
             call with `string_from_str(x)`"
        ),
        (Type::I32 | Type::U8 | Type::Usize, Type::I64) => format!(
            "integer literals are `i64` unless suffixed; pass a `{expected}` value such as \
             `1{expected}`, since there are no numeric conversions"
        ),
        _ => return None,
    };
    Some(help)
}

/// `Some(1)`, `None`, `Ok(x)`, or `Err(e)` used as a bare constructor or value.
pub(super) fn variant_shorthand_help(name: &str) -> Option<&'static str> {
    match name {
        "Some" | "None" => Some(
            "variant constructors spell the type and fields: `Option<i64>::Some { value: 1 }` and \
             `Option<i64>::None {}`",
        ),
        "Ok" | "Err" => Some(
            "variant constructors spell the type and fields: `Result<i64, bool>::Ok { value: 1 }` \
             and `Result<i64, bool>::Err { error: false }`",
        ),
        "null" | "nil" | "undefined" | "nullptr" => Some(
            "there is no null; an absent value is `Option<T>::None {}` and a present one \
             `Option<T>::Some { value: … }`",
        ),
        "return" => Some(method_table::BARE_RETURN),
        _ => None,
    }
}

/// A method call on a value whose type has no methods.
pub(super) fn method_receiver_help(receiver: &Type, method: &str) -> Option<String> {
    if matches!(
        receiver,
        Type::I64
            | Type::I32
            | Type::U8
            | Type::Usize
            | Type::F64
            | Type::F32
            | Type::Bool
            | Type::Char
    ) {
        if let Some(form) = method_table::method(method_table::Receiver::Char, method, "") {
            return Some(format!("scalars have no methods; {form}"));
        }
        let call = match method {
            "to_string" | "toString" if *receiver == Type::Usize => "string_from_usize(x)",
            "to_string" | "toString" if *receiver == Type::F64 => "string_from_f64(x)",
            "to_string" | "toString" if *receiver == Type::Char => "string_from_char(x)",
            "to_string" | "toString" => "string_from_i64(x)",
            "abs" if *receiver == Type::I64 => "i64_abs(x)",
            "abs" if *receiver == Type::F64 => "f64_abs(x)",
            "min" | "max" if *receiver == Type::I64 => "i64_min(x, y)` or `i64_max(x, y)",
            "min" | "max" if *receiver == Type::F64 => "f64_min(x, y)` or `f64_max(x, y)",
            "pow" if *receiver == Type::I64 => "i64_pow(x, exponent)",
            "pow" | "powi" | "powf" if *receiver == Type::F64 => "f64_powi(x, exponent)",
            _ => return Some(format!(
                "scalars have no methods; call a function with the value as its argument: `{method}(x)`, \
                 importing it if it comes from the standard library"
            )),
        };
        return Some(format!("scalars have no methods; write `{call}`"));
    }
    let (family, replacement) = match receiver {
        Type::String | Type::Str => {
            return Some(text_methods::help(*receiver == Type::String, method));
        }
        Type::SliceU8 | Type::Bytes | Type::ArrayU8(_) => (
            "byte values",
            match method {
                "len" | "length" | "size" | "count" => Some("byte_len(view)"),
                "get" | "at" | "index" | "nth" => Some("byte_get(view, index)"),
                "slice" | "range" | "sub" | "window" => Some("byte_range(view, start, end)"),
                "copy" | "clone" | "to_vec" | "to_owned" => Some("bytes_copy(view)"),
                "as_slice" | "view" | "borrow" => Some("bytes_as_slice(bytes)"),
                _ => None,
            },
        ),
        Type::Named { name, arguments } if name == "Vec" && arguments.len() == 1 => {
            return Some(text_methods::vector_help(&arguments[0].to_string(), method));
        }
        Type::StringMap => return Some(method_table::map_help(method)),
        Type::Named { name, .. } if name == "Map" => return Some(method_table::map_help(method)),
        Type::Named { .. } => {
            return Some(
                "records and variants have no methods; call a function with the value as an \
                 argument, or declare a `class` when methods are needed"
                    .to_owned(),
            );
        }
        _ => return None,
    };
    Some(match replacement {
        Some(replacement) => format!(
            "{family} have no methods; write `{replacement}` with the compiler-owned function"
        ),
        None => format!("{family} have no methods; call a compiler-owned function with the value as its argument"),
    })
}

/// A method looked up on a declared type that is not a class.
pub(super) fn non_class_method_help(types: &TypeTable<'_>, name: &str) -> Option<String> {
    let declaration = types.declaration(name)?;
    let noun = match declaration.kind {
        TypeDeclarationKind::Record { .. } => "records",
        TypeDeclarationKind::Variant { .. } => "variants",
        TypeDeclarationKind::Resource { .. } => "resources",
        _ => return None,
    };
    Some(format!(
        "{noun} have no methods; call a function with the value as an argument, or declare a \
         `class` when methods are needed"
    ))
}

/// Only after ordinary name lookup fails. A dotted name cannot be a
/// declaration identifier, and a bare resource cannot take type arguments.
pub(super) fn unknown_named_type_help(name: &str, arguments: &[Type]) -> Option<&'static str> {
    if name.contains('.') {
        return Some(
            "use the local type name. For a project dependency, import the declared type with \
             `use type @id(\"stable.id\") from other.module as LocalName;` and refer to `LocalName`",
        );
    }
    if !arguments.is_empty() {
        return Some(
            "declare a generic type with matching parameters, such as `record Pair<T>`, \
             or import the generic declaration with `use type` in a project",
        );
    }
    match name {
        "Json" | "JSON" => Some(
            "JSON has no built-in document type. Use `std.data.json.scan` on bytes or \
             `semaprax json-codec` with a project record. For an authored type, check its declaration or `use type` import",
        ),
        _ => unknown_type_help(name),
    }
}

/// A type name from another language.
pub(super) fn unknown_type_help(name: &str) -> Option<&'static str> {
    match name {
        "String" | "str" | "Str" | "text" | "Text" => Some(
            "owned text is `string`; a borrowed view is `borrow str` in a parameter position",
        ),
        "int" | "Int" | "i8" | "i16" | "u16" | "u32" | "u64" | "i128" | "u128" | "isize"
        | "long" | "short" | "byte" | "integer" | "Integer" | "number" | "Number" => Some(
            "the integer types are `i64` (the literal default), `i32`, `u8`, and `usize`; there is no other width",
        ),
        "float" | "Float" | "double" | "Double" | "f16" | "decimal" => {
            Some("the floating-point types are `f64` and `f32`")
        }
        "boolean" | "Boolean" | "Bool" => Some("the boolean type is spelled `bool`"),
        "Vec" | "vec" | "Array" | "array" | "List" | "list" | "Slice" | "slice" => Some(
            "a list is `Vec<T>` with an explicit Copy scalar `T`: `vec_with_capacity<i64>(4usize)`, `vec_push<i64>(v, x)`, `vec_get<i64>(v, i)`, `vec_len<i64>(v)`; bytes are `[u8; N]`, `Bytes`, and `Slice<u8>`",
        ),
        "unit" | "void" | "Unit" | "Void" | "never" => {
            Some("there is no unit type; functions return `i64` or `bool`")
        }
        "char8" | "Char" | "character" | "rune" => Some("a Unicode scalar is `char`"),
        "Option" | "Result" => None,
        _ => None,
    }
}

fn mentions_string(ty: &Type) -> bool {
    match ty {
        Type::String => true,
        Type::Named { arguments, .. } => arguments.iter().any(mentions_string),
        _ => false,
    }
}

/// `Option<usize>`: a generic Copy type instantiated with an integer that only
/// `i64` can carry. Names the two conversions that round-trip it.
pub(super) fn generic_scalar_argument_help(name: &str, arguments: &[Type]) -> Option<String> {
    let outcome = matches!(name, "Option" | "Result");
    let converted = arguments.iter().find_map(|argument| match argument {
        _ if outcome => None,
        Type::Usize => Some(("usize", "i64_from_usize", "usize_from_i64")),
        Type::U8 => Some(("u8", "i64_from_u8", "u8_from_i64")),
        _ => None,
    });
    let Some((scalar, widen, narrow)) = converted else {
        return outcome.then(|| {
            let help = if arguments.iter().any(mentions_string) {
                "owned text is admitted as `Option<string>`, or as a `Result` of `string` with `string` or one Copy scalar; for any other payload, declare a variant with a case per outcome"
            } else {
                "`Option` and `Result` carry Copy scalars or `string`; for a record or another payload, declare a variant with a case per outcome, such as `Ok { point: Point }` and `Err { code: i64 }`"
            };
            help.to_owned()
        });
    };
    let range = if scalar == "usize" {
        "; this round trip requires a value at most 9223372036854775807 (i64::MAX), otherwise the conversion fails"
    } else {
        ""
    };
    Some(format!(
        "carry the `{scalar}` as `i64`: instantiate `{name}` with `i64`, store `{widen}(value)`, and read it back with `{narrow}(value)`{range}"
    ))
}

/// A borrowed-view operation applied to something other than a plain binding.
pub(super) fn view_place_help(operation: &str, argument: &Expr) -> String {
    let (source, binding) = match (operation, &argument.kind) {
        ("str_as_bytes", ExprKind::String(_)) | ("string_as_str", ExprKind::String(_)) => (
            "a string literal",
            "`let text = \"…\"; str_as_bytes(string_as_str(text))`",
        ),
        ("array_as_slice", ExprKind::ArrayU8(_) | ExprKind::RepeatArrayU8 { .. }) => (
            "an array literal",
            "`let bytes = [1u8, 2u8]; array_as_slice(bytes)`",
        ),
        ("str_as_bytes", ExprKind::Call { name, .. }) if name == "string_as_str" => (
            "a nested view",
            "`let text = …; str_as_bytes(string_as_str(text))`",
        ),
        (_, ExprKind::Call { .. } | ExprKind::MethodCall { .. }) => {
            ("a call result", "`let owner = …; <view>(owner)`")
        }
        _ => ("this expression", "`let owner = …; <view>(owner)`"),
    };
    format!(
        "`{operation}` borrows from a named `let` binding, not from {source}; bind the owner first: {binding}"
    )
}

/// Attach `help` when a hint applies.
pub(super) fn with_optional_help(diagnostic: Diagnostic, help: Option<String>) -> Diagnostic {
    match help {
        Some(help) => diagnostic.with_help(help),
        None => diagnostic,
    }
}

/// `"a" + "b"`: string concatenation spelled as an operator.
pub(super) const STRING_OPERATOR_HELP: &str =
    "join strings with `string_concat(a, b)`, which consumes both; `+` joins only text the source declares as `string`, so convert numbers with `string_from_i64(n)`; strings compare with `==`, `!=`, `<`, `<=`, `>`, and `>=` (UTF-8 byte order)";
/// `result` is the postcondition value, not an admitted local name.
pub(super) const RESULT_NAME_HELP: &str = "`result` names the function's return value only in \
    `ensures`; rename a local binding to `outcome` and update its uses";

pub(super) fn reserved_local_binding(
    program: &dyn ProgramSource,
    name: &str,
    span: Span,
) -> Diagnostic {
    let diagnostic = error(
        program,
        "SPX-S109",
        format!("`{name}` is reserved and cannot name a local binding"),
        span,
    );
    if name == "result" {
        diagnostic.with_help(RESULT_NAME_HELP)
    } else {
        diagnostic
    }
}

/// `let x = …; let x = …;`: shadowing from Rust.
pub(super) const SHADOW_HELP: &str =
    "there is no shadowing; pick a new name, or declare the first \
                                      binding with `let mut` and assign to it";
/// `f()?` in a function that does not itself return `Result`.
pub(super) const TRY_RESULT_RETURN_HELP: &str = "`?` returns the error from the enclosing function, so \
                                                 that function must return `Result<…>`; otherwise match \
                                                 it: `match f() { Result::Ok { value: v } => v, \
                                                 Result::Err { error: e } => 1, }`";

/// The entry point has one admitted signature; name the part that differs.
pub(super) fn entry_signature_help(main: &Function) -> &'static str {
    if !main.params.is_empty() {
        "`main` takes no parameters; read command-line arguments with `args_len()` and `arg_utf8(index)`"
    } else if !main.type_parameters.is_empty() {
        "`main` cannot be generic; move the generic code into a helper and call it with explicit type arguments"
    } else {
        "`main` returns `i64`, the process exit status: `0` conventionally means success"
    }
}

/// `let a: i32 = 5;`: an unsuffixed literal bound to a narrower declared type,
/// or a declared type spelled the way another language spells it.
pub(super) fn declared_binding_help(declared: &Type, value: &Expr) -> Option<String> {
    let suffix = match declared {
        Type::I32 => Some("i32"),
        Type::U8 => Some("u8"),
        Type::Usize => Some("usize"),
        _ => None,
    };
    if let (Some(suffix), ExprKind::Int(literal)) = (suffix, &value.kind) {
        if !suffix_literal_fits(declared, *literal) {
            return Some(suffix_range_help(declared));
        }
        return Some(format!(
            "integer literals are `i64` unless suffixed; write `{literal}{suffix}`"
        ));
    }
    unknown_type_help(&declared.to_string()).map(str::to_owned)
}

/// A `for item in values` body that replaces or consumes `values`.
pub(super) fn traversal_source_changed(source: &str) -> String {
    format!(
        "the loop reads `{source}` until it ends; collect the changes in a second vector \
         and use that one after the loop"
    )
}

/// A mutable view or a mutable `for borrow` source.
pub(super) const IMMUTABLE_TRAVERSAL_HELP: &str = "move the finished vector into an immutable binding \
                                                   first: `let values = building;`, then `for item in \
                                                   values { … }`";

/// A function declares an effect its module does not permit.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "ordinary diagnostic adapter retained")
)]
#[cfg_attr(
    test,
    allow(
        dead_code,
        reason = "Retained compatibility entry for independently compiled historical and semantic controls."
    )
)]
pub(super) fn unpermitted_effect(
    program: &dyn ProgramSource,
    function: &Function,
    effect: &str,
) -> Diagnostic {
    unpermitted_effect_ref(
        program,
        &crate::ast::program_source::FunctionRef::ordinary(function),
        effect,
    )
}

pub(super) fn unpermitted_effect_ref(
    program: &dyn ProgramSource,
    function: &crate::ast::program_source::FunctionRef<'_>,
    effect: &str,
) -> Diagnostic {
    error(
        program,
        "SPX-E101",
        format!(
            "function `{}` uses `{effect}` but module `{}` does not permit it",
            function.name(),
            program.module()
        ),
        function.payload().span,
    )
    .with_help(permit_line(program, effect))
}

/// A file has one `permit` line and a function one `uses` clause, so a second
/// effect extends the existing set.
fn extended_set(keyword: &str, declared: &[String], effect: &str) -> String {
    let mut effects: Vec<&str> = declared.iter().map(String::as_str).collect();
    let old = effects.join(", ");
    effects.push(effect);
    effects.sort_unstable();
    format!(
        "replace `{keyword} {{ {old} }}` with `{keyword} {{ {} }}`",
        effects.join(", ")
    )
}

fn permit_line(program: &dyn ProgramSource, effect: &str) -> String {
    if program.permits().is_empty() {
        format!("add `permit {{ {effect} }}` at module level, below the `module` line")
    } else {
        extended_set("permit", program.permits(), effect)
    }
}

/// A call needs an effect its caller does not declare. Name both edits, so
/// fixing `uses` does not surface the module `permit` as a second round trip.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "ordinary diagnostic adapter retained")
)]
#[cfg_attr(
    test,
    allow(
        dead_code,
        reason = "Retained compatibility entry for independently compiled historical and semantic controls."
    )
)]
pub(super) fn missing_effect(
    program: &dyn ProgramSource,
    callee: &str,
    effect: &str,
    caller: &Function,
    span: Span,
) -> Diagnostic {
    missing_effect_ref(
        program,
        callee,
        effect,
        &crate::ast::program_source::FunctionRef::ordinary(caller),
        span,
    )
}

pub(super) fn missing_effect_ref(
    program: &dyn ProgramSource,
    callee: &str,
    effect: &str,
    caller: &crate::ast::program_source::FunctionRef<'_>,
    span: Span,
) -> Diagnostic {
    let declared = &caller.payload().effects;
    let uses = if declared.is_empty() {
        format!("add `uses {{ {effect} }}` on its own line between the signature and `{{`")
    } else {
        extended_set("uses", declared, effect)
    };
    let help = if program.permits().iter().any(|permit| permit == effect) {
        uses
    } else {
        format!("{uses}, and {}", permit_line(program, effect))
    };
    error(
        program,
        "SPX-E102",
        format!(
            "call to `{callee}` requires effect `{effect}`; add it to `{}`",
            caller.name()
        ),
        span,
    )
    .with_help(help)
}

/// `a == b` across two types: name both, and the literal suffix when one side
/// is an unsuffixed literal.
pub(super) fn equality_types_help(
    left_type: Option<&Type>,
    right_type: Option<&Type>,
    left: &Expr,
    right: &Expr,
) -> Option<String> {
    let (left_type, right_type) = (left_type?, right_type?);
    let typed_side = if matches!(left.kind, ExprKind::Int(_)) {
        right_type
    } else {
        left_type
    };
    if matches!((left_type, &right.kind), (Type::Str, ExprKind::String(_))) {
        return Some(
            "a `borrow str` compares with a static view, as in `if s == str\"text\" { … }`; a \
             `match` over text literals takes a `string` value, as in a parameter `s: string`"
                .to_owned(),
        );
    }
    if matches!(
        (left_type, right_type),
        (Type::String, Type::Str) | (Type::Str, Type::String)
    ) {
        return Some(method_table::TEXT_EQUALITY.to_owned());
    }
    Some(match literal_suffix_help(typed_side, left, right) {
        Some(suffix) => format!("comparing `{left_type}` with `{right_type}`: {suffix}"),
        None => format!(
            "comparing `{left_type}` with `{right_type}`; there are no numeric conversions, so \
             compare two values of one type"
        ),
    })
}

/// A moved or conditionally moved resource read again. Strings and byte
/// buffers have no implicit copy, so the generic advice needs a concrete route.
pub(super) fn moved_resource_help(ty: &Type, name: &str) -> String {
    match ty {
        Type::String => format!(
            "owning calls consume `string`; if an application helper only reads the text, change its parameter to `borrow str` and pass `string_as_str({name})` before the first move; otherwise, provide a distinct owned string at each consuming call: `string_from_str(string_as_str({name}))` is a copy"
        ),
        Type::Bytes => {
            "`own` parameters consume `Bytes`; pass `bytes_as_slice(name)` to a `borrow \
             Slice<u8>` parameter instead, or copy first with `bytes_copy(bytes_as_slice(name))"
                .to_owned()
        }
        _ => "borrow the resource if the callee does not need ownership".to_owned(),
    }
}

/// Presentation-only guidance for exact refusal families: no fabricated name,
/// flow witness, source-edit authority, or larger execution profile.
fn authoring_repair_help(code: &str, message: &str) -> Option<&'static str> {
    match code {
        "SPX-M104" if message.starts_with("invalid or duplicate pattern binding `") => Some(
            "use a valid alias unique in this scope; `result` is reserved. For a payload, keep the field name and write `field: fresh_alias`, then use that alias in the arm; `fresh_alias` is an example, so check it is unused",
        ),
        "SPX-T267" if message.ends_with(" is reachable from a while condition or body") => Some(
            "allocate the buffer once before the loop, pass it to the helper and refill it with `buffer = bytes_set(buffer, index, byte)`; dropping a buffer does not refund the allocation budget, so an allocating call cannot repeat",
        ),
        "SPX-T267" if message.contains(" path reaches ") || message.contains(" path admits ") => Some(
            "every reachable allocating call is charged its full bound, and dropping a buffer does not refund it; allocate one buffer and reuse it across the calls, or give `bytes_zeroed_bounded` a smaller literal bound",
        ),
        "SPX-T269" if message.starts_with("stdout_write path reaches ")
            || message.starts_with("stderr_write path reaches ") => Some(
            "construct bounded output first, then publish once per stream on each path with stdout_write or stderr_write; keep the selected profile's byte limits. `println` is one such write: join the lines first, as in `println(first + \"\\n\" + second)`",
        ),
        "SPX-T269" if message.starts_with("legacy transcript writes and runtime-bounded appends ") => Some(
            "use `stdout_append` and `stderr_append` for every write of this path, or `println(text);` for lines",
        ),
        "SPX-T269" if message == "transcript output is reachable from a while condition" => Some(
            "keep transcript publication out of the while condition; compute the condition without output and publish bounded output once after the loop",
        ),
        "SPX-T269" if message == "a while body may contain only runtime-bounded append output" => Some(
            "a write that repeats is `stdout_append` or `stderr_append`, which `println(text);` becomes in a program whose `main` prints; where the profile has no appends, build the output within its bounds and publish it once after the loop",
        ),
        "SPX-T269" if message == "transcript-write executable closure is cyclic" => Some(
            "keep transcript writers out of cyclic call closures; construct output within the selected profile's bounds and publish once from an acyclic caller",
        ),
        _ => None,
    }
}

pub(super) fn with_authoring_repair_help(mut diagnostic: Diagnostic) -> Diagnostic {
    if diagnostic.help.is_some() {
        return diagnostic;
    }
    let Some(text) = authoring_repair_help(diagnostic.code, &diagnostic.message) else {
        return diagnostic;
    };
    // Optional presentation must never select a new refusal or consume the
    // authoritative diagnostic floor. Sticky refusal rejects even fitting help.
    // Admitted help consumes real bytes; later required-work boundaries can move.
    // `reserve_active_preserving` admits positive optional writes after a
    // refusal (87612d690), so the sticky refusal is checked explicitly.
    if crate::bounded_output::active_refused()
        || !crate::bounded_output::reserve_active_preserving(text.len(), 0)
    {
        return diagnostic;
    }
    let mut help = String::new();
    if help.try_reserve_exact(text.len()).is_err() || help.capacity() != text.len() {
        return diagnostic;
    }
    help.push_str(text);
    diagnostic.help = Some(help);
    diagnostic
}

fn capacity_witness_receiving_bytes() -> usize {
    use std::mem::size_of;
    // Full actual prospective controls, admitted before their first formation.
    // The existing Diagnostic/witness arguments replace the old with_help
    // receiver/value; no extra Diagnostic owner or failure Result is introduced.
    2 * size_of::<String>() // String::new initializer and named composed owner
        + 19 * size_of::<usize>() // initializer/binding/argument site map in the source packet
        + 2 * size_of::<Option<usize>>() // two checked-add results, no and_then
        + size_of::<Option<&str>>() // exact classifier return; no filter transport
        + size_of::<&Option<String>>() // match the already-owned help field
        + 6 * size_of::<&String>() // help binding/as_str, message, witness len/push, capacity
        + 10 * size_of::<&str>() // classifier/selected/comparison/push/len receiving roles
        + 4 * size_of::<&&str>() // code and exact repair-text equality arguments
        + 4 * size_of::<&mut String>() // try_reserve_exact and three push_str calls
        + size_of::<Result<(), std::collections::TryReserveError>>()
        + size_of::<&Result<(), std::collections::TryReserveError>>() // is_err
        + 9 * size_of::<bool>() // two admissions/negations, two guards, error/capacity/OR
}

/// Optional composition has two real frontiers: control acquisition, then
/// exact String backing. A later refusal keeps the already-paid control spend;
/// neither frontier selects a failure or makes the optional String mandatory.
pub(super) fn with_capacity_witness(mut diagnostic: Diagnostic, witness: String) -> Diagnostic {
    if !crate::bounded_output::reserve_active_preserving(capacity_witness_receiving_bytes(), 0) {
        // Initial unreceived admission publishes the already-owned old fallback.
        return diagnostic.with_help(witness);
    }
    let repair = match &diagnostic.help {
        Some(help) if diagnostic.code == "SPX-T269" => {
            match authoring_repair_help(diagnostic.code, &diagnostic.message) {
                Some(expected) if expected == help.as_str() => expected,
                _ => return diagnostic.with_help(witness),
            }
        }
        _ => return diagnostic.with_help(witness),
    };
    let witness_bytes = witness.len();
    let repair_bytes = repair.len();
    let with_separator = match witness_bytes.checked_add(2) {
        Some(length) => length,
        None => return diagnostic.with_help(witness),
    };
    let length = match with_separator.checked_add(repair_bytes) {
        Some(length) => length,
        None => return diagnostic.with_help(witness),
    };
    if !crate::bounded_output::reserve_active_preserving(length, 0) {
        return diagnostic.with_help(witness);
    }
    let mut composed = String::new();
    if composed.try_reserve_exact(length).is_err() || composed.capacity() != length {
        return diagnostic.with_help(witness);
    }
    composed.push_str(&witness);
    composed.push_str("\n\n");
    composed.push_str(repair);
    diagnostic.help = Some(composed);
    diagnostic
}

impl super::IterativeVerifier<'_, '_, '_> {
    /// Typed Holes v1: the report of the hole read in `scope`, with the
    /// bindings that are still available there.
    pub(super) fn hole(&self, scope: usize, hole: &crate::ast::Expr) -> Diagnostic {
        let bindings = self.scopes[scope]
            .bindings
            .iter()
            .filter(|(_, binding)| {
                binding.availability == super::binding::Availability::Available
                    && !binding.contract_local
            })
            .map(|(name, binding)| crate::typed_holes::ScopeBinding {
                name: name.clone(),
                ty: binding.ty.clone(),
                mode: binding.mode,
            })
            .collect();
        crate::typed_holes::diagnostic(
            self.program,
            self.current.name(),
            Some(self.current.body()),
            self.result_type
                .or(Some(&self.current.payload().return_type)),
            bindings,
            hole,
        )
    }
}

#[cfg(test)]
mod before_capacity_witness;

#[cfg(test)]
mod authoring_repair_tests {
    use super::*;
    fn primary() -> Diagnostic {
        Diagnostic::io_static("SPX-M104", "invalid or duplicate pattern binding `value`")
    }
    #[test]
    fn optional_help_pays_exact_backing_and_preserves_primary() {
        let original = primary();
        let length = authoring_repair_help(original.code, &original.message)
            .unwrap()
            .len();
        let (found, overflow, used) = crate::bounded_output::with_limit_usage(length, || {
            with_authoring_repair_help(original.clone())
        });
        assert!(!overflow);
        assert_eq!(used, length);
        assert_eq!(found.help.as_ref().unwrap().capacity(), length);
        let mut stripped = found;
        stripped.help = None;
        assert_eq!(stripped, original);
    }
    #[test]
    fn short_zero_and_reserved_floor_keep_the_primary_without_refusal() {
        let length = authoring_repair_help(primary().code, &primary().message)
            .unwrap()
            .len();
        for limit in [0, length - 1, length] {
            let (found, overflow, used, refusal) =
                crate::bounded_output::with_limit_usage_refusal(limit, || {
                    if limit == length {
                        assert!(crate::bounded_output::set_active_floor(1));
                    }
                    with_authoring_repair_help(primary())
                });
            assert_eq!(found, primary());
            assert!(!overflow);
            assert_eq!(used, 0);
            assert_eq!(refusal, None);
        }
    }
    #[test]
    fn sticky_refusal_and_existing_help_remain_authoritative() {
        let (found, overflow, used, refusal) =
            crate::bounded_output::with_limit_usage_refusal(4096, || {
                assert!(!crate::bounded_output::reserve_active_required(4097));
                with_authoring_repair_help(primary())
            });
        assert_eq!(found, primary());
        assert!(overflow);
        assert_eq!(used, 0);
        assert_eq!(refusal.unwrap().requested, 4097);
        let original = primary().with_help("existing authoritative help");
        assert_eq!(with_authoring_repair_help(original.clone()), original);
    }
    #[test]
    fn reasons_do_not_decorate_unrelated_fields_or_transcript_errors() {
        assert!(
            authoring_repair_help("SPX-M104", "unknown or duplicate pattern field `x`").is_none()
        );
        assert!(authoring_repair_help("SPX-T269", "stdout_write expects Slice<u8>").is_none());
        for message in [
            "stdout_write path reaches 2 sites; limit is 1",
            "stderr_write path reaches 2 sites; limit is 1",
            "transcript output is reachable from a while condition",
            "a while body may contain only runtime-bounded append output",
            "transcript-write executable closure is cyclic",
        ] {
            assert!(authoring_repair_help("SPX-T269", message).is_some());
        }
    }

    #[test]
    fn publication_witness_keeps_exact_repair_and_primary_at_optional_limits() {
        use crate::bounded_output::{set_active_floor, with_limit_usage_refusal};
        let mut original = with_authoring_repair_help(Diagnostic::io_static(
            "SPX-T269",
            "stdout_write path reaches 2 sites; limit is 1",
        ));
        original.path = Some("publication.spx".to_owned());
        original.span = Some(crate::ast::Span {
            start: 7,
            end: 13,
            line: 2,
            column: 3,
        });
        let witness = "call path: app.main -> app.write; first and second stdout sites";
        let expected = format!("{witness}\n\n{}", original.help.as_deref().unwrap());
        let controls = capacity_witness_receiving_bytes();
        let exact = controls + expected.len();
        assert!(controls > 0 && expected.len() > 1);
        for (limit, floor) in [
            (0, 0),
            (controls - 1, 0),
            (controls, 0),
            (exact - 1, 0),
            (exact, 0),
            (controls, 1),
            (exact, 1),
        ] {
            let input = original.clone();
            let proof = witness.to_owned();
            let (actual, refused, used, first) = with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                with_capacity_witness(input, proof)
            });
            assert!(!refused && first.is_none());
            eprintln!("capacity_witness controls={controls} backing={} limit={limit} floor={floor} used={used}", expected.len());
            if limit == exact && floor == 0 {
                assert_eq!(used, exact);
                assert_eq!(actual, original.clone().with_help(&expected));
                assert_eq!(actual.help.as_ref().unwrap().capacity(), expected.len());
                assert!(actual.help.as_deref().unwrap().starts_with(witness));
            } else {
                // Paid control work is not refunded when optional backing is short.
                assert_eq!(
                    used,
                    if limit - floor >= controls {
                        controls
                    } else {
                        0
                    }
                );
                assert_eq!(actual, original.clone().with_help(witness));
            }
        }
    }

    #[test]
    fn publication_witness_never_replaces_a_sticky_refusal_or_invents_a_repair() {
        use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
        let original = with_authoring_repair_help(Diagnostic::io_static(
            "SPX-T269",
            "stderr_write path reaches 2 sites; limit is 1",
        ));
        let expected = original.clone().with_help("original witness");
        let witness = "original witness".to_owned();
        let (actual, refused, used, first) = with_limit_usage_refusal(0, || {
            assert!(!reserve_active_required(1));
            with_capacity_witness(original, witness)
        });
        assert!(refused);
        assert_eq!(used, 0);
        assert_eq!(first.unwrap().requested, 1);
        assert_eq!(actual, expected);
        let unrelated = Diagnostic::io_static("SPX-T269", "stdout_write expects Slice<u8>")
            .with_help("existing unrelated help");
        assert_eq!(
            with_capacity_witness(unrelated.clone(), "witness".to_owned()),
            unrelated.with_help("witness")
        );
        // An absent repair and an explicit empty repair remain distinct inputs;
        // both preserve the old complete Some("") witness fallback.
        for help in [None, Some(String::new())] {
            let mut original =
                Diagnostic::io_static("SPX-T269", "stdout_write path reaches 2 sites; limit is 1");
            original.help = help;
            let expected = original.clone().with_help(String::new());
            let (actual, refused, used, first) =
                with_limit_usage_refusal(capacity_witness_receiving_bytes(), || {
                    with_capacity_witness(original, String::new())
                });
            assert_eq!(actual, expected);
            assert_eq!(actual.help.as_deref(), Some(""));
            assert_eq!(used, capacity_witness_receiving_bytes());
            assert!(!refused && first.is_none());
        }
    }

    #[test]
    fn publication_composition_pays_all_backing_and_complete_drop() {
        use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
        use crate::test_allocation_observer::measure;
        let (((), allocation), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
            measure(|| {
                let diagnostic = with_authoring_repair_help(Diagnostic::io_static(
                    "SPX-T269",
                    "stdout_write path reaches 2 sites; limit is 1",
                ));
                let witness = "original causal witness";
                assert!(reserve_active_required(witness.len()));
                let diagnostic = with_capacity_witness(diagnostic, witness.to_owned());
                assert!(diagnostic.help.as_deref().unwrap().starts_with(witness));
                assert!(diagnostic
                    .help
                    .as_deref()
                    .unwrap()
                    .contains("publish once per stream"));
                drop(diagnostic);
            })
        });
        assert!(!refused && first.is_none());
        assert!(!allocation.invalid && allocation.live == 0);
        assert_eq!(allocation.allocated, allocation.freed);
        assert!(allocation.allocated <= paid);
        // Input ownership and every partial Drop are inside this second probe.
        let controls = capacity_witness_receiving_bytes();
        let (((), allocation), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
            measure(|| {
                let diagnostic = with_authoring_repair_help(Diagnostic::io_static(
                    "SPX-T269",
                    "stdout_write path reaches 2 sites; limit is 1",
                ));
                let witness = "original causal witness";
                assert!(reserve_active_required(witness.len()));
                let witness = witness.to_owned();
                // A floor leaves room only for the real control bank. No String
                // backing is acquired, and the complete old witness is retained.
                let remaining = crate::bounded_output::active_remaining().unwrap();
                assert!(crate::bounded_output::set_active_floor(
                    remaining - controls
                ));
                let diagnostic = with_capacity_witness(diagnostic, witness);
                assert_eq!(diagnostic.code, "SPX-T269");
                assert_eq!(diagnostic.help.as_deref(), Some("original causal witness"));
                drop(diagnostic);
            })
        });
        assert!(!refused && first.is_none());
        assert!(!allocation.invalid && allocation.live == 0);
        assert_eq!(allocation.allocated, allocation.freed);
        assert!(allocation.allocated <= paid);
        complete_capacity_witness_source_custody();
    }

    fn complete_capacity_witness_source_custody() {
        let helpers = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/evidence/capacity-witness-controls-851-next-20261016/helpers.before.rs.txt"
        ));
        let tests = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/evidence/capacity-witness-controls-851-next-20261016/three-tests.before.rs.txt"
        ));
        let expected = format!("//! Complete Main8fb capacity-witness receiver and all three original controls.\nuse super::*;\n\n{helpers}\n#[cfg(test)]\nmod tests {{\n    use super::*;\n\n{tests}\n}}\n");
        assert_eq!(include_str!("hints/before_capacity_witness.rs"), expected);
        let receiving = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/evidence/capacity-witness-controls-851-next-20261016/helpers.after.rs.txt"
        ));
        assert_eq!(include_str!("hints.rs").matches(receiving).count(), 1);
    }
}
