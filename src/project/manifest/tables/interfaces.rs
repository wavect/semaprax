//! `[interfaces]`: which function implements a contract a package requires.

use super::{grammar, ProjectManifest, TableReader, LABEL};
use crate::diagnostic::Diagnostic;

pub(super) const TABLE: &str = "interfaces";
/// Upper bound on `[interfaces]` rows.
const MAX_BINDINGS: usize = 32;

/// `"<interface id>" = "<implementation id>"` rows, strictly sorted by key.
pub(super) fn parse(mut table: TableReader<'_>) -> Result<Vec<(String, String)>, Vec<Diagnostic>> {
    let keys: Vec<&str> = table.entries.iter().map(|(key, _)| *key).collect();
    if keys.len() > MAX_BINDINGS || !keys.windows(2).all(|pair| pair[0] < pair[1]) {
        return Err(grammar(format!(
            "{LABEL} `[{TABLE}]` holds at most {MAX_BINDINGS} rows, byte-sorted by interface id"
        )));
    }
    keys.into_iter()
        .map(|key| {
            let implementation = table.text(key)?;
            let plain = !implementation.is_empty()
                && implementation
                    .bytes()
                    .all(|byte| byte.is_ascii_graphic() && byte != b'"' && byte != b'\\');
            if !plain {
                return Err(grammar(format!(
                    "{LABEL} `[{TABLE}] {key}` must name one function id"
                )));
            }
            Ok((key.to_owned(), implementation))
        })
        .collect()
}

pub(super) fn render(bindings: &[(String, String)]) -> String {
    let mut block = format!("[{TABLE}]\n");
    for (interface, implementation) in bindings {
        block.push_str(&format!("{interface} = \"{implementation}\"\n"));
    }
    block
}

impl ProjectManifest {
    /// The interface and implementation ids of each `[interfaces]` row.
    pub fn interface_bindings(&self) -> &[(String, String)] {
        &self.interfaces
    }
}
