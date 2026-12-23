//! The sources of the command line compile in two crates.
//!
//! `semaprax` has them in its module `cli_driver`, and `semaprax-toolchain`
//! compiles `src/cli_driver.rs` as the module `driver` of `semaprax-full`. A path
//! that starts with `crate::` means another place in each of them, so only
//! `self::` and `super::` paths work in both.

use super::repository_root;
use std::path::Path;

fn crate_paths(path: &Path, found: &mut Vec<String>) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).unwrap() {
            crate_paths(&entry.unwrap().path(), found);
        }
    } else if path.extension().is_some_and(|extension| extension == "rs") {
        let source = std::fs::read_to_string(path).unwrap();
        for (index, line) in source.lines().enumerate() {
            let code = line.split("//").next().unwrap_or_default();
            // `$crate::` and names that end in `crate` are something else.
            let own = code.match_indices("crate::").any(|(at, _)| {
                !code[..at].ends_with(|c: char| c == '$' || c == '_' || c.is_alphanumeric())
            });
            if own {
                found.push(format!("{}:{}", path.display(), index + 1));
            }
        }
    }
}

#[test]
fn shared_command_line_sources_name_no_crate_root() {
    let root = repository_root();
    let mut found = Vec::new();
    for shared in ["src/cli_driver.rs", "src/cli_driver", "src/cli"] {
        let shared = root.join(shared);
        assert!(shared.exists(), "{}", shared.display());
        crate_paths(&shared, &mut found);
    }
    found.sort();
    assert!(
        found.is_empty(),
        "use `super::` or `self::`; `crate::` breaks semaprax-toolchain:\n{}",
        found.join("\n")
    );
}
