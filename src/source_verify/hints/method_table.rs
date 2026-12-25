//! One table of the method and function spellings that other languages use on
//! text, vectors and maps, each with the compiler-owned form that does the
//! work. The receiver helps of `hints` and `text_methods` keep their own
//! entries; this table answers where they had only "call a compiler-owned
//! function", and before a nearest-name guess such as `string_len` for
//! `text_lines`.

mod carriers;
mod forms;
mod sort_form;
mod vector_fields;
mod literal_push {
    //! A push that is certain to fail: `vec_push` onto a vector that a list
    //! literal built and that nothing gave room (#3020).
    //!
    //! A list literal has room for its elements only, and `vec_push` fails with
    //! `semaprax.vec.v1` code 1 when the capacity is used up. The statement
    //! `v.push(x);` reserves room first where the element has a reserve that
    //! every place admits (`parser::method_calls::growing_push`): a Copy scalar,
    //! a `string`, or a record of scalars and texts. Every other push onto a
    //! literal-built vector is the plain function, and the first one that runs
    //! fails. Such a program is refused here with the form to write, so that it
    //! does not verify and then fail.
    //!
    //! The rule is syntactic and certain. The list is the literal itself, as in
    //! `vec_push<i64>([1], 2)`, or a name whose only `let` holds a list literal
    //! and whose every assignment is `name = vec_push<T>(name, x);`. A name that
    //! is also reserved, cleared, replaced or bound in another way is left to the
    //! run.
    //!
    //! A function that hands a parameter to `vec_push` on every path fails the
    //! same way when a caller passes such a list, so it counts as a push there:
    //! `fn add(v: own Vec<i64>, x: i64) -> Vec<i64> { vec_push(v, x) }`. A push
    //! on one path only is left to the run, because the call may be right.

    use std::collections::BTreeMap;

    use crate::ast::program_source::ProgramSource;
    use crate::ast::{
        BinaryOp, Expr, ExprKind, Function, MatchPattern, ParamMode, RecordMatchFieldPattern, Span,
        Statement, Type,
    };
    use crate::diagnostic::Diagnostic;
    use crate::vec_ops::PUSH_NAME;

    /// What one function does with a name.
    #[derive(Default)]
    struct Uses {
        /// The element type of the literal of its `let`.
        literal: Option<Type>,
        /// That `let` is not `let mut`.
        fixed: bool,
        /// Bound or assigned in a way that may give it room.
        other: bool,
        /// The first push onto it, and the function that pushes.
        push: Option<(Span, String)>,
    }

    /// The parameters that a function hands to `vec_push` on every path, by
    /// function name. `vec_push` itself is the first entry.
    type Pushes = BTreeMap<String, Vec<usize>>;

    /// The names that `value` hands to a certain push.
    fn pushed<'a>(value: &'a Expr, pushes: &'a Pushes) -> impl Iterator<Item = &'a Expr> {
        let (args, indexes): (&[Expr], &[usize]) = match &value.kind {
            ExprKind::Call { name, args, .. } => (
                args.as_slice(),
                pushes
                    .get(name.as_str())
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
            ),
            _ => Default::default(),
        };
        indexes.iter().filter_map(move |index| args.get(*index))
    }

    /// The calls of `body` that every run of it reaches. `None` when it may
    /// leave early.
    fn certain_calls(body: &Expr) -> Option<Vec<&Expr>> {
        let mut calls = Vec::new();
        let mut open = vec![body];
        while let Some(node) = open.pop() {
            match &node.kind {
                ExprKind::LexicalExit { .. } | ExprKind::Try { .. } | ExprKind::Yield { .. } => {
                    return None
                }
                ExprKind::If { condition, .. } => {
                    if leaves_early(node) {
                        return None;
                    }
                    open.push(condition);
                }
                ExprKind::Match { scrutinee, .. } => {
                    if leaves_early(node) {
                        return None;
                    }
                    open.push(scrutinee);
                }
                ExprKind::Binary {
                    op: BinaryOp::And | BinaryOp::Or,
                    left,
                    ..
                } => open.push(left),
                ExprKind::Closure { .. } => {}
                ExprKind::Block { statements, tail } => {
                    for statement in statements {
                        if statement.child(1).is_some_and(leaves_early) {
                            return None;
                        }
                        open.extend(statement.child(0));
                    }
                    open.push(tail);
                }
                kind => {
                    if matches!(kind, ExprKind::Call { .. }) {
                        calls.push(node);
                    }
                    open.extend(node.children());
                }
            }
        }
        Some(calls)
    }

    fn leaves_early(value: &Expr) -> bool {
        let mut found = false;
        value.visit_all_nodes(&mut |node| {
            found |= matches!(
                node.kind,
                ExprKind::LexicalExit { .. } | ExprKind::Try { .. } | ExprKind::Yield { .. }
            );
        });
        found
    }

    /// `vec_push` and the functions of this module that are one for a
    /// parameter. A name declared twice, or imported, is left out.
    fn certain_pushes(program: &dyn ProgramSource) -> Pushes {
        let mut pushes = Pushes::from([(PUSH_NAME.to_owned(), vec![0])]);
        let functions = program.functions();
        let mut declared = BTreeMap::<&str, usize>::new();
        for function in functions.iter() {
            *declared.entry(function.name.as_str()).or_default() += 1;
        }
        let candidates: Vec<(&Function, Vec<&Expr>)> = functions
            .iter()
            .filter(|function| {
                declared[function.name.as_str()] == 1
                    && function
                        .params
                        .iter()
                        .any(|param| param.mode == ParamMode::Own)
                    && program
                        .module_uses()
                        .iter()
                        .all(|import| import.alias != function.name)
            })
            .filter_map(|function| Some((function, certain_calls(&function.body)?)))
            .collect();
        loop {
            let mut grown = false;
            for (function, calls) in &candidates {
                for (index, param) in function.params.iter().enumerate() {
                    let known = pushes
                        .get(&function.name)
                        .is_some_and(|indexes| indexes.contains(&index));
                    if known || param.mode != ParamMode::Own {
                        continue;
                    }
                    let certain = calls.iter().flat_map(|call| pushed(call, &pushes)).any(
                        |value| matches!(&value.kind, ExprKind::Var(name) if *name == param.name),
                    );
                    if certain {
                        pushes.entry(function.name.clone()).or_default().push(index);
                        grown = true;
                    }
                }
            }
            if !grown {
                return pushes;
            }
        }
    }

