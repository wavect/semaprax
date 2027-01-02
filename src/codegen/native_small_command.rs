//! Less C for the smallest printing programs of `build --target native`
//! (`docs/WORKFLOW-PROFILING-V1.md`, "Small printing programs").
//!
//! The ordinary emitter has already validated and lowered the program. This
//! module only takes runtime text away from its result, or shares a helper that
//! the C compiler would copy into every caller. It never writes the C of an
//! expression. A program outside [`eligible`], or a runtime without an expected
//! statement, keeps the ordinary C.

use std::collections::HashMap;

use crate::hir::{
    ResolvedExpr, ResolvedExprKind as E, ResolvedHostCommandOperation, ResolvedProgram,
    ResolvedStatement, ResolvedType as T,
};

const MAX_FUNCTIONS: usize = 16;
const MAX_EXPRESSIONS: usize = 256;

/// The smaller C of an eligible program, or `None` to keep `source`.
pub(super) fn compact(program: &ResolvedProgram, source: &str) -> Option<String> {
    if !eligible(program) {
        return None;
    }
    let mut source = source.to_owned();
    for (ordinary, small) in REPLACEMENTS {
        if source.matches(ordinary).count() != 1 {
            return None;
        }
        let at = source.find(ordinary)?;
        source.replace_range(at..at + ordinary.len(), small);
    }
    without_unreached(&source)
}

