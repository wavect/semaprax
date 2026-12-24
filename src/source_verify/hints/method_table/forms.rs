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