    /// Mark the names that `node` binds without a `let`.
    fn bound(uses: &mut BTreeMap<String, Uses>, node: &Expr) {
        let mut other = |name: &str| uses.entry(name.to_owned()).or_default().other = true;
        match &node.kind {
            ExprKind::Closure { params, .. } => params.iter().for_each(|param| other(&param.name)),
            ExprKind::Block { statements, .. } => {
                for statement in statements {
                    if let Statement::For { item, .. }
                    | Statement::ForBorrow { item, .. }
                    | Statement::ForOwn { item, .. } = statement
                    {
                        other(item);
                    }
                }
            }
            ExprKind::Match { arms, .. } => {
                for arm in arms {
                    match &arm.pattern {
                        MatchPattern::Binding { name, .. } => other(name),
                        MatchPattern::Variant { fields, .. } => {
                            fields.iter().for_each(|field| other(&field.binding));
                        }
                        MatchPattern::Record { fields, .. } => {
                            let mut open: Vec<_> = fields.iter().collect();
                            while let Some(field) = open.pop() {
                                match &field.pattern {
                                    RecordMatchFieldPattern::Binding { name, .. } => other(name),
                                    RecordMatchFieldPattern::Record { fields, .. } => {
                                        open.extend(fields);
                                    }
                                    RecordMatchFieldPattern::Wildcard { .. } => {}
                                }
                            }
                        }
                        // Literals and alternatives of cases without fields.
                        MatchPattern::Or { .. }
                        | MatchPattern::Literal { .. }
                        | MatchPattern::Wildcard { .. } => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn scalar(ty: &Type) -> bool {
        matches!(
            ty,
            Type::I64
                | Type::I32
                | Type::U8
                | Type::Usize
                | Type::F64
                | Type::F32
                | Type::Bool
                | Type::Char
        )
    }

    /// Whether `v.push(x);` certainly makes room on a vector of `element`. The
    /// parser also grows a vector of a record that the same file declares
    /// (`Parser::reserve_of`), which it reads from the tokens of that file. The
    /// types of a project hold the records of other files too, where it does not
    /// grow, so a record is told the declaration, which is right for both.
    fn grows(element: &Type) -> bool {
        *element == Type::String || scalar(element)
    }

    fn record(uses: &mut BTreeMap<String, Uses>, statement: &Statement, pushes: &Pushes) {
        match statement {
            Statement::Let {
                name,
                mutable,
                value,
                ..
            } => {
                let entry = uses.entry(name.clone()).or_default();
                match &value.kind {
                    ExprKind::VecConstructor { element, .. } if entry.literal.is_none() => {
                        entry.literal = Some(element.clone());
                        entry.fixed = !mutable;
                    }
                    _ => entry.other = true,
                }
            }
            Statement::Assign {
                name,
                field,
                value,
                span,
                ..
            } => {
                let entry = uses.entry(name.clone()).or_default();
                let itself =
                    |value: &Expr| matches!(&value.kind, ExprKind::Var(own) if own == name);
                match &value.kind {
                    // Refused as an assignment (`SPX-U101`): the push never runs.
                    _ if entry.fixed => entry.other = true,
                    ExprKind::Call { name: callee, .. }
                        if field.is_none() && pushed(value, pushes).any(itself) =>
                    {
                        entry.push.get_or_insert_with(|| (*span, callee.clone()));
                    }
                    _ => entry.other = true,
                }
            }
            _ => {}
        }
    }

    fn refusals(
        program: &dyn ProgramSource,
        body: &Expr,
        pushes: &Pushes,
        found: &mut Vec<Diagnostic>,
    ) {
        let mut uses = BTreeMap::new();
        body.visit_all_nodes(&mut |node| {
            bound(&mut uses, node);
            match &node.kind {
                ExprKind::Block { statements, .. } => {
                    for statement in statements {
                        record(&mut uses, statement, pushes);
                    }
                }
                ExprKind::Call { name: callee, .. } => {
                    for value in pushed(node, pushes) {
                        match &value.kind {
                            ExprKind::Var(name) => {
                                let entry: &mut Uses = uses.entry(name.clone()).or_default();
                                entry
                                    .push
                                    .get_or_insert_with(|| (node.span, callee.clone()));
                            }
                            ExprKind::VecConstructor { .. } => found.push(
                                crate::source_verify::diagnostics::error(
                                    program,
                                    "SPX-T281",
                                    format!(
                                        "a list literal has room for its elements only: this \
                                         `{callee}` fails when it runs"
                                    ),
                                    node.span,
                                )
                                .with_help(
                                    "write the element into the literal, or build the vector in a \
                                     name that grows: `let mut items: Vec<i64> = [1];` then \
                                     `items.push(2);`, with the element type of this list",
                                ),
                            ),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        });
        for (name, entry) in uses {
            let (Some(element), false, Some(push)) = (entry.literal, entry.other, entry.push)
            else {
                continue;
            };
            // No vector stores a variant, and the literal is refused for that.
            let variant = matches!(&element, Type::Named { name, .. }
                if program.types().iter().any(|item| item.name == *name
                    && matches!(item.kind, crate::ast::TypeDeclarationKind::Variant { .. })));
            if variant {
                continue;
            }
            let (push, callee) = push;
            let help = if callee != PUSH_NAME {
                format!(
                    "let `{callee}` make the room: in it, write `items.push(…);` for its `own` \
                     parameter `items` and return `items`; or give the vector room here, as \
                     `let mut {name}: Vec<{element}> = vec_with_capacity<{element}>(64usize);` does"
                )
            } else if grows(&element) {
                format!(
                    "write `{name}.push(…);`, which makes room as it goes; the function \
                 `vec_push` needs the room first, as `let mut {name}: Vec<{element}> = \
                 vec_with_capacity<{element}>(64usize);` gives it"
                )
            } else {
                format!(
                    "declare the room first and push every element: `let mut {name}: \
                 Vec<{element}> = vec_with_capacity<{element}>(64usize);` then \
                 `{name}.push(…);`, with a capacity up to 8192 that covers the most \
                 elements the vector will hold"
                )
            };
            found.push(
                crate::source_verify::diagnostics::error(
                    program,
                    "SPX-T281",
                    format!(
                        "`{name}` is built from a list literal, which has room for its elements \
                     only: this `{callee}` fails when it runs"
                    ),
                    push,
                )
                .with_help(help),
            );
        }
    }

    /// Add the refusal of this module for every function of `program`.
    pub(super) fn refuse(program: &dyn ProgramSource, diagnostics: &mut Vec<Diagnostic>) {
        let pushes = certain_pushes(program);
        for function in program.functions().iter() {
            refusals(program, &function.body, &pushes, diagnostics);
        }
    }
}

/// What the method is called on.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Receiver {
    Text,
    Vector,
    Map,
    Char,
}

/// The provided functions of `docs/TEXT-TOOLKIT-V1.md`, split and lines. The
/// parser reads `text.split(sep)` and `text.lines()` itself where the source
/// spells the receiver as text; these entries answer every other receiver and
/// the other spellings.
const SPLIT: &str = "write `string_split(text, sep)`, a `Vec<string>` of every field with the \
                     empty ones; `text.split(sep)` is the same call on a named text";
const WORDS: &str = "write `string_words(text)`, a `Vec<string>` of the parts between runs of \
                     whitespace, none of them empty; `text.words()` and \
                     `text.split_whitespace()` are the same call on a named text";
const LINES: &str = "write `string_lines(text)`, a `Vec<string>` of every line without its \
                     `\\n` or `\\r\\n`; `text.lines()` is the same call on a named text";
const PARSE: &str = "write `string_to_i64(text)`, an `Option<i64>` that is `None` unless the \
                     text is an optional `-` and digits only: `match string_to_i64(text) { \
                     Some(n) => n, None => fallback, }`; a decimal number is \
                     `string_to_f64(text)`";
const PARSE_F64: &str = "write `string_to_f64(text)`, an `Option<f64>` that is `None` unless the \
                         text is an optional `-`, digits, optionally `.` and digits, and optionally \
                         an exponent such as `e-5`: \
                         `match string_to_f64(text) { Some(x) => x, None => fallback, }`";
const MAP_KEYS: &str = "write `for (k, v) in m { … }`, `for k in m.keys() { … }` or `for v in \
                        m.values() { … }` over a named map, or `map_key_at(m, i)` and \
                        `map_value_at(m, i)` for `i < map_len(m)`";

/// Receiver, the spellings, and the form to write. `{T}` is the element type
/// of the vector.
const TABLE: &[(Receiver, &[&str], &str)] = &[
    (Receiver::Text, &["split"], SPLIT),
    (
        Receiver::Text,
        &["replace", "replace_all", "replaceAll"],
        "write `string_replace(text, from, to)`, which replaces every occurrence and reads \
         `text` without consuming it; `text.replace(from, to)` is the same call on a named text",
    ),
    (
        Receiver::Char,
        &["is_digit", "is_ascii_digit", "isdigit", "isDigit", "is_numeric"],
        "write `char_is_digit(c)`, true for `'0'` to `'9'`; `c.is_digit()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Char,
        &["is_alpha", "is_alphabetic", "is_ascii_alphabetic", "isalpha", "isLetter"],
        "write `char_is_alpha(c)`, true for an ASCII letter; `c.is_alpha()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Char,
        &["is_alnum", "is_alphanumeric", "is_ascii_alphanumeric", "isalnum", "isLetterOrDigit"],
        "write `char_is_alnum(c)`, true for an ASCII letter or digit; `c.is_alnum()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Char,
        &["is_whitespace", "is_ascii_whitespace", "isspace", "is_space", "isWhitespace"],
        "write `char_is_whitespace(c)`, true for a space or tab to carriage return; `c.is_whitespace()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Char,
        &["is_upper", "is_uppercase", "is_ascii_uppercase", "isupper", "isUpperCase"],
        "write `char_is_upper(c)`, true for `'A'` to `'Z'`; `c.is_upper()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Char,
        &["is_lower", "is_lowercase", "is_ascii_lowercase", "islower", "isLowerCase"],
        "write `char_is_lower(c)`, true for `'a'` to `'z'`; `c.is_lower()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Text,
        &["split_whitespace", "splitWhitespace", "words"],
        WORDS,
    ),
    (
        Receiver::Text,
        &["count", "count_of", "occurrences"],
        "write `string_count(text, part)`, how often `part` stands in `text` without overlap; \
         `text.count(part)` is the same call on a named text. The number of characters is \
         `string_len_chars(text)`",
    ),
    (
        Receiver::Text,
        &["repeat", "repeated", "times"],
        "write `string_repeat(text, count)`; `text.repeat(count)` is the same call on a named text",
    ),
    (
        Receiver::Text,
        &["pad_left", "pad_start", "padStart", "rjust", "lpad"],
        "write `string_pad_left(text, width, fill)`, which puts `fill` in front as often as it \
         fits into `width` characters",
    ),
    (
        Receiver::Text,
        &["pad_right", "pad_end", "padEnd", "ljust", "rpad"],
        "write `string_pad_right(text, width, fill)`, which puts `fill` behind as often as it \
         fits into `width` characters",
    ),
    (
        Receiver::Text,
        &[
            "parse",
            "parse_int",
            "parseInt",
            "parse_i64",
            "to_int",
            "to_i64",
            "atoi",
            "i64_parse",
            "i64_from_string",
        ],
        PARSE,
    ),
    (
        Receiver::Text,
        &[
            "parse_f64",
            "parse_float",
            "parseFloat",
            "to_f64",
            "to_float",
            "atof",
            "strtod",
            "f64_parse",
            "f64_from_string",
            "f64_from_str",
        ],
        PARSE_F64,
    ),
    (
        Receiver::Text,
        &["chars", "to_chars", "characters", "string_to_chars"],
        "write `for c in text { … }`, or `string_chars(text)` for a `Vec<char>`; `text.chars()` \
         is the same call on a named text",
    ),
    (
        Receiver::Text,
        &[
            "strip",
            "strip_chars",
            "trim_matches",
            "trim_start_matches",
            "trim_end_matches",
            "trim_left",
            "trim_right",
            "trim_chars",
            "trim_start",
            "trim_end",
            "lstrip",
            "rstrip",
            "ltrim",
            "rtrim",
        ],
        "write `string_trim(text)` for ASCII whitespace at both ends, or \
         `string_trim_chars(text, set)`, `string_trim_start(text, set)` and \
         `string_trim_end(text, set)`, which remove every character of `set` there",
    ),
    (
        Receiver::Vector,
        &["join"],
        "write `string_join(v, sep)` for a `Vec<string>`; `v.join(sep)` is the same call on a \
         named vector",
    ),
    (
        Receiver::Text,
        &["lines", "split_lines", "splitlines"],
        LINES,
    ),
    (
        Receiver::Vector,
        &["sort_by", "sort_by_key", "sorted_by", "sortBy"],
        "write `v = vec_sort_by<{T}>(v, \"field:asc\");` for a flat record, with `:desc` for the \
         other order and up to eight comma-separated keys; a vector of Copy scalars is `v = \
         vec_sort<{T}>(v);`",
    ),
    (
        Receiver::Vector,
        &["sort", "sorted"],
        "write the statement `v.sort();` on a `let mut` name for scalars and texts, or `v = \
         vec_sort_by<{T}>(v, \"field:asc\");` for a flat record",
    ),
    (
        Receiver::Vector,
        &["contains", "includes", "index_of", "indexOf", "find"],
        "`v.contains(x)` and `v.index_of(x)` search a named vector of `i64`, `f64`, `char` or \
         `string`; compare any other in a loop, as in `for x in v { if x == wanted { found = \
         true; } }`",
    ),
    (
        Receiver::Vector,
        &["reverse", "reversed"],
        "write `let turned = v.reverse();`, which takes a named vector of scalars or texts and \
         gives it back in the other order",
    ),
    (
        Receiver::Vector,
        &["sum"],
        "`v.sum()` adds up a named `Vec<i64>` or `Vec<f64>`; add any other in a loop, as in `for \
         x in v { total += x; }`",
    ),
    (
        Receiver::Vector,
        &["pop", "pop_back", "remove", "delete", "shift", "pop_front"],
        "no operation takes one element out: for a stack keep the length in `let mut top = \
         0usize;`, take `top -= 1usize;` then `v[top]`, and put `if top < v.len() { v[top] = x; } \
         else { v.push(x); }` then `top += 1usize;`; for a queue move a `usize` index forward",
    ),
    (
        Receiver::Vector,
        &["insert", "unshift", "push_front"],
        "a vector grows only at its end: `v = vec_push<{T}>(v, x);` on a `let mut` name",
    ),
    (
        Receiver::Vector,
        &["keys", "values", "iter", "enumerate", "rev", "into_iter"],
        "write `for x in v { … }`, `for (i, x) in v.enumerate() { … }` or `for x in v.rev() { … \
         }` over a named vector, or `for i in 0usize..vec_len<{T}>(v) { … }` with `v[i]`",
    ),
    (
        Receiver::Map,
        &["len", "length", "size", "count"],
        "write `map_len(m)`, a `usize`",
    ),
    (
        Receiver::Map,
        &["contains", "contains_key", "has", "includes", "has_key"],
        "write `map_has(m, key)`; `m.contains_key(key)` is the same call on a named map",
    ),
    (
        Receiver::Map,
        &["get", "at", "lookup"],
        "write `m[key]`, which fails when the key is missing, `map_get_or(m, key, fallback)`, or \
         `m.get(key)`, an `Option`, on a named map",
    ),
    (
        Receiver::Map,
        &["remove", "delete", "pop", "erase"],
        "write the statement `m.remove(key);` on a `let mut` name, which is `m = map_remove(m, \
         key);`; read `m[key]` before it to keep the value",
    ),
    (
        Receiver::Map,
        &["clear"],
        "there is no clear: declare a second map, `let mut fresh: Map<K, V> = map_new(8usize);`",
    ),
    (
        Receiver::Map,
        &["insert", "set", "put", "push"],
        "write `m[key] = value;` on a `let mut` name, or `m = map_set(m, key, value);`; `m = \
         map_add(m, key, n);` adds to an `i64` value and inserts a missing key",
    ),
    (
        Receiver::Map,
        &["keys", "values", "items", "entries", "iter"],
        MAP_KEYS,
    ),
];

/// The form to write for `receiver.method(…)`, with `element` for `{T}`.
pub(super) fn method(receiver: Receiver, method: &str, element: &str) -> Option<String> {
    TABLE
        .iter()
        .find(|(family, names, _)| *family == receiver && names.contains(&method))
        .map(|(_, _, form)| form.replace("{T}", element))
}

/// The help of a method call on a map.
pub(super) fn map_help(name: &str) -> String {
    match method(Receiver::Map, name, "") {
        Some(form) => format!("a map has no such method here; {form}"),
        None => "a map has no such method; call a compiler-owned `map_*` function with the map as \
                 its argument, such as `map_len(m)`, `map_has(m, key)` or `map_get_or(m, key, \
                 fallback)`"
            .to_owned(),
    }
}

/// An unknown function that spells one of the text entries, such as
/// `lines(text)`, `text_lines(text)` or `split(text, sep)`. A nearest-name
/// guess would offer `string_len`. `string_split` and `string_lines`
/// themselves never arrive here: the parser provides them.
pub(super) fn function(name: &str) -> Option<&'static str> {
    let bare = ["string_", "str_", "text_", "char_"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name);
    // `count(x)` alone is more likely a function that the file lacks.
    if name == "count" {
        return None;
    }
    TABLE
        .iter()
        .find(|(family, names, _)| {
            matches!(family, Receiver::Text | Receiver::Char) && names.contains(&bare)
        })
        .map(|(_, _, form)| *form)
}

/// `return;` in a function that has a result reads as a value named `return`.
pub(super) const BARE_RETURN: &str = "`return` needs the value here: write `return 42;`, or end \
                                      the function with the value as its last expression";

/// `string == str`: the two text types never compare with each other.
pub(super) const TEXT_EQUALITY: &str = "comparing `string` with `str`: copy the view with \
                                        `string_from_str(view)` to compare two `string` values, \
                                        or borrow the text with `string_as_str(name)` to compare \
                                        two `str` views";

/// The rows the verifier leaves for the whole list: an arity refusal gains
/// the signature it was measured against, a refused `string_format` field the
/// fields there are, and `println` is not reported as
/// unknown when its argument is itself refused, since the refusal of the
/// argument is the one edit to make.
pub(in crate::source_verify) fn settle(
    program: &dyn crate::ast::program_source::ProgramSource,
    diagnostics: &mut Vec<crate::diagnostic::Diagnostic>,
) {
    literal_push::refuse(program, diagnostics);
    drop_cascades(program, diagnostics);
    drop_transcript_cascade(program, diagnostics);
    forms::settle(program, diagnostics);
    sort_form::settle(program, diagnostics);
    vector_fields::settle(program, diagnostics);
    // A vector parameter without a mode is refused once, as `SPX-O001` with
    // its form; the reads of that parameter are not refused again.
    if diagnostics.iter().any(|row| row.code == "SPX-O001") {
        diagnostics.retain(|row| row.code != "SPX-O118");
    }
    let refused: Vec<(usize, usize)> = diagnostics
        .iter()
        .filter(|row| row.severity.is_error() && !is_unknown_println(row))
        .filter_map(|row| row.span.map(|span| (span.start, span.end)))
        .collect();
    diagnostics.retain(|row| {
        let Some(span) = row.span.filter(|_| is_unknown_println(row)) else {
            return true;
        };
        !refused
            .iter()
            .any(|(start, end)| span.start <= *start && *end <= span.end)
    });
    generic_operator_rows(program, diagnostics);
    attach_row_help(program, diagnostics);
    generic_vector_help(program, diagnostics);
    carriers::settle(program, diagnostics);
    for row in diagnostics.iter_mut() {
        if row.message.starts_with("resource parameter `") {
            if let Some(help) = parameter_mode_help(program, row) {
                row.help = Some(help);
            }
        }
    }
}

pub(in crate::source_verify) fn attach_row_help(
    program: &dyn crate::ast::program_source::ProgramSource,
    diagnostics: &mut [crate::diagnostic::Diagnostic],
) {
    for row in diagnostics.iter_mut() {
        if row.code == "SPX-T204" && row.help.is_none() {
            row.help = if row.message == FIELD_REFUSAL {
                Some(super::foreign_functions::FORMAT_FIELDS.to_owned())
            } else {
                arity_help(program, &row.message)
            };
        }
        if row.help.is_none() && row.message.starts_with(ROW_ESCAPES) {
            row.help = row_help(program, row);
        }
        if row.help.is_none() {
            row.help = ownership_help(&row.message)
                .or_else(|| forms::outcome_method_help(&row.message));
        }
    }
}

/// Both modes for a vector, map, record or variant parameter written without
/// one: reading leaves the value with the caller, taking moves it. A declared
/// `resource` keeps the help of the verifier.
fn parameter_mode_help(
    program: &dyn crate::ast::program_source::ProgramSource,
    row: &crate::diagnostic::Diagnostic,
) -> Option<String> {
    use crate::ast::{ParamMode, Type, TypeDeclarationKind};
    let span = row.span?;
    let functions = program.functions();
    let (function, param) = functions.iter().find_map(|function| {
        let param = function.params.iter().find(|param| {
            param.span.start == span.start
                && param.span.end == span.end
                && param.mode == ParamMode::Value
        })?;
        Some((function.name.clone(), param))
    })?;
    let Type::Named { name, .. } = &param.ty else {
        return None;
    };
    let data = matches!(name.as_str(), "Vec" | "Map")
        || program.types().iter().any(|declaration| {
            declaration.name == *name
                && matches!(
                    declaration.kind,
                    TypeDeclarationKind::Record { .. } | TypeDeclarationKind::Variant { .. }
                )
        });
    data.then(|| {
        format!(
            "write `{}: borrow {}` when `{function}` only reads it, so the caller keeps it and \
             may pass it again, or `{}: own {}` when `{function}` takes it or moves a part out \
             of it; the call stays the same",
            param.name, param.ty, param.name, param.ty
        )
    })
}

/// The body of a generic function is checked for each scalar, so an operator on
/// a `T` and another type is refused with the operand type of each of them. The
/// source has one operand type there, `T`, and one row says so.
fn generic_operator_rows(
    program: &dyn crate::ast::program_source::ProgramSource,
    diagnostics: &mut Vec<crate::diagnostic::Diagnostic>,
) {
    let mut mixed = Vec::new();
    for row in diagnostics.iter_mut() {
        // A suffix that fits one of the scalars is no help for `T`.
        let open = row.help.as_deref().is_none_or(|help| {
            help.starts_with("integer literals are `i64` unless suffixed; write `")
        });
        if row.code != "SPX-T208" || !open {
            continue;
        }
        let Some((message, help)) = generic_operator_help(program, row) else {
            continue;
        };
        row.help = Some(help);
        if let Some(message) = message {
            row.message = message.into();
            mixed.extend(row.span.map(|span| (span.start, span.end)));
        }
    }
    let mut seen = std::collections::HashSet::new();
    diagnostics.retain(|row| {
        let Some(place) = row.span.map(|span| (span.start, span.end)) else {
            return true;
        };
        row.code != "SPX-T208" || !mixed.contains(&place) || seen.insert(place)
    });
}

/// An operator on a value of the type parameter. Beside another type: the row
/// for `T` and the form that takes both operands as a `T`. Otherwise: which
/// scalar types lack the operator, and the form for one type.
fn generic_operator_help(
    program: &dyn crate::ast::program_source::ProgramSource,
    row: &crate::diagnostic::Diagnostic,
) -> Option<(Option<String>, String)> {
    use crate::ast::ExprKind;
    let (operator, expected) = row
        .message
        .strip_prefix("operator `")?
        .strip_suffix(" operands")?
        .split_once("` expects ")?;
    let lacking = match operator {
        "<" | "<=" | ">" | ">=" => "`bool` has",
        "+" | "-" | "*" | "/" => "`bool` and `char` have",
        "%" => "`bool`, `char`, `f32` and `f64` have",
        _ => return None,
    };
    let span = row.span?;
    let (function, around) = crate::typed_holes::locate(program, span.start, span.end)?;
    let mut read = Vec::new();
    around.visit_all_nodes(&mut |node| {
        if let ExprKind::Var(name) = &node.kind {
            if span.start <= node.span.start && node.span.end <= span.end {
                read.push(name.clone());
            }
        }
    });
    let bindings = crate::typed_holes::lexical_bindings(program, function, around);
    // A value of `T`, or a vector whose elements are.
    let held = |list: bool| {
        read.iter().find_map(|name| {
            let (_, ty, _) = bindings.iter().find(|(bound, _, _)| bound == name)?;
            let mut ty = ty.as_deref()?;
            if list {
                ty = ty.strip_prefix("Vec<")?.strip_suffix('>')?;
            }
            let parameter = function
                .type_parameters
                .iter()
                .find(|parameter| parameter.name == ty)?;
            let named = if list { "an element of " } else { "" };
            Some((format!("{named}`{name}`"), &parameter.name))
        })
    };
    let (value, parameter) = held(false).or_else(|| held(true))?;
    let whole = |name: &String| {
        bindings
            .iter()
            .any(|(bound, ty, _)| bound == name && ty.as_deref() == Some(parameter.as_str()))
    };
    if read.len() < 2 || !read.iter().all(whole) {
        let message = format!("operator `{operator}` expects `{parameter}` operands");
        let help = format!(
            "{value} has the generic type `{parameter}`, and `{operator}` needs a `{parameter}` on \
             both sides: a literal or an `i64` is not one, so take the other value as a parameter, \
             as in `fn above<{parameter}>(value: {parameter}, limit: {parameter})`"
        );
        return Some((Some(message), help));
    }
    if expected != "i64" {
        return None;
    }
    let example = if lacking == "`bool` has" {
        format!("fn larger(a: i64, b: i64) -> i64 {{ if a {operator} b {{ a }} else {{ b }} }}")
    } else {
        format!("fn combine(a: i64, b: i64) -> i64 {{ a {operator} b }}")
    };
    let help = format!(
        "{value} has the generic type `{parameter}`, and this body is checked for every scalar \
         type, of which {lacking} no `{operator}`: `==` and `!=` work on `{parameter}`; for \
         `{operator}` write the function once per type, as in `{example}`"
    );
    Some((None, help))
}

/// A vector of the type parameter without `borrow` or `own`: the forms that are
/// admitted, without the rows that the same parameter caused in the
/// checks of the body for each scalar type.
fn generic_vector_help(
    program: &dyn crate::ast::program_source::ProgramSource,
    diagnostics: &mut Vec<crate::diagnostic::Diagnostic>,
) {
    use crate::ast::{ParamMode, Type};
    let functions = program.functions();
    let mut helped = Vec::new();
    for row in diagnostics.iter_mut() {
        let Some(span) = row.span.filter(|_| {
            row.help.is_none()
                && row.message.starts_with("generic function `")
                && row.message.contains("` must use the direct-scalar profile")
        }) else {
            continue;
        };
        for function in functions.iter() {
            let Some(param) = function.params.iter().find(|param| {
                param.span.start == span.start
                    && param.span.end == span.end
                    && !matches!(param.mode, ParamMode::Own | ParamMode::Borrow)
            }) else {
                continue;
            };
            let Type::Named { name, arguments } = &param.ty else {
                continue;
            };
            let [Type::Named {
                name: element,
                arguments: none,
            }] = arguments.as_slice()
            else {
                continue;
            };
            if name != "Vec"
                || !none.is_empty()
                || !function
                    .type_parameters
                    .iter()
                    .any(|parameter| parameter.name == *element)
            {
                continue;
            }
            row.help = Some(format!(
                "a vector of `{element}` holds Copy scalars and is lent or handed over: write \
                 `{}: borrow Vec<{element}>` to read the vector of the caller in place, or \
                 `{}: own Vec<{element}>` to take it",
                param.name, param.name
            ));
            helped.push((
                format!(
                    "resource parameter `{}.{}` needs",
                    function.name, param.name
                ),
                function.body.span.start,
                function.body.span.end,
            ));
        }
    }
    diagnostics.retain(|row| {
        !helped.iter().any(|(mode, start, end)| {
            row.message.starts_with(mode.as_str())
                || (row
                    .message
                    .starts_with("borrowed Vec requires a named carrier")
                    && row
                        .span
                        .is_some_and(|span| *start <= span.start && span.end <= *end))
        })
    });
}

/// The form to write for three ownership refusals that ordinary programs
/// reach and whose messages name the compiler's own terms. Each form was run
/// on the interpreter and natively (2026-12-23).
fn ownership_help(message: &str) -> Option<String> {
    if message.contains("a lexical byte view") {
        return Some(
            "a `str` from `string_as_str(name)` or read from a `Vec<string>`, as in `let first \
             = items[0];`, and a slice of bytes are views into their owner, and this statement \
             changes the owner while the view is still used: copy a text where it is read, \
             `let first = string_from_str(items[0]);`"
                .to_owned(),
        );
    }
    if message.starts_with("borrowed Vec requires a named carrier") {
        return Some(
            "a vector is lent from a name: bind it first, `let items: Vec<i64> = …;`, and \
             pass or read `items`"
                .to_owned(),
        );
    }
    if message.starts_with("a match in a loop body needs a Copy scalar") {
        return Some(
            "make the value in the loop and consume it with `match own`; for any other payload \
             move the call and its `match` into a function that returns a number or a text, and \
             call that in the loop, as in `total += show(text);`"
                .to_owned(),
        );
    }
    let changed = message.strip_prefix("ownership of `")?;
    let name = changed
        .strip_suffix("` changes inside a while loop, which is not yet admitted")
        .or_else(|| {
            changed.strip_suffix("` changes inside a for loop, which is not yet admitted")
        })?;
    Some(format!(
        "the loop would give `{name}` away in its first pass: for a text declare the parameter \
         `{name}: borrow str` and join a copy, `out = out + string_from_str({name});`, or copy an \
         owned text with `string_from_str(string_as_str({name}))`"
    ))
}

/// A `string_format` template with a field it does not take.
const FIELD_REFUSAL: &str = crate::literal_format::ScanError::InvalidBrace.message();

fn is_unknown_println(row: &crate::diagnostic::Diagnostic) -> bool {
    row.code == "SPX-T203" && row.message == super::PRINTLN_MESSAGE
}

/// The signature of the function an arity refusal names, as a hole report
/// shows it; a method or an unlisted name gains nothing.
fn arity_help(
    program: &dyn crate::ast::program_source::ProgramSource,
    message: &str,
) -> Option<String> {
    let (name, rest) = message.strip_prefix('`')?.split_once('`')?;
    if !rest.starts_with(" expects ") {
        return None;
    }
    let functions = program.functions();
    let declared = functions.iter().find(|function| function.name == name);
    crate::name_suggestions::function_line(name, declared)
        .map(|line| format!("pass the arguments of its signature:\n    {line}"))
}

/// How the refusal of a whole `for` row starts.
const ROW_ESCAPES: &str = "record traversal row cannot escape";
/// The field types a record literal may copy out of a row.
const COPY_SCALARS: &[&str] = &["i64", "i32", "u8", "usize", "bool", "char", "f64", "f32"];

/// The rows that only follow from a `let` whose value was refused. Such a
/// binding holds nothing, so a row at a read of it, a `println` or text
/// spelling that reads it, a `for` over it and the item of that loop are
/// refused for that alone. Each of these rows disappears with the first one;
/// the refused value keeps its row, so the program stays refused.
/// `SPX-T269` beside an `SPX-E102` of the same function is not reported: the
/// transcript of a function is not measured before its effects are declared,
/// and the missing effect is the one edit to make.
fn drop_transcript_cascade(
    program: &dyn crate::ast::program_source::ProgramSource,
    diagnostics: &mut Vec<crate::diagnostic::Diagnostic>,
) {
    if !diagnostics.iter().any(|row| row.code == "SPX-E102") {
        return;
    }
    // A refusal belongs to the first function that ends behind its start.
    let ends: Vec<usize> = (program.functions().iter())
        .map(|function| function.span.end)
        .collect();
    let owner = |row: &crate::diagnostic::Diagnostic| {
        // A refusal of the whole file has no place.
        let span = row.span.filter(|span| span.end > 0)?;
        ends.iter().copied().filter(|end| *end >= span.start).min()
    };
    let refused: Vec<usize> = (diagnostics.iter())
        .filter(|row| row.code == "SPX-E102")
        .filter_map(&owner)
        .collect();
    diagnostics.retain(|row| {
        row.code != "SPX-T269" || owner(row).is_none_or(|function| !refused.contains(&function))
    });
}

fn drop_cascades(
    program: &dyn crate::ast::program_source::ProgramSource,
    diagnostics: &mut Vec<crate::diagnostic::Diagnostic>,
) {
    use crate::ast::{Expr, ExprKind, LetSyntax, Statement, TypeDeclarationKind};
    let errors: Vec<(usize, usize)> = diagnostics
        .iter()
        // A refused annotation still has a typed initializer. Its later
        // reads can have independent type, ownership and interop errors.
        .filter(|row| row.severity.is_error() && !matches!(row.code, "SPX-T232" | "SPX-T262"))
        .filter_map(|row| row.span.map(|span| (span.start, span.end)))
        .collect();
    if errors.is_empty() || diagnostics.len() < 2 {
        return;
    }
    // The reads of a refused binding, the calls that read one, and the loops
    // over one: the bytes of the statement, of its body, and the item.
    let mut read_at: Vec<(usize, usize)> = Vec::new();
    let mut calls: Vec<(usize, usize)> = Vec::new();
    let mut loops: Vec<(usize, usize, usize, usize, String)> = Vec::new();
    let mut scan = |root: &Expr| {
        // Name, and the bytes from the end of the `let` to the end of its block.
        let mut refused: Vec<(String, usize, usize)> = Vec::new();
        root.visit_all_nodes(&mut |node| {
            let ExprKind::Block { statements, .. } = &node.kind else {
                return;
            };
            for statement in statements {
                if let Statement::Let {
                    syntax: LetSyntax::Authored,
                    name,
                    value,
                    span,
                    ..
                } = statement
                {
                    let inside = errors
                        .iter()
                        .any(|(start, end)| value.span.start <= *start && *end <= value.span.end);
                    if inside {
                        refused.push((name.clone(), span.end, node.span.end));
                    }
                }
            }
        });
        if refused.is_empty() {
            return;
        }
        let reads = |read: &Expr| {
            matches!(&read.kind, ExprKind::Var(name) if refused.iter().any(|(held, from, until)| {
                held == name && *from <= read.span.start && read.span.end <= *until
            }))
        };
        root.visit_all_nodes(&mut |node| match &node.kind {
            ExprKind::Var(_) => {
                if reads(node) {
                    read_at.push((node.span.start, node.span.end));
                }
            }
            ExprKind::Call { name, args, .. } => {
                let spelling =
                    name == "println" || super::text_methods::spelling_help(name).is_some();
                if spelling && args.iter().any(&reads) {
                    calls.push((node.span.start, node.span.end));
                }
            }
            ExprKind::Block { statements, .. } => {
                for statement in statements {
                    // An assignment to a refused binding names it like a read.
                    if let Statement::Assign {
                        name, name_span, ..
                    } = statement
                    {
                        if refused.iter().any(|(held, from, until)| {
                            held == name && *from <= name_span.start && name_span.end <= *until
                        }) {
                            read_at.push((name_span.start, name_span.end));
                        }
                    }
                    if let Statement::For {
                        item,
                        values,
                        body,
                        span,
                        ..
                    } = statement
                    {
                        if reads(values) {
                            loops.push((
                                span.start,
                                span.end,
                                body.span.start,
                                body.span.end,
                                item.clone(),
                            ));
                        }
                    }
                }
            }
            _ => {}
        });
    };
    for function in program.functions().iter() {
        scan(&function.body);
    }
    for declaration in program.types().iter() {
        if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
            for method in methods {
                scan(&method.body);
            }
        }
    }
    if read_at.is_empty() {
        return;
    }
    diagnostics.retain(|row| {
        let Some(span) = row.span.filter(|_| row.severity.is_error()) else {
            return true;
        };
        if row.code.starts_with("SPX-O") || row.code == "SPX-B107" {
            return true;
        }
        if read_at.contains(&(span.start, span.end))
            || (row.code == "SPX-T203" && calls.contains(&(span.start, span.end)))
        {
            return false;
        }
        let item = row
            .message
            .strip_prefix("unknown value `")
            .and_then(|rest| rest.split_once('`'))
            .map(|(name, _)| name);
        !loops
            .iter()
            .any(|(start, end, body_start, body_end, held)| {
                (row.code == "SPX-T284" && *start <= span.start && span.end <= *end)
                    || (item == Some(held.as_str())
                        && *body_start <= span.start
                        && span.end <= *body_end)
            })
    });
}

/// What to write where a whole row of `for row in rows` was read: the fields,
/// or for a record of Copy scalars the copy a record literal builds.
fn row_help(
    program: &dyn crate::ast::program_source::ProgramSource,
    row: &crate::diagnostic::Diagnostic,
) -> Option<String> {
    use crate::ast::{ExprKind, Statement, TypeDeclarationKind};
    let span = row.span?;
    let (function, read) = crate::typed_holes::locate(program, span.start, span.end)?;
    // A generated call around the row has its bytes; the name is inside.
    let mut item = None;
    read.visit_all_nodes(&mut |node| {
        if let ExprKind::Var(name) = &node.kind {
            if node.span.start == span.start && node.span.end == span.end {
                item = Some(name.clone());
            }
        }
    });
    let item = &item?;
    // The innermost loop of this item around the read names the vector.
    let mut source = None;
    function.body.visit_all_nodes(&mut |node| {
        let ExprKind::Block { statements, .. } = &node.kind else {
            return;
        };
        for statement in statements {
            if let Statement::For {
                item: held,
                values,
                body,
                ..
            }
            | Statement::ForBorrow {
                item: held,
                values,
                body,
                ..
            } = statement
            {
                if held == item && body.span.start <= span.start && span.end <= body.span.end {
                    if let ExprKind::Var(vector) = &values.kind {
                        source = Some(vector.clone());
                    }
                }
            }
        }
    });
    let source = source?;
    let bindings = crate::typed_holes::lexical_bindings(program, function, read);
    let (_, ty, _) = bindings.iter().find(|(name, _, _)| *name == source)?;
    let record = ty.as_deref()?.strip_prefix("Vec<")?.strip_suffix('>')?;
    let declaration = program
        .types()
        .iter()
        .find(|declaration| declaration.name == record)?;
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return None;
    };
    if fields.is_empty() {
        return None;
    }
    let copy = fields
        .iter()
        .all(|field| COPY_SCALARS.contains(&field.ty.to_string().as_str()));
    Some(if copy {
        let copied = fields
            .iter()
            .map(|field| format!("{}: {item}.{}", field.name, field.name))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "a row is read in place and is not a value: pass the fields the call needs, or \
             the copy `{record} {{ {copied} }}`"
        )
    } else {
        let (vectors, read): (Vec<_>, Vec<_>) = fields.iter().partition(|field| {
            crate::source_verify::declared_type::owned_leaf_collection::is_vector(&field.ty)
        });
        if let Some(vector) = vectors.first().map(|field| &field.name) {
            return Some(format!(
                "a loop lends the scalars and texts of a row, not a vector in it: write \
                 `for i in 0usize..vec_len<{record}>({source}) {{ let {item} = \
                 vec_clone_at<{record}>({source}, i); … {item}.{vector} … }}`"
            ));
        }
        let read = read
            .iter()
            .map(|field| format!("`{item}.{}`", field.name))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "a row is read in place and is not a value: pass the fields the call needs \
             ({read}); a text field goes to a `borrow str` parameter"
        )
    })
}