/// Straight-line scalar functions that print literals and formatted scalars.
/// The permit alone rules out arguments, standard input, files and the clock.
fn eligible(program: &ResolvedProgram) -> bool {
    if !crate::source_command::prints_only(&program.permits)
        || !program.agents.is_empty()
        || !program.interfaces.is_empty()
        || !program.function_templates.is_empty()
        || !program.function_instances.is_empty()
        || program.functions.len() > MAX_FUNCTIONS
        || !program.types.iter().all(|declaration| {
            let id = declaration.id.as_str();
            id == crate::prelude::OPTION_ID || id == crate::prelude::RESULT_ID
        })
    {
        return false;
    }
    let scalar = |ty: &T| matches!(ty, T::I64 | T::Bool);
    let mut pending = Vec::new();
    for function in &program.functions {
        if function.yields.is_some()
            || !function.requires.is_empty()
            || !function.ensures.is_empty()
            || !scalar(&function.return_type)
            || !function.params.iter().all(|param| scalar(&param.ty))
        {
            return false;
        }
        pending.push(&function.body);
    }
    let mut seen = 0;
    while let Some(expression) = pending.pop() {
        seen += 1;
        if seen > MAX_EXPRESSIONS || !admitted(program, expression) {
            return false;
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    true
}

fn admitted(program: &ResolvedProgram, expression: &ResolvedExpr) -> bool {
    let view = |id: &str| {
        id == crate::byte_ops::STRING_AS_STR_ID || id == crate::byte_ops::STR_AS_BYTES_ID
    };
    matches!(
        expression.ty,
        T::Unit | T::I64 | T::Bool | T::Usize | T::String | T::Str | T::SliceU8
    ) && match &expression.kind {
        E::Int(_) | E::Bool(_) | E::String(_) | E::Binary { .. } | E::LiteralFormat { .. } => true,
        E::Place(place) => place.projections.is_empty(),
        E::BorrowPlace { operation, place } => {
            view(operation.as_str()) && place.projections.is_empty()
        }
        E::Block { statements, .. } => statements.iter().all(|statement| {
            matches!(
                statement,
                ResolvedStatement::Let { mutable: false, .. }
                    | ResolvedStatement::CopyDiscard { .. }
            )
        }),
        E::Call {
            callee,
            type_arguments,
            instance: None,
            ..
        } => {
            type_arguments.is_empty()
                && (callee.as_str() == crate::host_io_ops::STDOUT_WRITE_ID
                    || view(callee.as_str())
                    // The println lowering appends a newline to formatted text.
                    || callee.as_str() == crate::string_ops::CONCAT_ID
                    || callee.as_str() == crate::string_ops::FROM_STR_ID
                    || program
                        .functions
                        .iter()
                        .any(|function| function.id == *callee))
        }
        // Repeated prints become appends.
        E::HostCommandCall(call) => call.operation == ResolvedHostCommandOperation::StdoutAppend,
        _ => false,
    }
}

/// Statements that do nothing for an eligible program, and helpers whose copies
/// in every caller cost more to compile than a call. Each pattern holds a line
/// break, which the text of a program never does (`native_output_stream`).
const REPLACEMENTS: [(&str, &str); 3] = [
    // Recording and reporting a failure happens at most once in a run.
    (
        "static inline bool spx_status_arena_push(\n",
        "static __attribute__((unused, cold, noinline)) bool spx_status_arena_push(\n",
    ),
    (
        "static __attribute__((unused)) int spx_public_failure(\n",
        "static __attribute__((unused, cold, noinline)) int spx_public_failure(\n",
    ),
    // Every printed line checks its view twice.
    (
        "static __attribute__((unused)) void spx_str_require_valid(spx_str_v1 value) {\n",
        "static __attribute__((unused, noinline)) void spx_str_require_valid(spx_str_v1 value) {\n",
    ),
];

/// `source` without the runtime functions that no other code names. Only the
/// text before the first function of the program is cut. Everything there that
/// is not plainly a static function definition stays, and counts as a use.
fn without_unreached(source: &str) -> Option<String> {
    // The lexical reachability walk cannot see identifiers manufactured by
    // preprocessing or named in an assembler/alias string. Keep the whole
    // runtime if any such spelling could affect this translation unit.
    if [
        "##", "\\\n", "\\\r\n", "??", "__asm", "asm(", "asm (", "alias", "dlsym",
    ]
    .iter()
    .any(|pattern| source.contains(pattern))
    {
        return None;
    }
    let first = source.find("spx_decl_")?;
    let boundary = source[..first].rfind('\n')? + 1;
    let (runtime, program) = source.split_at(boundary);

    let mut functions = Vec::new();
    let mut pending = vec![program];
    let (mut at, mut kept) = (0, 0);
    while at < runtime.len() {
        let rest = &runtime[at..];
        if let Some((name, length)) = static_function(rest) {
            pending.push(&runtime[kept..at]);
            functions.push((name, at..at + length));
            at += length;
            kept = at;
        } else {
            at += rest.find('\n').map_or(rest.len(), |end| end + 1);
        }
    }
    pending.push(&runtime[kept..]);

    let mut unreached: HashMap<&str, Vec<&str>> = HashMap::new();
    for (name, range) in &functions {
        unreached
            .entry(*name)
            .or_default()
            .push(&runtime[range.clone()]);
    }
    while let Some(text) = pending.pop() {
        each_word(text, |word| {
            if let Some(bodies) = unreached.remove(word) {
                pending.extend(bodies);
            }
        });
    }

    let mut output = String::with_capacity(source.len());
    let mut kept = 0;
    for (name, range) in functions {
        if unreached.contains_key(name) {
            output.push_str(&runtime[kept..range.start]);
            kept = range.end;
        }
    }
    output.push_str(&runtime[kept..]);
    output.push_str(program);
    Some(output)
}

/// The name and length of the static function definition that `text` starts
/// with. The runtime closes a function, and nothing inside one, in column 0.
fn static_function(text: &str) -> Option<(&str, usize)> {
    if !text.starts_with("static ") {
        return None;
    }
    let open = text.find(['{', ';'])?;
    if !text[open..].starts_with("{\n") {
        return None;
    }
    let header = text[..open].trim_end();
    if !header.ends_with(')') || header.contains(['#', '=', '"']) {
        return None;
    }
    let mut depth = 0usize;
    let parameters = header.char_indices().rev().find_map(|(at, character)| {
        match character {
            ')' => depth += 1,
            '(' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(at)
    })?;
    let before = &header[..parameters];
    let start = before
        .rfind(|character: char| !is_word(character))
        .map_or(0, |at| at + 1);
    let name = &before[start..];
    let end = open + text[open..].find("\n}\n")? + "\n}\n".len();
    (!name.is_empty()).then_some((name, end))
}

fn is_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

/// Visit the words of C code. Comments and literals are not code: a program may
/// print the name of a helper, which must not keep an uncalled one.
fn each_word<'a>(text: &'a str, mut visit: impl FnMut(&'a str)) {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        if rest.starts_with(b"/*") {
            at = text[at + 2..]
                .find("*/")
                .map_or(bytes.len(), |end| at + 2 + end + 2);
        } else if rest.starts_with(b"//") {
            at = text[at..].find('\n').map_or(bytes.len(), |end| at + end);
        } else if matches!(bytes[at], b'"' | b'\'') {
            let quote = bytes[at];
            at += 1;
            // A literal ends on its line, so a stray quote hides at most that.
            while at < bytes.len() && bytes[at] != quote && bytes[at] != b'\n' {
                at += if bytes[at] == b'\\' { 2 } else { 1 };
            }
            at += 1;
        } else if is_word(char::from(bytes[at])) {
            let start = at;
            while at < bytes.len() && is_word(char::from(bytes[at])) {
                at += 1;
            }
            visit(&text[start..at]);
        } else {
            at += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_code_keeps_a_runtime_function() {
        let function = |name: &str, body: &str| {
            format!(
                "static __attribute__((unused)) int {name}(\n    int a\n) {{\n    {body}\n}}\n\n"
            )
        };
        let source = [
            "#define CALL spx_macro(1)\nstatic int spx_data[] = {\n    1\n};\n".to_owned(),
            function("spx_deep", "return a;"),
            function("spx_used", "return spx_deep(a); /* spx_comment */"),
            function("spx_macro", "return '\"' + a;"),
            function("spx_comment", "return a;"),
            function("spx_loop", "return spx_loop(a);"),
            function("spx_printed", "return a;"),
            "static int spx_decl_61(void);\nint main(void) {\n    puts(\"\\\"spx_printed\");\n    return spx_used(1);\n}\n".to_owned(),
        ]
        .concat();
        let small = without_unreached(&source).unwrap();
        for name in ["spx_data", "spx_deep", "spx_used", "spx_macro"] {
            assert!(small.contains(&format!("int {name}")), "{name}");
        }
        for name in ["spx_comment", "spx_loop", "spx_printed"] {
            assert!(!small.contains(&format!("int {name}")), "{name}");
        }
        assert!(small.ends_with(&source[source.find("static int spx_decl_").unwrap()..]));
        assert!(without_unreached("int main(void) { return 0; }\n").is_none());
    }

    #[test]
    fn preprocessing_and_assembler_names_keep_the_complete_runtime() {
        for spelling in [
            "#define JOIN(a,b) a ## b\n",
            "#define CALL spx_\\\nhelper\n",
            "static int f(void) __attribute__((alias(\"spx_helper\")));\n",
            "__asm__(\"spx_helper\");\n",
        ] {
            let source = format!("{spelling}static int spx_decl_0(void);\n");
            assert!(without_unreached(&source).is_none(), "{spelling}");
        }
    }
}
