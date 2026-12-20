use super::{repair_delta_error, Diagnostic, Path, Program};
use crate::{format, parse_with_comments};

// The edited text has the correct offsets after insertion. The independently
// edited AST still carries the original offsets, so use it only as a semantic
// oracle and never attach comments at those positions.
pub(super) fn validate_candidate(
    edited: &str,
    path: &Path,
    expected: &Program,
) -> Result<(Program, String), Vec<Diagnostic>> {
    let (program, comments) = parse_with_comments(edited, path).map_err(|error| vec![error])?;
    let semantic = format::canonical(expected);
    if format::canonical(&program) != semantic {
        return Err(vec![repair_delta_error(
            "assign-function-id did not produce exactly one canonical identity annotation edit",
        )]);
    }
    let rendered = format::comments::canonical_with_comments(&program, &comments);
    let (candidate, retained) =
        parse_with_comments(&rendered, path).map_err(|error| vec![error])?;
    if format::canonical(&candidate) != semantic
        || comments
            .items
            .iter()
            .map(|item| &item.text)
            .ne(retained.items.iter().map(|item| &item.text))
        || format::comments::canonical_with_comments(&candidate, &retained) != rendered
    {
        return Err(vec![repair_delta_error(
            "assign-function-id did not preserve the canonical program and ordered comments",
        )]);
    }
    Ok((candidate, rendered))
}
