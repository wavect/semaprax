//! The form to write for refusals that named none, and wordings that the
//! language outgrew (#3029, fifth probe).
//!
//! Both verifiers raise these rows with the same text, so they are settled
//! here, once, after either. Nothing is accepted or refused differently,
//! except that a `for` over a value which was itself refused is not refused
//! a second time.

use crate::ast::program_source::ProgramSource;
use crate::ast::{Expr, ExprKind, Span};
use crate::diagnostic::Diagnostic;

const FOR_OLD: &str =
    "for traversal requires a simple immutable binding of exact Vec<T> for a Copy scalar T";
const FOR_NEW: &str =
    "`for` runs over a vector, a text or a map that a name holds, or over a range `a..b`";
/// The effects that the parser writes where a file leaves them out
/// (`parser::implied_output`): a set of only these may not be in the text.
const IMPLIED: [&str; 2] = ["process.stdout.write", "process.stderr.write"];

/// What `read` says of the expression at `span`, if the program has one.
fn at<T>(program: &dyn ProgramSource, span: Span, read: impl Fn(&Expr) -> Option<T>) -> Option<T> {
    let mut found = None;
    for function in program.functions().iter() {
        if function.span.start > span.start || function.span.end < span.end {
            continue;
        }
        function.body.visit_all_nodes(&mut |expression| {
            if found.is_none() && expression.span == span {
                found = read(expression);
            }
        });
    }
    found
}

/// `replace `uses { old }` with `uses { new }`` where `old` may be a set that
/// the parser wrote: say the set to write, which is right for both.
fn written_set(help: &str, keyword: &str, where_: &str) -> Option<String> {
    let open = format!("replace `{keyword} {{ ");
    let start = help.find(&open)?;
    let old_end = start + open.len() + help[start + open.len()..].find(" }`")?;
    let old = &help[start + open.len()..old_end];
    if !old.split(", ").all(|effect| IMPLIED.contains(&effect)) {
        return None;
    }
    let with = format!(" }}` with `{keyword} {{ ");
    let rest = help[old_end..].strip_prefix(with.as_str())?;
    let new = &rest[..rest.find(" }`")?];
    let end = old_end + with.len() + new.len() + " }`".len();
    Some(format!(
        "{}write `{keyword} {{ {new} }}` {where_}, in place of a `{keyword}` line that is there{}",
        &help[..start],
        &help[end..]
    ))
}

/// An operator between an `i64` and a `usize`: a length, an index or a
/// `1usize` on one side and a count on the other. The row had no help, and
/// the conversions are not in the first pages a newcomer reads.
fn mixed_integer_help(program: &dyn ProgramSource, span: Span) -> Option<String> {
    let (function, around) = crate::typed_holes::locate(program, span.start, span.end)?;
    let bindings = crate::typed_holes::lexical_bindings(program, function, around);
    let declared = |name: &str| {
        (bindings.iter().rev())
            .find(|(bound, _, _)| bound == name)
            .and_then(|(_, ty, _)| ty.clone())
    };
    // `Some(true)`: a `usize` for certain; `Some(false)`: an `i64`, or a name
    // whose type the text does not state.
    let side = |value: &Expr| match &value.kind {
        ExprKind::Usize(_) => Some(true),
        ExprKind::Call { name, .. }
            if name == "args_len" || name == "byte_len" || name.starts_with("vec_len") =>
        {
            Some(true)
        }
        ExprKind::Int(_) => Some(false),
        ExprKind::Call { name, .. } if name == "string_len" => Some(false),
        ExprKind::Var(name) => match declared(name).as_deref() {
            Some("usize") => Some(true),
            Some("i64") | None => Some(false),
            Some(_) => None,
        },
        _ => None,
    };
    let named = |value: &Expr| match &value.kind {
        ExprKind::Var(name) => name.clone(),
        _ => "x".to_owned(),
    };
    at(program, span, |values| {
        let ExprKind::Binary { left, right, .. } = &values.kind else {
            return None;
        };
        let (count, size) = match (side(left)?, side(right)?) {
            (false, true) => (left, right),
            (true, false) => (right, left),
            _ => return None,
        };
        let (count, size) = (named(count), named(size));
        Some(format!(
            "one side is an `i64` and the other a `usize`: lengths, indexes and `1usize` are \
             `usize`, and a plain `1` beside them is read as one. Convert a side: \
             `usize_from_i64({count})`, which fails for a negative value, or \
             `i64_from_usize({size})`; `{count} as usize` does the same where the type of \
             `{count}` is written, as in `let {count}: i64 = …;`"
        ))
    })
}

