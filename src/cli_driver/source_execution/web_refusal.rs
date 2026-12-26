//! Translate only the five Wasm refusals reported in #3051. The underlying
//! API keeps its exact diagnostic for callers auditing a backend invariant.
//! Human and JSON CLI reports share the translation and the original site.
use super::Diagnostic;
use std::borrow::Cow;

fn explanation(error: &Diagnostic) -> Option<(&str, &'static str, &'static str)> {
    if error.code != "SPX-W110" {
        return None;
    }
    let message = error.message.as_ref();
    // build_refusal::emitted already names the expression and function.
    let (context, reason) = if message.starts_with("a Web build cannot compile ")
        || message.starts_with("the String profile cannot compile ")
    {
        message.rsplit_once(" yet: ")?
    } else {
        ("", message)
    };
    let (meaning, help) = match reason {
        "CleanupPlan leaf has an unsupported lifecycle" => (
            "this Web build cannot release an owned value of this type",
            "keep the resource in the host and pass its contents to the function as bytes",
        ),
        reason if reason.starts_with("inconsistent HIR type for network handle: expected `") => (
            "this Web build cannot use that network connection returned by `net_connect`",
            "keep the connection in the host and pass the received bytes to the function",
        ),
        "owned string literal reached a non-v10 WebAssembly profile" => (
            "this Web export cannot use owned `string` values",
            "keep text in the caller and export a function on numbers, or build a single file for Web without `--export`",
        ),
        "`return` has no exact success proof domain" => (
            "this Web build cannot return early from this part of the function",
            "store the result in a `let mut` variable, use `break` to leave a loop and put the result at the end of the function",
        ),
        "command provider validation local is absent" => (
            "this Web build cannot read standard input with `stdin_read()`",
            "read standard input in the host and pass the bytes to the function",
        ),
        _ => return None,
    };
    Some((context, meaning, help))
}

pub(super) fn explain(errors: &[Diagnostic]) -> Cow<'_, [Diagnostic]> {
    let mut shown = Cow::Borrowed(errors);
    for (index, error) in errors.iter().enumerate() {
        let Some((context, meaning, help)) = explanation(error) else {
            continue;
        };
        let row = &mut shown.to_mut()[index];
        row.message = if context.is_empty() {
            Cow::Borrowed(meaning)
        } else {
            Cow::Owned(format!("{context} because {meaning}"))
        };
        row.help = Some(help.to_owned());
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use semaprax::ast::Span;
    use semaprax::diagnostic::writer::write_lines;

    #[test]
    fn source_form_and_remedy_survive_both_cli_formats() {
        let span = Span {
            line: 7,
            column: 3,
            start: 20,
            end: 27,
        };
        for (reason, form, remedy) in [
            (
                "CleanupPlan leaf has an unsupported lifecycle",
                "owned value",
                "bytes",
            ),
            (
                "inconsistent HIR type for network handle: expected `usize`, found `i64`",
                "network connection",
                "received bytes",
            ),
            (
                "owned string literal reached a non-v10 WebAssembly profile",
                "`string`",
                "--export",
            ),
            (
                "`return` has no exact success proof domain",
                "return early",
                "`let mut`",
            ),
            (
                "command provider validation local is absent",
                "`stdin_read()`",
                "standard input in the host",
            ),
        ] {
            for prefix in [
                "",
                "a Web build cannot compile a block in function `read` yet: ",
            ] {
                let errors = [
                    Diagnostic::error("SPX-W110", format!("{prefix}{reason}"), span)
                        .at_path("input.spx")
                        .with_help("generic help"),
                ];
                let shown = explain(&errors);
                assert_eq!(shown[0].span, Some(span));
                for json in [false, true] {
                    let mut text = String::new();
                    write_lines(&mut text, &shown, json).unwrap();
                    for part in ["SPX-W110", "input.spx", form, remedy] {
                        assert!(text.contains(part), "{part}: {text}");
                    }
                    assert_eq!(text.contains("function `read`"), !prefix.is_empty());
                    assert!(!text.contains(reason), "{text}");
                    assert!(!text.contains("generic help"));
                }
                assert!(errors[0].message.ends_with(reason));
            }
        }
    }

    #[test]
    fn unrelated_backend_diagnostics_are_unchanged() {
        let errors = [
            Diagnostic::io("SPX-W110", "other backend error"),
            Diagnostic::io("SPX-B103", "command provider validation local is absent"),
            Diagnostic::io(
                "SPX-W110",
                "a quoted text yet: command provider validation local is absent",
            ),
        ];
        assert!(matches!(explain(&errors), Cow::Borrowed(_)));
    }
}
