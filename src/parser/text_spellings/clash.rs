//! A provided function calls other provided ones, and a file may declare a
//! function with the name of such a one (`split`). The provided function must
//! not call that: `f64_exp(2.0)` would give what the file's own `f64_exp_sum`
//! returns. Such a file is refused with `SPX-S113` at its declaration.
//!
//! Two files are not refused. One that declares the name and calls no provided
//! function that needs it. And one that holds the very text of the provided
//! function, as the canonical text of a program does: a call added to it finds
//! what it would have brought in.
//!
//! A provided function that a method or a page of the handbook offers is never
//! called by another one, so a file may declare it with any meaning. What two
//! of them share stands in a function of its own, such as `vec_mean_part_f64`.

use std::path::Path;

use crate::ast::{Function, Program, Span};
use crate::diagnostic::Diagnostic;

/// Whether the text `source` calls the function `name`.
fn calls(source: &str, name: &str) -> bool {
    let part = |letter: char| letter.is_alphanumeric() || letter == '_';
    source.match_indices(name).any(|(at, _)| {
        let before = &source[..at];
        !before.ends_with(part)
            && !before.ends_with("fn ")
            && source[at + name.len()..].starts_with(['(', '<'])
    })
}

/// The provided functions that a file gets, each with the function that the
/// file itself asked for and the place of that call.
#[derive(Default)]
pub(super) struct Callers(Vec<(&'static str, &'static str, Span)>);

impl Callers {
    pub(super) fn add(&mut self, source: &'static str, root: &'static str, call: Span) {
        self.0.push((source, root, call));
    }

    /// What the file asked for, when that needs the function `name`.
    pub(super) fn of(&self, name: &str) -> Option<(&'static str, Span)> {
        self.0
            .iter()
            .find(|(source, _, _)| calls(source, name))
            .map(|(_, root, call)| (*root, *call))
    }
}

/// A function of the file with the name of one that a provided function calls.
pub(super) struct Clash {
    pub(super) name: &'static str,
    /// The provided function that the file calls.
    pub(super) root: &'static str,
    pub(super) source: &'static str,
    pub(super) declared: Span,
}

impl Clash {
    /// Refuse the file unless its function is the provided one.
    pub(super) fn check(&self, program: &Program, path: &str) -> Result<(), Diagnostic> {
        let own = program
            .functions
            .iter()
            .find(|function| function.name == self.name);
        if own.is_some_and(|own| self.is_provided(own)) {
            return Ok(());
        }
        let Self { name, root, .. } = self;
        Err(Diagnostic::error(
            "SPX-S113",
            format!(
                "function name `{name}` is reserved here: the provided `{root}` calls `{name}`"
            ),
            self.declared,
        )
        .at_path(path)
        .with_help(format!(
            "rename the function of this file, for example to `own_{name}`; `{root}` would call \
             it and give another result"
        )))
    }

    /// Whether the two functions print the same text. Their identities may
    /// differ.
    fn is_provided(&self, own: &Function) -> bool {
        let source = format!(
            "module provided;\n{}",
            self.source.replace("MODULE", "provided")
        );
        let Ok(mut alone) = crate::parse(&source, Path::new("provided.spx")) else {
            return false;
        };
        alone
            .functions
            .retain(|function| function.name == self.name);
        let [provided] = alone.functions.as_mut_slice() else {
            return false;
        };
        provided.stable_id.clone_from(&own.stable_id);
        provided.explicit_id = own.explicit_id;
        let text = crate::format::canonical(&alone);
        alone.functions = vec![own.clone()];
        text == crate::format::canonical(&alone)
    }
}

#[cfg(test)]
mod tests {
    use super::super::split::functions;
    use super::calls;

    /// What a file may declare with another meaning, no provided function
    /// calls. A function that another one calls stands behind it.
    #[test]
    fn provided_functions_call_only_helpers_behind_them() {
        let all: Vec<_> = functions().collect();
        for (at, (name, _, source)) in all.iter().enumerate() {
            assert!(!calls(source, name), "{name} calls itself");
            for (behind, (other, methods, _)) in all.iter().enumerate() {
                if calls(source, other) {
                    assert!(behind > at, "{name} stands behind {other}");
                    assert!(methods.is_empty(), "{name} calls {other}");
                }
            }
        }
    }

    /// Several rows of `functions` may name one function, as the methods of
    /// `string_replace` do.
    #[test]
    fn a_file_gets_each_function_once() {
        for (name, _, _) in functions() {
            // json_value(json_null()) is already known to be Json and is
            // folded before dispatch. Exercise the typed helper directly.
            let call = if name == "json_value" {
                "json_of(json_null())".to_owned()
            } else {
                format!("{name}()")
            };
            let source = format!(
                "module once.file;\n\n@id(\"once.main\")\nfn main() -> i64\n{{\n    let x = {call};\n    0\n}}\n"
            );
            let program = crate::parse(&source, "once.spx").unwrap();
            let held = |function: &&crate::ast::Function| function.name == name;
            assert_eq!(program.functions.iter().filter(held).count(), 1, "{name}");
        }
    }

    #[test]
    fn a_call_is_a_whole_name() {
        assert!(calls("x + f64_exp(y)", "f64_exp"));
        assert!(!calls("fn f64_exp(y: f64)", "f64_exp"));
        assert!(!calls("my_f64_exp(y)", "f64_exp"));
        assert!(!calls("f64_exp_sum(y)", "f64_exp"));
    }
}
