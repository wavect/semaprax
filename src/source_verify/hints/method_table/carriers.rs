//! A `Box` or `Iter` where the verifier has no carrier for it: the type `Box` in
//! a file that calls no box operation, and a carrier of a type parameter that a
//! generic function borrows.
use crate::ast::program_source::ProgramSource;
use crate::ast::{ParamMode, Type};
use crate::diagnostic::Diagnostic;

pub(super) fn settle(program: &dyn ProgramSource, diagnostics: &mut Vec<Diagnostic>) {
    let at = |row: &Diagnostic| row.span.map(|span| (span.start, span.end));
    let mut borrowed = Vec::new();
    for row in diagnostics
        .iter_mut()
        .filter(|row| row.code == "SPX-T224" && row.help.is_none())
    {
        if let Some(help) = borrowed_help(program, row) {
            row.help = Some(help);
            borrowed.extend(at(row));
        }
    }
    let mut unknown = Vec::new();
    for row in diagnostics.iter_mut().filter(|row| {
        row.message == "unknown type `Box`"
            || row.message == "`Box` is not an in-scope type parameter"
    }) {
        row.message = "the type `Box` is known only in a file that calls `box_new`, `box_get` or \
             `box_into_inner`"
            .into();
        row.help = Some(
            "make a box with `let item = box_new<i64>(4);` and read it with \
             `box_get<i64>(item)`"
                .to_owned(),
        );
        unknown.extend(at(row));
    }
    if borrowed.is_empty() && unknown.is_empty() {
        return;
    }
    diagnostics.retain(|row| {
        let Some(place) = at(row) else { return true };
        // An unknown type has no ownership mode to be wrong about, and the
        // refusal of the borrow is the one edit to make.
        !(row.code == "SPX-O002" && row.message.contains("`Box<") && unknown.contains(&place)
            || matches!(row.code, "SPX-T001" | "SPX-T220") && borrowed.contains(&place))
    });
}

/// The forms to write for `item: borrow Box<T>` in a generic function.
fn borrowed_help(program: &dyn ProgramSource, row: &Diagnostic) -> Option<String> {
    let span = row.span?;
    program.functions().iter().find_map(|function| {
        let param = function.params.iter().find(|param| {
            param.span.start == span.start
                && param.span.end == span.end
                && param.mode == ParamMode::Borrow
        })?;
        let Type::Named { name, arguments } = &param.ty else {
            return None;
        };
        let [Type::Named {
            name: element,
            arguments: none,
        }] = arguments.as_slice()
        else {
            return None;
        };
        (matches!(name.as_str(), "Box" | "Iter")
            && none.is_empty()
            && function
                .type_parameters
                .iter()
                .any(|parameter| parameter.name == *element))
        .then(|| {
            format!(
                "a generic function borrows only a `Vec<{element}>`: write `{}: own \
                 {name}<{element}>` to take the value, or write the function for one type, as \
                 in `{}: borrow {name}<i64>`",
                param.name, param.name
            )
        })
    })
}