/// Where `name` was last passed by value before `span`, in the function
/// that holds it. The verifier keeps that a text was moved and not where, so
/// this reads the body: a call that only reads the text is left out where
/// that is known.
fn last_given(program: &dyn ProgramSource, span: Span, name: &str) -> Option<Span> {
    const READS: [&str; 4] = [
        "string_as_str",
        "string_len",
        "string_len_chars",
        "string_eq",
    ];
    let (function, _) = crate::typed_holes::locate(program, span.start, span.end)?;
    let functions = program.functions();
    let mut found: Option<Span> = None;
    function.body.visit_all_nodes(&mut |node| {
        let ExprKind::Call {
            name: callee, args, ..
        } = &node.kind
        else {
            return;
        };
        if READS.contains(&callee.as_str()) {
            return;
        }
        let declared = functions.iter().find(|other| &other.name == callee);
        for (index, arg) in args.iter().enumerate() {
            let given = matches!(&arg.kind, ExprKind::Var(passed) if passed == name);
            let borrowed = (declared.and_then(|other| other.params.get(index)))
                .is_some_and(|param| param.mode == crate::ast::ParamMode::Borrow);
            let earlier = arg.span.start < span.start;
            let later = found.is_none_or(|held| held.start < arg.span.start);
            if given && !borrowed && earlier && later {
                found = Some(arg.span);
            }
        }
    });
    found
}

pub(super) fn settle(program: &dyn ProgramSource, diagnostics: &mut Vec<Diagnostic>) {
    // A `for` over a value that was refused has nothing to run over.
    let refused: Vec<Span> = (diagnostics.iter())
        .filter(|row| row.severity.is_error() && row.message != FOR_OLD)
        .filter_map(|row| row.span)
        .collect();
    diagnostics.retain(|row| {
        let Some(span) = row.span.filter(|_| row.message == FOR_OLD) else {
            return true;
        };
        !(refused.iter()).any(|other| other.start >= span.start && other.end <= span.end)
    });
    // An operator that holds a refused call has an operand without a type.
    // The text spellings write such operators around a value (`{:.1}` in
    // `string_format` compares it), so the row can point at source that has
    // no operator at all: the refused call is the one edit.
    let unknown: Vec<usize> = (diagnostics.iter())
        .filter(|row| row.code == "SPX-T203")
        .filter_map(|row| Some(row.span?.start))
        .collect();
    diagnostics.retain(|row| {
        let Some(span) = row.span.filter(|_| row.code == "SPX-T208") else {
            return true;
        };
        !(unknown.iter()).any(|start| span.start <= *start && *start <= span.end)
    });
    for row in diagnostics.iter_mut() {
        let Some(span) = row.span else { continue };
        match row.code {
            "SPX-T284" if row.message == FOR_OLD => {
                row.message = FOR_NEW.into();
                if row.help.is_none() {
                    let named = at(program, span, |values| {
                        Some(matches!(values.kind, ExprKind::Var(_)))
                    });
                    row.help = Some(
                        if named == Some(false) {
                            "bind the value to a name first, `let items: Vec<T> = …;`, then \
                             write `for x in items { … }`; a count runs as `for i in 0..n { … }`"
                        } else {
                            "write `for x in items { … }` over a name that holds a vector, a \
                             text or a map; a count runs as `for i in 0..n { … }`, and a record \
                             has no items: name its fields"
                        }
                        .to_owned(),
                    );
                }
            }
            // Scalars and texts have methods (`c.is_digit()`, `x.exp()`,
            // `s.trim()`), so the refusal is of this one name.
            "SPX-T203" if row.message.starts_with("method `") => {
                let renamed = (row.message.strip_prefix("method `"))
                    .and_then(|rest| rest.split_once("` requires a class receiver, found `"))
                    .and_then(|(method, found)| Some((method, found.strip_suffix('`')?)))
                    .map(|(method, found)| format!("`{found}` has no method `{method}`"));
                if let Some(renamed) = renamed {
                    row.message = renamed.into();
                    let rest = (row.help.as_deref())
                        .and_then(|help| help.strip_prefix("scalars have no methods; "))
                        .map(str::to_owned);
                    if let Some(rest) = rest {
                        row.help = Some(rest);
                    }
                }
            }
            "SPX-T208" if row.help.is_none() && row.message.ends_with("` expects i64 operands") => {
                row.help = mixed_integer_help(program, span);
            }
            "SPX-O101" if row.message == "String replacement starts with an unavailable owner" => {
                let name = (row.help.as_deref())
                    .and_then(|help| help.strip_prefix('`'))
                    .and_then(|rest| rest.split_once("` was moved before this assignment"))
                    .map(|(name, _)| name.to_owned());
                let given = name.and_then(|name| Some((last_given(program, span, &name)?, name)));
                if let (Some((given, name)), Some(help)) = (given, row.help.as_mut()) {
                    help.push_str(&format!(
                        "; `{name}` was last passed by value at line {}, column {}: a call \
                         that only reads the text takes `string_as_str({name})`",
                        given.line, given.column
                    ));
                }
            }
            "SPX-E101" | "SPX-E102" => {
                let Some(mut help) = row.help.clone() else {
                    continue;
                };
                if let Some(next) = written_set(
                    &help,
                    "uses",
                    "between the signature and `{` of the function",
                ) {
                    help = next;
                }
                if let Some(next) = written_set(&help, "permit", "below the `module` line") {
                    help = next;
                }
                row.help = Some(help);
            }
            _ => {}
        }
    }
}
